//! The back's end of one front connection (PROTOCOL.md): reads the front's requests, answers them from the
//! back's parts (the queue, the link intake, Acciones, Ajustes and the choices), and pushes events ("show",
//! "quit"). Rows travel as changes only: per connection it remembers what it last sent of each job.
//! (Port of BackLink.java.)

use crate::hosts::{ActionsHost, AudioOutcome, AudioResult, IntakeHost, QueueHost, Residue, SetupHost};
use crate::job::{self, Filter, JobRef};
use crate::opener;
use crate::prefs::Prefs;
use crate::query::{Menus, Sort};
use crate::wire::{self, Obj};
use instatray_engine::Site;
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

    /// "show" (open the window) or "quit" (the front exits).
    pub fn event(&self, name: &str) {
        self.send(&json!({"ev": name}));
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
        let mut line = m.to_string();
        line.push('\n');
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
        self.send(&json!({"hello": "back", "v": wire::VERSION, "pid": std::process::id()}));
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
            let op = wire::str_or(&req, "op", "").to_string();
            self.handle(id, &op, &req);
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
        let id = wire::num(req, "job", -1);
        let q = &self.back.queue;
        q.queue_snapshot().into_iter().chain(q.finished_snapshot()).find(|j| j.id as i64 == id)
    }

    /// A reply sent later, from whatever thread the work ends on.
    fn later(self: &Arc<Self>, id: i64) -> impl Fn(Obj) + Send + Sync + 'static {
        let me = self.clone();
        move |body| me.reply(id, body)
    }

    #[expect(clippy::too_many_lines, reason = "one short arm per operation of PROTOCOL.md: the table of the channel")]
    fn handle(self: &Arc<Self>, id: i64, op: &str, req: &Obj) {
        let host = self.back.queue.clone();
        match op {
            "state" => {
                let filter = req.get("filter").and_then(Value::as_object);
                let s = self.state(filter);
                self.reply(id, s);
            }
            "output" => {
                let text = self.job(req).map(|j| host.output(&j)).unwrap_or_default();
                self.reply(id, wire::obj(json!({"text": text})));
            }
            "submit" => {
                let r = self.later(id);
                let intake = self.back.intake.clone();
                let text = wire::str_or(req, "text", "").to_string();
                let nothing_found: Box<dyn FnOnce(()) + Send> =
                    Box::new(move |()| r(wire::obj(json!({"found": false}))));
                self.in_order(Box::new(move || intake.submit(&text, nothing_found)));
            }
            "acceptNotice" => {
                self.back.intake.accept_notice();
                self.ok(id);
            }
            "dismissNotice" => {
                self.back.intake.dismiss_notice();
                self.ok(id);
            }
            "move" | "cancel" | "retry" | "remove" | "deleteFiles" | "redownload" => {
                if let Some(j) = self.job(req) {
                    match op {
                        "move" => {
                            let top = req.get("delta").and_then(Value::as_str) == Some("top");
                            host.move_job(&j, if top { i32::MIN } else { wire::num(req, "delta", 0) as i32 });
                        }
                        "cancel" => host.cancel(&j),
                        "retry" => host.retry(&j),
                        "remove" => host.remove(&j),
                        "deleteFiles" => host.delete_files(&j),
                        _ => host.redownload(&j),
                    }
                }
                self.ok(id);
            }
            "cancelAll" => {
                host.cancel_all();
                self.ok(id);
            }
            "removeFinished" => {
                let ids: HashSet<i64> = req
                    .get("jobs")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_i64).collect())
                    .unwrap_or_default();
                host.remove_finished(&|j: &JobRef| ids.contains(&(j.id as i64)));
                self.ok(id);
            }
            "set" => {
                let key = wire::str_or(req, "key", "");
                // a string as settings.properties has it; numbers and booleans too
                let value = match req.get("value") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(s)) => Some(s.clone()),
                    Some(other) => Some(other.to_string()),
                };
                if key == "paused" {
                    host.set_paused(value.as_deref() == Some("true"));
                } else {
                    self.back.prefs.apply(key, value.as_deref());
                }
                self.ok(id);
            }
            "openFolder" => {
                opener::open_path(&self.back.prefs.videos_dir());
                self.ok(id);
            }
            "reveal" => {
                opener::reveal(&PathBuf::from(wire::str_or(req, "path", "")));
                self.ok(id);
            }
            "open" => {
                opener::open(wire::str_or(req, "url", ""));
                self.ok(id);
            }
            "copy" => {
                self.back.intake.copy_to_clipboard_silently(wire::str_or(req, "text", ""));
                self.ok(id);
            }
            "checkFiles" => {
                host.check_files();
                self.ok(id);
            }
            "inspect" => match self.job(req) {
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
            "extractAudio" => match self.job(req) {
                None => self.reply(id, wire::audio(&AudioResult::of(AudioOutcome::NO_FILE))),
                Some(j) => {
                    let r = self.later(id);
                    self.back.actions.extract_audio(&j, Box::new(move |a| r(wire::audio(&a))));
                }
            },
            "findResidue" => {
                let r = self.later(id);
                self.back.setup.find_residue(Box::new(move |res| r(wire::residue(&res))));
            }
            "deleteResidue" => {
                let r = self.later(id);
                let files = wire::strings(req, "files").into_iter().map(PathBuf::from).collect();
                let residue = Residue { files, bytes: 0, folder_unreadable: false };
                self.back.setup.delete_residue(residue, Box::new(move |text| r(wire::obj(json!({"text": text})))));
            }
            "cookiesSummary" => {
                let r = self.later(id);
                self.back.setup.cookies_summary(Box::new(move |text| r(wire::obj(json!({"text": text})))));
            }
            "cookieRows" => {
                let r = self.later(id);
                self.back.setup.cookie_rows(Box::new(move |rows| {
                    r(wire::obj(json!({"rows": rows.iter().map(wire::cookie_row).collect::<Vec<_>>()})));
                }));
            }
            "autostart" => {
                let r = self.later(id);
                self.back.setup.autostart(Box::new(move |s| r(wire::autostart(&s))));
            }
            "setAutostart" => {
                let r = self.later(id);
                self.back
                    .setup
                    .set_autostart(wire::boolean(req, "on", false), Box::new(move |s| r(wire::autostart(&s))));
            }
            "missingTools" => {
                let tools = self.back.setup.missing_tools();
                self.reply(id, wire::obj(json!({"tools": tools})));
            }
            "installTools" => {
                let progress = self.later(id);
                let done = self.later(id);
                self.back.setup.install_tools(
                    Box::new(move |text| progress(wire::obj(json!({"progress": text})))),
                    Box::new(move |()| done(wire::obj(json!({"end": true})))),
                );
            }
            _ => self.reply(id, wire::obj(json!({"error": format!("unknown op {op}")}))),
        }
    }

    /// Everything the window shows, with only the rows that changed since the last state on this connection.
    fn state(&self, filter: Option<&Obj>) -> Obj {
        let host = &self.back.queue;
        let queue = host.queue_snapshot();
        let finished = host.finished_snapshot();
        let mut changed = Vec::new();
        let mut present = HashSet::new();
        {
            let mut sent = self.sent.lock().unwrap();
            for j in queue.iter().chain(finished.iter()) {
                if !present.insert(j.id) {
                    continue;
                }
                let m = wire::job(j);
                let text = m.to_string();
                if sent.insert(j.id, text.clone()).as_deref() != Some(text.as_str()) {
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
            "videosFolder": self.back.prefs.videos_folder_label(),
            "notice": wire::notice(notice.as_ref()),
            "prefs": prefs,
            "queue": queue.iter().map(|j| j.id).collect::<Vec<_>>(),
            "finished": finished.iter().map(|j| j.id).collect::<Vec<_>>(),
            "jobs": changed,
        }));
        if let Some(f) = filter {
            // the window's chip + search box, answered here (query.rs)
            let status = Filter::parse(wire::str_or(f, "status", "ALL"));
            let sort = Sort::parse(wire::str_or(f, "sort", "NEWEST"));
            let menus = Menus {
                site: Site::from_name(wire::str_or(f, "site", "")),
                author: wire::str_or(f, "author", "").to_string(),
            };
            let r = host.filter(status, wire::str_or(f, "text", ""), sort, &menus, &job::ordered(&queue, &finished));
            let mut counts = Obj::new();
            for f in Filter::VALUES {
                counts.insert(f.name().into(), r.counts.get(&f).copied().unwrap_or(0).into());
            }
            m.insert(
                "filtered".into(),
                json!({
                    "shown": r.shown.iter().map(|j| j.id).collect::<Vec<_>>(),
                    "counts": counts,
                    "summary": r.summary,
                    "sites": r.sites.iter().map(|(s, n)| json!({"site": s.name(), "count": n})).collect::<Vec<_>>(),
                    "authors": r.authors.iter().map(|(a, n)| json!({"name": a, "count": n})).collect::<Vec<_>>(),
                }),
            );
        }
        m
    }
}
