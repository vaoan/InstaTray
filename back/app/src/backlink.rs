//! The back's end of one front connection (PROTOCOL.md): reads the front's requests, answers them from the
//! back's parts (the queue, the link intake, Acciones, Ajustes and the choices), and pushes events ("show",
//! "quit"). Rows travel as changes only: per connection it remembers what it last sent of each job.

use crate::hosts::{ActionsHost, IntakeHost, QueueHost, SetupHost};
use crate::job::{self, JobRef, Row};
use crate::opener;
use crate::ops::{Event, Op};
use crate::prefs::{key, value, Prefs};
use crate::query;
use crate::replies::{AudioOutcome, AudioResult};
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
    /// Pasted or copied links, handled in the order they came, off this connection's thread (asking the libraries about a URL
    /// can take seconds). Started on the first of them; ends with the connection.
    submits: Mutex<Option<mpsc::Sender<Work>>>,
    closed: AtomicBool,
}

impl BackLink {
    fn new(socket: &TcpStream, back: Back) -> std::io::Result<Arc<BackLink>> {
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
        let version = wire::read_hello(hello, wire::Side::Front)?;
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
        self.send(&wire::hello(wire::Side::Back, Some(std::process::id())));
        after_hello();
        for line in input.lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            let Ok(Value::Object(req)) = serde_json::from_str::<Value>(&line) else {
                crate::log::write(format!("Front sent bad JSON: {}", crate::log::excerpt(&line)));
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

    /// One request. Every op has its own arm: a new op can't fall into another's by accident.
    fn handle(self: &Arc<Self>, id: i64, op: Op, req: &Obj) {
        let queue = &self.back.queue;
        let setup = &self.back.setup;
        match op {
            Op::State => {
                let s = self.state(wire::read_with_filter(req).as_ref());
                self.reply(id, wire::state(&s));
            }
            Op::Output => {
                let text = self.job(req).map_or_else(String::new, |j| queue.output(&j));
                self.reply(id, wire::text(&text));
            }
            Op::Submit => {
                let text = wire::read_text(req);
                self.submit(id, move |intake| intake.submit(&text));
            }
            Op::SubmitCopied => self.submit(id, |intake| intake.submit_copied()),
            // the row ops: done at once on the row the request names (if it is still there), answered {}
            Op::Top => self.on_row(id, req, |j| queue.to_top(j)),
            Op::Cancel => self.on_row(id, req, |j| queue.cancel(j)),
            Op::Retry => self.on_row(id, req, |j| queue.retry(j)),
            Op::Remove => self.on_row(id, req, |j| queue.remove(j)),
            Op::DeleteFiles => self.on_row(id, req, |j| queue.delete_files(j)),
            Op::Redownload => self.on_row(id, req, |j| queue.redownload(j)),
            // Acciones' questions, answered later
            Op::Inspect => self.inspect(id, req),
            Op::ExtractAudio => self.extract_audio(id, req),
            // the downloads window's thumbnails, answered later
            Op::Thumbnail => self.thumbnail(id, req),
            // Ajustes' questions, answered later
            Op::FindResidue => {
                let r = self.later(id);
                setup.find_residue(Box::new(move |res| r(wire::residue(&res))));
            }
            Op::DeleteResidue => {
                let r = self.later(id);
                setup.delete_residue(wire::read_files(req), Box::new(move |freed| r(wire::freed(freed))));
            }
            Op::CookieRows => {
                let r = self.later(id);
                setup.cookie_rows(Box::new(move |rows| r(wire::cookie_rows(&rows))));
            }
            Op::Autostart => {
                let r = self.later(id);
                setup.autostart(Box::new(move |s| r(wire::autostart(&s))));
            }
            Op::SetAutostart => {
                let r = self.later(id);
                setup.set_autostart(wire::read_on(req), Box::new(move |s| r(wire::autostart(&s))));
            }
            Op::MissingTools => {
                let r = self.later(id);
                setup.missing_tools(Box::new(move |tools| r(wire::tools(&tools))));
            }
            Op::InstallTools => {
                let progress = self.later(id);
                let done = self.later(id);
                setup.install_tools(
                    Box::new(move |m| progress(wire::progress(&m))),
                    Box::new(move |()| done(wire::end())),
                );
            }
            // done at once, answered {}
            Op::AcceptNotice => self.done(id, || self.back.intake.accept_notice()),
            Op::DismissNotice => self.done(id, || self.back.intake.dismiss_notice()),
            Op::CancelAll => self.done(id, || queue.cancel_all()),
            Op::RemoveFinished => self.done(id, || {
                let ids: HashSet<u64> = wire::read_job_ids(req).into_iter().collect();
                queue.remove_finished(&|j: &JobRef| ids.contains(&j.id));
            }),
            Op::Set => self.done(id, || {
                let (k, value) = wire::read_setting(req);
                if k == key::PAUSED {
                    queue.set_paused(value::flag(value.as_deref()).unwrap_or(false));
                } else {
                    self.back.prefs.apply(&k, value.as_deref());
                }
            }),
            Op::OpenFolder => self.done(id, || opener::open_path(&self.back.prefs.videos_dir())),
            Op::Reveal => self.done(id, || opener::reveal(&wire::read_path(req))),
            Op::Open => self.done(id, || opener::open(&wire::read_url(req))),
            Op::Copy => self.done(id, || self.back.intake.copy_to_clipboard_silently(&wire::read_text(req))),
            Op::CheckFiles => self.done(id, || queue.check_files()),
        }
    }

    /// Does it now, then answers `{}`.
    fn done(&self, id: i64, work: impl FnOnce()) {
        work();
        self.ok(id);
    }

    /// A row op: done on the row the request names (nothing when it is gone), answered `{}` either way.
    fn on_row(&self, id: i64, req: &Obj, work: impl FnOnce(&JobRef)) {
        if let Some(j) = self.job(req) {
            work(&j);
        }
        self.ok(id);
    }

    /// "submit" / "submitCopied": handled in order off this thread (the catch-all probes take a while; the clipboard
    /// is read through the menu-bar helper); answered once, whether a link was found.
    fn submit(self: &Arc<Self>, id: i64, find: impl FnOnce(&dyn IntakeHost) -> bool + Send + 'static) {
        let reply = self.later(id);
        let intake = self.back.intake.clone();
        self.in_order(Box::new(move || reply(wire::found(find(intake.as_ref())))));
    }

    /// Acciones' look at a row's file: answered twice (the file now, then what the site says), or ended at once for
    /// an unknown row.
    fn inspect(self: &Arc<Self>, id: i64, req: &Obj) {
        let Some(j) = self.job(req) else { return self.reply(id, wire::end()) };
        let r = self.later(id);
        self.back.actions.inspect(
            &j,
            Box::new(move |i| {
                let mut m = wire::inspection(&i);
                if !i.asking() {
                    m.extend(wire::end()); // the second answer, or the only one
                }
                r(m);
            }),
        );
    }

    /// Acciones → Sonido → Extraer; an unknown row has no file for its sound.
    fn extract_audio(self: &Arc<Self>, id: i64, req: &Obj) {
        let Some(j) = self.job(req) else {
            return self.reply(id, wire::audio(&AudioResult::of(AudioOutcome::NO_FILE)));
        };
        let r = self.later(id);
        self.back.actions.extract_audio(&j, Box::new(move |a| r(wire::audio(&a))));
    }

    /// A row's picture; an unknown row has none.
    fn thumbnail(self: &Arc<Self>, id: i64, req: &Obj) {
        let Some(j) = self.job(req) else { return self.reply(id, wire::thumbnail(None)) };
        let r = self.later(id);
        self.back.actions.thumbnail(&j, Box::new(move |png| r(wire::thumbnail(png.as_deref()))));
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
                let m = wire::job(r);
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
