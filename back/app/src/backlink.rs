//! The back's end of one front connection (PROTOCOL.md): reads the front's requests, answers them from the
//! back's parts (the queue, the link intake, Acciones, Ajustes and the choices), and pushes events ("show",
//! "quit"). Rows travel as changes only: per connection it remembers what it last sent of each job.
//! (Port of BackLink.java.)

use crate::hosts::{ActionsHost, IntakeHost, QueueHost, SetupHost};
use crate::job::{self, JobRef, Row};
use crate::opener;
use crate::ops::{Event, Op};
use crate::prefs::{key, BackPrefs, Prefs};
use crate::query;
use crate::replies::{AudioOutcome, AudioResult, Residue};
use crate::wire::{self, Obj};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Write};
use std::net::{Shutdown, TcpStream};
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

    /// A connection whose first line was `hello`: the front's link and the protocol version it speaks, or None when
    /// the line is not the front's hello (or the socket can't be shared).
    pub fn accept(socket: &TcpStream, hello: &str, back: Back) -> Option<(Arc<BackLink>, i64)> {
        let version = wire::read_hello(hello, wire::FRONT)?;
        if version != wire::VERSION {
            crate::log::write(format!("Front speaks protocol {version}, this back {}", wire::VERSION));
        }
        Some((BackLink::new(socket, back).ok()?, version))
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
            let (id, name) = wire::read_request(&req);
            if let Some(op) = Op::parse(name) {
                self.handle(id, op, &req);
            } else {
                self.reply(id, wire::error(&format!("unknown op {name}")));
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
        self.send(&wire::reply(id, body));
    }

    fn ok(&self, id: i64) {
        self.reply(id, Obj::new());
    }

    fn job(&self, req: &Obj) -> Option<JobRef> {
        wire::read_job_ref(req).and_then(|id| self.back.queue.find_id(id))
    }

    /// A reply sent later, from whatever thread the work ends on.
    fn later(self: &Arc<Self>, id: i64) -> impl Fn(Obj) + Send + Sync + 'static {
        let me = self.clone();
        move |body| me.reply(id, body)
    }

    fn handle(self: &Arc<Self>, id: i64, op: Op, req: &Obj) {
        match op {
            Op::State => {
                let s = self.state(wire::read_with_filter(req).as_ref());
                self.reply(id, wire::state(&s));
            }
            Op::Output => {
                let text = self.job(req).map(|j| self.back.queue.output(&j)).unwrap_or_default();
                self.reply(id, wire::text(&text));
            }
            Op::Submit => self.submit(id, wire::read_text(req)),
            Op::Move | Op::Cancel | Op::Retry | Op::Remove | Op::DeleteFiles | Op::Redownload => {
                if let Some(j) = self.job(req) {
                    self.job_op(op, &j, req);
                }
                self.ok(id);
            }
            Op::Inspect | Op::ExtractAudio => self.actions(id, op, req),
            Op::FindResidue | Op::DeleteResidue | Op::CookieRows | Op::Autostart | Op::SetAutostart => {
                self.setup(id, op, req);
            }
            Op::MissingTools => self.reply(id, wire::tools(&self.back.setup.missing_tools())),
            Op::InstallTools => {
                let progress = self.later(id);
                let done = self.later(id);
                self.back.setup.install_tools(
                    Box::new(move |m| progress(wire::progress(&m))),
                    Box::new(move |()| done(wire::end())),
                );
            }
            Op::AcceptNotice
            | Op::DismissNotice
            | Op::CancelAll
            | Op::RemoveFinished
            | Op::Set
            | Op::OpenFolder
            | Op::Reveal
            | Op::Open
            | Op::Copy
            | Op::CheckFiles => {
                self.at_once(op, req);
                self.ok(id);
            }
        }
    }

    /// The ops done at once and answered with `{}`.
    fn at_once(&self, op: Op, req: &Obj) {
        let host = &self.back.queue;
        match op {
            Op::AcceptNotice => self.back.intake.accept_notice(),
            Op::DismissNotice => self.back.intake.dismiss_notice(),
            Op::CancelAll => host.cancel_all(),
            Op::RemoveFinished => {
                let ids: HashSet<u64> = wire::read_job_ids(req).into_iter().collect();
                host.remove_finished(&|j: &JobRef| ids.contains(&j.id));
            }
            Op::Set => {
                let (k, value) = wire::read_setting(req);
                if k == key::PAUSED {
                    host.set_paused(value.as_deref() == Some("true"));
                } else {
                    self.back.prefs.apply(&k, value.as_deref());
                }
            }
            Op::OpenFolder => opener::open_path(&self.back.prefs.videos_dir()),
            Op::Reveal => opener::reveal(&wire::read_path(req)),
            Op::Open => opener::open(&wire::read_url(req)),
            Op::Copy => self.back.intake.copy_to_clipboard_silently(&wire::read_text(req)),
            Op::CheckFiles => host.check_files(),
            _ => {}
        }
    }

    /// "submit": handled in order off this thread; answered once, whether a link was found.
    fn submit(self: &Arc<Self>, id: i64, text: String) {
        let reply = self.later(id);
        let intake = self.back.intake.clone();
        self.in_order(Box::new(move || reply(wire::found(intake.submit(&text)))));
    }

    /// The row ops: move, cancel, retry, remove, deleteFiles, redownload.
    fn job_op(&self, op: Op, j: &JobRef, req: &Obj) {
        let host = &self.back.queue;
        match op {
            Op::Move => host.move_job(j, wire::read_delta(req)),
            Op::Cancel => host.cancel(j),
            Op::Retry => host.retry(j),
            Op::Remove => host.remove(j),
            Op::DeleteFiles => host.delete_files(j),
            _ => host.redownload(j),
        }
    }

    /// Acciones' questions, answered later.
    fn actions(self: &Arc<Self>, id: i64, op: Op, req: &Obj) {
        let Some(j) = self.job(req) else {
            // an unknown row: nothing to inspect, no file for its sound
            let body =
                if op == Op::Inspect { wire::end() } else { wire::audio(&AudioResult::of(AudioOutcome::NO_FILE)) };
            return self.reply(id, body);
        };
        let r = self.later(id);
        if op == Op::Inspect {
            self.back.actions.inspect(
                &j,
                Box::new(move |i| {
                    let mut m = wire::inspection(&i);
                    if i.planned_height != -1 {
                        m.extend(wire::end()); // the second answer, or the only one
                    }
                    r(m);
                }),
            );
        } else {
            self.back.actions.extract_audio(&j, Box::new(move |a| r(wire::audio(&a))));
        }
    }

    /// Ajustes' questions, answered later.
    fn setup(self: &Arc<Self>, id: i64, op: Op, req: &Obj) {
        let r = self.later(id);
        let setup = &self.back.setup;
        match op {
            Op::FindResidue => setup.find_residue(Box::new(move |res| r(wire::residue(&res)))),
            Op::DeleteResidue => {
                let residue = Residue { files: wire::read_files(req), bytes: 0, folder_unreadable: false };
                setup.delete_residue(residue, Box::new(move |freed| r(wire::freed(freed))));
            }
            Op::CookieRows => setup.cookie_rows(Box::new(move |rows| r(wire::cookie_rows(&rows)))),
            Op::Autostart => setup.autostart(Box::new(move |s| r(wire::autostart(&s)))),
            _ => setup.set_autostart(wire::read_on(req), Box::new(move |s| r(wire::autostart(&s)))),
        }
    }

    /// Everything the window shows, with only the rows that changed since the last state on this connection.
    fn state(&self, filter: Option<&query::Request>) -> wire::State {
        let host = &self.back.queue;
        let queue = host.queue_snapshot();
        let ordered = job::ordered(&queue, &host.finished_snapshot());
        let rows: Vec<Row> = ordered.iter().map(|j| j.row()).collect();
        let mut jobs = Vec::new();
        let mut present = HashSet::new();
        {
            let mut sent = self.sent.lock().unwrap();
            for r in &rows {
                if !present.insert(r.id) {
                    continue;
                }
                let m = wire::obj(wire::job(r));
                let text = Value::Object(m.clone()).to_string();
                if sent.insert(r.id, text.clone()).as_deref() != Some(text.as_str()) {
                    jobs.push(m);
                }
            }
            sent.retain(|id, _| present.contains(id));
        }
        wire::State {
            paused: host.is_paused(),
            tools_busy: host.tools_busy(),
            notice: self.back.intake.notice(),
            prefs: self.back.prefs.snapshot(),
            queue: queue.iter().map(|j| j.id).collect(),
            // newest first, as `ordered` put them (after the queue)
            finished: ordered[queue.len()..].iter().map(|j| j.id).collect(),
            jobs,
            // the window's chip, search box, menus and order, answered here (query.rs)
            filtered: filter.map(|f| query::run(f, &rows, crate::time::now_ms())),
        }
    }
}
