//! The back's end of one front connection (PROTOCOL.md): reads the front's requests, answers them from the
//! back's parts (the queue, the link intake, Acciones, Ajustes and the choices), and pushes events ("show",
//! "quit"). Rows travel as changes only: per connection it remembers what it last sent of each job.
//! (Port of BackLink.java.)

use crate::hosts::{ActionsHost, AudioOutcome, AudioResult, IntakeHost, Once, QueueHost, Residue, SetupHost};
use crate::job::{self, JobRef, Row};
use crate::opener;
use crate::ops::{Event, Op};
use crate::prefs::{key, BackPrefs, Prefs};
use crate::query;
use crate::wire::{self, Obj};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Write};
use std::net::{Shutdown, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};

/// What the back gives the front: the four hosts and the choices.
#[derive(Clone)]
pub struct Back {
    pub queue: Arc<dyn QueueHost>,
    pub intake: Arc<dyn IntakeHost>,
    pub actions: Arc<dyn ActionsHost>,
    pub setup: Arc<dyn SetupHost>,
    pub prefs: Arc<Prefs>,
}

/// Something to run later on the connection's submit thread.
type Work = Box<dyn FnOnce() + Send>;

pub struct BackLink {
    out: Mutex<TcpStream>,
    back: Back,
    /// Job id -> its JSON as last sent on this connection.
    sent: Mutex<HashMap<u64, String>>,
    /// Pasted text, handled in the order it came, off this connection's thread (asking the libraries about a URL
    /// can take seconds). Started on the first "submit"; ends with the connection.
    submits: Mutex<Option<mpsc::Sender<Work>>>,
    closed: AtomicBool,
}

impl BackLink {
    pub fn new(socket: &TcpStream, back: Back) -> std::io::Result<Arc<BackLink>> {
        Ok(Arc::new(BackLink {
            out: Mutex::new(socket.try_clone()?),
            back,
            sent: Mutex::new(HashMap::new()),
            submits: Mutex::new(None),
            closed: AtomicBool::new(false),
        }))
    }

    pub fn is_open(&self) -> bool {
        !self.closed.load(Ordering::Relaxed)
    }

    /// Show (open the window) or Quit (the front exits).
    pub fn event(&self, e: Event) {
        self.send(&wire::event(e));
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
        self.submits.lock().unwrap().take(); // the submit thread ends after what it has
        if let Ok(s) = self.out.lock() {
            let _ = s.shutdown(Shutdown::Both);
        }
    }

    fn send(&self, m: &Value) {
        if !self.is_open() {
            return;
        }
        let line = wire::line(m);
        let failed = {
            let mut out = self.out.lock().unwrap();
            out.write_all(line.as_bytes()).and_then(|()| out.flush()).is_err()
        };
        if failed {
            self.close();
        }
    }

    /// Serves requests until the front disconnects; the hello line has already been read.
    /// `after_hello`: e.g. send "show".
    pub fn serve(self: &Arc<Self>, input: impl BufRead, after_hello: impl FnOnce()) {
        self.send(&wire::hello(wire::BACK, Some(std::process::id())));
        after_hello();
        for line in input.lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            let Ok(Value::Object(req)) = serde_json::from_str::<Value>(&line) else {
                crate::log::write(format!("Front sent bad JSON: {}", crate::names::shorten(&line, 120)));
                continue;
            };
            let id = wire::num(&req, "id", 0);
            let name = wire::str_or(&req, "op", "");
            if let Some(op) = Op::parse(name) {
                self.handle(id, op, &req);
            } else {
                self.reply(id, wire::obj(json!({"error": format!("unknown op {name}")})));
            }
        }
        self.close();
    }

    fn in_order(&self, work: Work) {
        let mut s = self.submits.lock().unwrap();
        let tx = s.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel::<Work>();
            std::thread::Builder::new()
                .name("front-submit".into())
                .spawn(move || {
                    for w in rx {
                        w();
                    }
                })
                .expect("submit thread");
            tx
        });
        let _ = tx.send(work);
    }

    fn reply(&self, id: i64, body: Obj) {
        let mut m = Obj::new();
        m.insert("id".into(), id.into());
        m.extend(body);
        self.send(&Value::Object(m));
    }

    fn ok(&self, id: i64) {
        self.reply(id, Obj::new());
    }

    fn job(&self, req: &Obj) -> Option<JobRef> {
        u64::try_from(wire::num(req, "job", -1)).ok().and_then(|id| self.back.queue.find_id(id))
    }

    /// A reply sent later, from whatever thread the work ends on.
    fn later(self: &Arc<Self>, id: i64) -> impl Fn(Obj) + Send + Sync + 'static {
        let me = self.clone();
        move |body| me.reply(id, body)
    }

    #[expect(clippy::too_many_lines, reason = "one short arm per operation of PROTOCOL.md: the table of the channel")]
    fn handle(self: &Arc<Self>, id: i64, op: Op, req: &Obj) {
        let host = self.back.queue.clone();
        match op {
            Op::State => {
                let filter = req.get("filter").and_then(Value::as_object).map(wire::read_filter);
                let s = self.state(filter.as_ref());
                self.reply(id, s);
            }
            Op::Output => {
                let text = self.job(req).map(|j| host.output(&j)).unwrap_or_default();
                self.reply(id, wire::obj(json!({"text": text})));
            }
            Op::Submit => {
                let r = self.later(id);
                let intake = self.back.intake.clone();
                let text = wire::str_or(req, "text", "").to_string();
                let nothing_found: Once<()> = Box::new(move |()| r(wire::obj(json!({"found": false}))));
                self.in_order(Box::new(move || intake.submit(&text, nothing_found)));
            }
            Op::AcceptNotice => {
                self.back.intake.accept_notice();
                self.ok(id);
            }
            Op::DismissNotice => {
                self.back.intake.dismiss_notice();
                self.ok(id);
            }
            Op::Move | Op::Cancel | Op::Retry | Op::Remove | Op::DeleteFiles | Op::Redownload => {
                if let Some(j) = self.job(req) {
                    match op {
                        Op::Move => {
                            let top = req.get("delta").and_then(Value::as_str) == Some("top");
                            host.move_job(&j, if top { i32::MIN } else { wire::num(req, "delta", 0) as i32 });
                        }
                        Op::Cancel => host.cancel(&j),
                        Op::Retry => host.retry(&j),
                        Op::Remove => host.remove(&j),
                        Op::DeleteFiles => host.delete_files(&j),
                        _ => host.redownload(&j),
                    }
                }
                self.ok(id);
            }
            Op::CancelAll => {
                host.cancel_all();
                self.ok(id);
            }
            Op::RemoveFinished => {
                let ids: HashSet<u64> = wire::ids(req.get("jobs")).into_iter().collect();
                host.remove_finished(&|j: &JobRef| ids.contains(&j.id));
                self.ok(id);
            }
            Op::Set => {
                let k = wire::str_or(req, "key", "");
                // a string as settings.properties has it; numbers and booleans too
                let value = req.get("value").and_then(wire::setting_text);
                if k == key::PAUSED {
                    host.set_paused(value.as_deref() == Some("true"));
                } else {
                    self.back.prefs.apply(k, value.as_deref());
                }
                self.ok(id);
            }
            Op::OpenFolder => {
                opener::open_path(&self.back.prefs.videos_dir());
                self.ok(id);
            }
            Op::Reveal => {
                opener::reveal(&PathBuf::from(wire::str_or(req, "path", "")));
                self.ok(id);
            }
            Op::Open => {
                opener::open(wire::str_or(req, "url", ""));
                self.ok(id);
            }
            Op::Copy => {
                self.back.intake.copy_to_clipboard_silently(wire::str_or(req, "text", ""));
                self.ok(id);
            }
            Op::CheckFiles => {
                host.check_files();
                self.ok(id);
            }
            Op::Inspect => match self.job(req) {
                None => self.reply(id, wire::obj(json!({"end": true}))),
                Some(j) => {
                    let r = self.later(id);
                    self.back.actions.inspect(
                        &j,
                        Box::new(move |i| {
                            let mut m = wire::inspection(&i);
                            m.insert("end".into(), (i.planned_height != -1).into()); // the second answer, or the only one
                            r(m);
                        }),
                    );
                }
            },
            Op::ExtractAudio => match self.job(req) {
                None => self.reply(id, wire::audio(&AudioResult::of(AudioOutcome::NO_FILE))),
                Some(j) => {
                    let r = self.later(id);
                    self.back.actions.extract_audio(&j, Box::new(move |a| r(wire::audio(&a))));
                }
            },
            Op::FindResidue => {
                let r = self.later(id);
                self.back.setup.find_residue(Box::new(move |res| r(wire::residue(&res))));
            }
            Op::DeleteResidue => {
                let r = self.later(id);
                let files = wire::strings(req, "files").into_iter().map(PathBuf::from).collect();
                let residue = Residue { files, bytes: 0, folder_unreadable: false };
                self.back.setup.delete_residue(residue, Box::new(move |freed| r(wire::freed(freed))));
            }
            Op::CookieRows => {
                let r = self.later(id);
                self.back.setup.cookie_rows(Box::new(move |rows| r(wire::cookie_rows(&rows))));
            }
            Op::Autostart => {
                let r = self.later(id);
                self.back.setup.autostart(Box::new(move |s| r(wire::autostart(&s))));
            }
            Op::SetAutostart => {
                let r = self.later(id);
                self.back
                    .setup
                    .set_autostart(wire::boolean(req, "on", false), Box::new(move |s| r(wire::autostart(&s))));
            }
            Op::MissingTools => {
                let tools = self.back.setup.missing_tools();
                self.reply(id, wire::obj(json!({"tools": tools})));
            }
            Op::InstallTools => {
                let progress = self.later(id);
                let done = self.later(id);
                self.back.setup.install_tools(
                    Box::new(move |m| progress(wire::obj(json!({"progress": wire::message(&m)})))),
                    Box::new(move |()| done(wire::obj(json!({"end": true})))),
                );
            }
        }
    }

    /// Everything the window shows, with only the rows that changed since the last state on this connection.
    fn state(&self, filter: Option<&query::Request>) -> Obj {
        let host = &self.back.queue;
        let queue = host.queue_snapshot();
        let finished = host.finished_snapshot();
        let rows: Vec<Row> = job::ordered(&queue, &finished).iter().map(|j| j.row()).collect();
        let mut changed = Vec::new();
        let mut present = HashSet::new();
        {
            let mut sent = self.sent.lock().unwrap();
            for r in &rows {
                if !present.insert(r.id) {
                    continue;
                }
                let m = wire::job(r);
                let text = m.to_string();
                if sent.insert(r.id, text.clone()).as_deref() != Some(text.as_str()) {
                    changed.push(m);
                }
            }
            sent.retain(|id, _| present.contains(id));
        }
        let prefs: Obj = self.back.prefs.snapshot().into_iter().map(|(k, v)| (k, Value::String(v))).collect();
        let notice = self.back.intake.notice();
        let mut m = wire::obj(json!({
            "paused": host.is_paused(),
            "toolsBusy": host.tools_busy(),
            "notice": wire::notice(notice.as_ref()),
            "prefs": prefs,
            "queue": queue.iter().map(|j| j.id).collect::<Vec<_>>(),
            "finished": finished.iter().map(|j| j.id).collect::<Vec<_>>(),
            "jobs": changed,
        }));
        if let Some(f) = filter {
            // the window's chip, search box, menus and order, answered here (query.rs)
            m.insert("filtered".into(), wire::filtered(&query::run(f, &rows, crate::time::now_ms())));
        }
        m
    }
}
