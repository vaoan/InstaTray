//! The front's side of the channel (PROTOCOL.md; port of RemoteHost.java): everything the windows show comes
//! from the back's last "state", everything they do is a request. Nothing here blocks the UI: replies arrive on
//! the reader thread and their callbacks run on the UI thread through `Dispatch`.
//!
//! The rows are kept by id in `Mirror` (only changed rows travel); the window's chip, search and menus (`Query`)
//! go with every state and the back answers which rows to list. The choices are `Prefs`, whose changes are "set".

use crate::wire::{self, Filtered, Job, Obj};
use instatray_engine::Site;
use instatray_shared::channel;
use instatray_shared::job::{Filter, Notice};
use instatray_shared::prefs::Prefs;
use instatray_shared::prefs::Props;
use instatray_shared::query::Sort;
use instatray_shared::replies::{AudioResult, AutostartStatus, CookieRow, Freed, Inspection, Residue};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

/// Work for the UI thread.
pub type Task = Box<dyn FnOnce() + Send>;
/// Runs a task on the UI thread (the app: `slint::invoke_from_event_loop`; tests: a queue they drain).
pub type Dispatch = Arc<dyn Fn(Task) + Send + Sync>;

const TIMEOUT: Duration = Duration::from_secs(3);

/// What the window chose: the chip, the search box, the order and the two menus. Sent with every state.
#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    pub status: Filter,
    pub text: String,
    pub sort: Sort,
    pub site: Option<Site>,
    pub author: String,
}

impl Default for Query {
    fn default() -> Query {
        Query { status: Filter::ALL, text: String::new(), sort: Sort::NEWEST, site: None, author: String::new() }
    }
}

impl Query {
    fn to_json(&self) -> Value {
        json!({"status": self.status.name(), "text": self.text, "sort": self.sort.name(),
               "site": self.site.map_or("", |s| s.name()), "author": self.author})
    }
}

/// The front's copy of the back's state.
#[derive(Default)]
pub struct Mirror {
    pub jobs: HashMap<u64, Job>,
    /// Downloading first, then waiting, in order.
    pub queue: Vec<u64>,
    /// Newest first.
    pub finished: Vec<u64>,
    pub paused: bool,
    pub tools_busy: bool,
    pub notice: Option<Notice>,
    pub filtered: Option<Filtered>,
    /// Request id of the last change made here (pause, notice, a choice): an older state doesn't undo it.
    changed_at: i64,
}

impl Mirror {
    /// A state reply (its request id); the choices it carries, unless a later change made here wins.
    pub fn apply(&mut self, id: i64, m: &Obj) -> Option<Props> {
        for o in wire::objects(m.get("jobs")) {
            let jid = wire::num(&o, "id", 0) as u64;
            match self.jobs.get_mut(&jid) {
                Some(j) => j.update(&o),
                None => {
                    if let Some(j) = Job::read(&o) {
                        self.jobs.insert(jid, j);
                    }
                }
            }
        }
        self.queue = wire::ids(m.get("queue"));
        self.finished = wire::ids(m.get("finished"));
        let present: HashSet<u64> = self.queue.iter().chain(&self.finished).copied().collect();
        self.jobs.retain(|id, _| present.contains(id));
        self.queue.retain(|id| self.jobs.contains_key(id));
        self.finished.retain(|id| self.jobs.contains_key(id));
        self.tools_busy = wire::boolean(m, "toolsBusy", false);
        if let Some(f) = m.get("filtered").and_then(Value::as_object) {
            self.filtered = Some(Filtered::read(f));
        }
        if id < self.changed_at {
            return None;
        }
        self.paused = wire::boolean(m, "paused", false);
        self.notice = wire::notice(m.get("notice"));
        let props = wire::obj(m.get("prefs"));
        Some(props.into_iter().filter_map(|(k, v)| Some((k, instatray_shared::wire::setting_text(&v)?))).collect())
    }

    pub fn job(&self, id: u64) -> Option<&Job> {
        self.jobs.get(&id)
    }

    /// The row of a link (tests and checks name rows by key; the window by id).
    pub fn by_key(&self, key: &str) -> Option<&Job> {
        self.jobs.values().find(|j| j.link.key == key)
    }

    pub fn queue_jobs(&self) -> Vec<&Job> {
        self.queue.iter().filter_map(|id| self.jobs.get(id)).collect()
    }

    pub fn finished_jobs(&self) -> Vec<&Job> {
        self.finished.iter().filter_map(|id| self.jobs.get(id)).collect()
    }

    /// The rows the back's filter keeps, in its order (nothing until it answered one).
    pub fn shown(&self) -> Vec<&Job> {
        self.filtered.as_ref().map(|f| f.shown.iter().filter_map(|id| self.jobs.get(id)).collect()).unwrap_or_default()
    }
}

type Reply = Box<dyn FnMut(Obj) -> bool + Send>;

type Listener = Arc<dyn Fn() + Send + Sync>;

/// Answers in place of a back (the previews): op and request → the reply, or None for no reply.
pub type Offline = Box<dyn Fn(&str, &Obj) -> Option<Obj> + Send + Sync>;

pub struct Remote {
    out: Option<Mutex<TcpStream>>,
    offline: Option<Offline>,
    reader: Mutex<Option<BufReader<TcpStream>>>,
    ids: AtomicI64,
    /// Request id → what to do with each reply; true when it was the last one.
    waiting: Mutex<HashMap<i64, Reply>>,
    mirror: Mutex<Mirror>,
    query: Mutex<Query>,
    prefs: Prefs,
    dispatch: Dispatch,
    /// Each window's refresh, after each state (on the UI thread), by window.
    on_state: Mutex<Vec<(&'static str, Listener)>>,
    in_flight: AtomicBool,
    again: AtomicBool,
}

/// The back's choices as the window sees them: the back's own Prefs (its defaults and keys), refreshed from each
/// state, its changes shown at once and sent as "set" (PROTOCOL.md), which the back saves and applies.
fn sent_prefs(remote: Weak<Remote>) -> Prefs {
    let prefs = Prefs::memory(Props::new());
    prefs.on_change(move |key| {
        if let Some(r) = remote.upgrade() {
            // None: back to the default. The mirror has nothing to change: Prefs shows it; the back's labels (the
            // folder) follow
            let value = r.prefs.snapshot().get(key).cloned();
            r.local_change("set", json!({"key": key, "value": value}), |_| {});
        }
    });
    prefs
}

impl Remote {
    fn build(
        out: Option<TcpStream>,
        offline: Option<Offline>,
        reader: Option<BufReader<TcpStream>>,
        dispatch: Dispatch,
    ) -> Arc<Remote> {
        Arc::new_cyclic(|me: &Weak<Remote>| {
            let me = me.clone();
            Remote {
                out: out.map(Mutex::new),
                offline,
                reader: Mutex::new(reader),
                ids: AtomicI64::new(0),
                waiting: Mutex::new(HashMap::new()),
                mirror: Mutex::new(Mirror::default()),
                query: Mutex::new(Query::default()),
                prefs: sent_prefs(me),
                dispatch,
                on_state: Mutex::new(Vec::new()),
                in_flight: AtomicBool::new(false),
                again: AtomicBool::new(false),
            }
        })
    }

    /// Connects and says hello; None when no back answers on that port.
    pub fn connect(port: u16, dispatch: Dispatch) -> Option<Arc<Remote>> {
        let s = TcpStream::connect_timeout(&channel::loopback(port), TIMEOUT).ok()?;
        s.set_nodelay(true).ok()?;
        let mut reader = BufReader::new(s.try_clone().ok()?);
        let hello = instatray_shared::wire::line(&json!({"hello": "front", "v": wire::VERSION}));
        (&s).write_all(hello.as_bytes()).ok()?;
        s.set_read_timeout(Some(TIMEOUT)).ok()?;
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        s.set_read_timeout(None).ok()?;
        let m = serde_json::from_str::<Value>(&line).ok().map(instatray_shared::wire::obj)?;
        if wire::str_of(&m, "hello") != Some("back") {
            return None;
        }
        Some(Remote::build(Some(s), None, Some(reader), dispatch))
    }

    /// No back at all (the --preview renders): shows a given state; `answer` replies in place of the back, on the
    /// calling thread; everything else is dropped.
    pub fn offline(state: &Obj, query: Query, answer: Offline) -> Arc<Remote> {
        let r = Remote::build(None, Some(answer), None, Arc::new(|t: Task| t()));
        *r.query.lock().unwrap() = query;
        r.apply_state(1, state);
        r
    }

    /// Starts reading: events ("show", "quit") go to `on_event` on the UI thread; `on_closed` runs (on the reader
    /// thread) when the back goes away.
    pub fn start(
        self: &Arc<Self>,
        on_event: impl Fn(&str) + Send + Sync + 'static,
        on_closed: impl FnOnce() + Send + 'static,
    ) {
        let Some(reader) = self.reader.lock().unwrap().take() else { return };
        let me = self.clone();
        let on_event = Arc::new(on_event);
        std::thread::Builder::new()
            .name("back-link".into())
            .spawn(move || {
                for line in reader.lines() {
                    let Ok(line) = line else { break };
                    let Ok(Value::Object(m)) = serde_json::from_str::<Value>(&line) else { continue };
                    if let Some(ev) = wire::str_of(&m, "ev") {
                        let (ev, on_event) = (ev.to_string(), on_event.clone());
                        (me.dispatch)(Box::new(move || on_event(&ev)));
                        continue;
                    }
                    let id = wire::num(&m, "id", 0);
                    let reply = me.waiting.lock().unwrap().remove(&id);
                    if let Some(mut reply) = reply {
                        if !reply(m) {
                            me.waiting.lock().unwrap().insert(id, reply);
                        }
                    }
                }
                me.waiting.lock().unwrap().clear();
                on_closed();
            })
            .expect("back-link thread");
    }

    /// Reads the front's copy of the back's state (held only while `f` runs).
    pub fn with_mirror<T>(&self, f: impl FnOnce(&Mirror) -> T) -> T {
        f(&self.mirror.lock().unwrap())
    }

    /// A copy of a row, None when the back no longer lists it.
    pub fn job(&self, id: u64) -> Option<Job> {
        self.with_mirror(|m| m.job(id).cloned())
    }

    /// Whether the queue is paused.
    pub fn paused(&self) -> bool {
        self.with_mirror(|m| m.paused)
    }

    /// The choices: reading them is local, changing one sends "set".
    pub fn prefs(&self) -> &Prefs {
        &self.prefs
    }

    /// What a window does after each state (it runs on the UI thread). One per window: a window built again
    /// replaces its own.
    pub fn on_state(&self, window: &'static str, f: impl Fn() + Send + Sync + 'static) {
        let mut all = self.on_state.lock().unwrap();
        all.retain(|(w, _)| *w != window);
        all.push((window, Arc::new(f)));
    }

    // ---------------------------------------------------------------- the wire

    fn write(&self, m: &Value) -> bool {
        let Some(out) = &self.out else {
            return self.answer_offline(m);
        };
        let line = instatray_shared::wire::line(m);
        let mut s = out.lock().unwrap();
        s.write_all(line.as_bytes()).and_then(|()| s.flush()).is_ok()
    }

    /// Offline: the reply goes to whoever waits for it, at once.
    fn answer_offline(&self, m: &Value) -> bool {
        let (Some(answer), Value::Object(req)) = (&self.offline, m) else { return false };
        let id = wire::num(req, "id", 0);
        let Some(reply) = answer(wire::str_or(req, "op", ""), req) else { return true };
        let waiting = self.waiting.lock().unwrap().remove(&id);
        if let Some(mut w) = waiting {
            w(reply);
        }
        true
    }

    fn request(&self, op: &str, fields: Value) -> (i64, Value) {
        let id = self.ids.fetch_add(1, Ordering::Relaxed) + 1;
        let mut m = instatray_shared::wire::obj(json!({"id": id, "op": op}));
        if let Value::Object(f) = fields {
            m.extend(f);
        }
        (id, Value::Object(m))
    }

    /// Fire and forget (the back still answers; nobody waits for it). The request's id.
    fn send(&self, op: &str, fields: Value) -> i64 {
        let (id, m) = self.request(op, fields);
        self.write(&m);
        id
    }

    /// Each reply to `on_reply` on the UI thread; a multi request ends with the reply that says "end".
    fn ask(&self, op: &str, fields: Value, multi: bool, on_reply: impl FnMut(Obj) + Send + 'static) {
        let (id, m) = self.request(op, fields);
        let dispatch = self.dispatch.clone();
        let on_reply = Arc::new(Mutex::new(on_reply));
        self.waiting.lock().unwrap().insert(
            id,
            Box::new(move |reply: Obj| {
                let done = !multi || wire::boolean(&reply, "end", false);
                let f = on_reply.clone();
                dispatch(Box::new(move || (f.lock().unwrap())(reply)));
                done
            }),
        );
        if !self.write(&m) {
            self.waiting.lock().unwrap().remove(&id);
        }
    }

    /// One reply, read with `read`, to `answer` on the UI thread.
    fn ask_once<T: 'static>(
        &self,
        op: &str,
        fields: Value,
        read: fn(&Obj) -> T,
        answer: impl FnOnce(T) + Send + 'static,
    ) {
        let mut a = Some(answer);
        self.ask(op, fields, false, move |m| {
            if let Some(a) = a.take() {
                a(read(&m));
            }
        });
    }

    /// A change the window shows at once: sent, the mirror changed to match (a state that left before it is not
    /// applied over it), and a state asked for behind it.
    fn local_change(self: &Arc<Self>, op: &str, fields: Value, change: impl FnOnce(&mut Mirror)) {
        let id = self.send(op, fields);
        {
            let mut m = self.mirror.lock().unwrap();
            change(&mut m);
            m.changed_at = id;
        }
        self.refresh();
    }

    // ---------------------------------------------------------------- state

    /// A state request with the window's filter: (its id, the line).
    fn state_request(&self) -> (i64, Value) {
        let filter = self.query.lock().unwrap().to_json();
        self.request("state", json!({"filter": filter}))
    }

    pub(crate) fn apply_state(&self, id: i64, m: &Obj) {
        let props = self.mirror.lock().unwrap().apply(id, m);
        if let Some(p) = props {
            self.prefs.reload(&p);
        }
    }

    /// Asks for a state now (one at a time: asked again when one was already on its way).
    pub fn refresh(self: &Arc<Self>) {
        if self.out.is_none() {
            return;
        }
        if self.in_flight.swap(true, Ordering::AcqRel) {
            self.again.store(true, Ordering::Release);
            return;
        }
        let (id, m) = self.state_request();
        let me = Arc::downgrade(self);
        self.waiting.lock().unwrap().insert(
            id,
            Box::new(move |reply: Obj| {
                let Some(me) = me.upgrade() else { return true };
                me.apply_state(id, &reply);
                me.in_flight.store(false, Ordering::Release);
                if me.again.swap(false, Ordering::AcqRel) {
                    me.refresh();
                }
                let all: Vec<Listener> = me.on_state.lock().unwrap().iter().map(|(_, f)| f.clone()).collect();
                (me.dispatch)(Box::new(move || all.iter().for_each(|f| f())));
                true
            }),
        );
        if !self.write(&m) {
            self.waiting.lock().unwrap().remove(&id);
            self.in_flight.store(false, Ordering::Release);
        }
    }

    /// The first state, waited for (before any window shows): false when the back did not answer in time.
    pub fn first_state(self: &Arc<Self>) -> bool {
        let (tx, rx) = std::sync::mpsc::channel();
        let (id, m) = self.state_request();
        self.waiting.lock().unwrap().insert(
            id,
            Box::new(move |reply| {
                let _ = tx.send(reply);
                true
            }),
        );
        if !self.write(&m) {
            return false;
        }
        match rx.recv_timeout(TIMEOUT) {
            Ok(reply) => {
                self.apply_state(id, &reply);
                true
            }
            Err(_) => false,
        }
    }

    pub fn query(&self) -> Query {
        self.query.lock().unwrap().clone()
    }

    /// The window's chip / search / menus / order changed: the back answers the new list at once.
    pub fn set_query(self: &Arc<Self>, q: Query) {
        let changed = {
            let mut cur = self.query.lock().unwrap();
            let changed = *cur != q;
            *cur = q;
            changed
        };
        if changed {
            self.refresh();
        }
    }

    /// An action whose effect the window shows: sent, then a state right behind it (the back answers in order).
    fn act(self: &Arc<Self>, op: &str, fields: Value) {
        self.send(op, fields);
        self.refresh();
    }

    // ---------------------------------------------------------------- the list (QueueHost)

    /// delta: -1 up, 1 down, None = to the top.
    pub fn move_job(self: &Arc<Self>, job: u64, delta: Option<i32>) {
        let delta = delta.map_or_else(|| "top".into(), Value::from);
        self.act("move", json!({"job": job, "delta": delta}));
    }

    pub fn cancel(self: &Arc<Self>, job: u64) {
        self.act("cancel", json!({"job": job}));
    }

    /// Cancels the download in progress and takes the waiting ones out of the list.
    pub fn cancel_all(self: &Arc<Self>) {
        self.act("cancelAll", json!({}));
    }

    pub fn retry(self: &Arc<Self>, job: u64) {
        self.act("retry", json!({"job": job}));
    }

    /// Takes a waiting or finished row out of the list (never its files).
    pub fn remove(self: &Arc<Self>, job: u64) {
        self.act("remove", json!({"job": job}));
    }

    pub fn remove_finished(self: &Arc<Self>, jobs: &[u64]) {
        self.act("removeFinished", json!({"jobs": jobs}));
    }

    pub fn set_paused(self: &Arc<Self>, on: bool) {
        self.local_change("set", json!({"key": "paused", "value": on.to_string()}), |m| m.paused = on);
    }

    /// Re-checks finished rows' files (missing, bytes in later states).
    pub fn check_files(&self) {
        self.send("checkFiles", json!({}));
    }

    /// Deletes the download's files for good (not to the Trash); the row stays, shown as gone.
    pub fn delete_files(self: &Arc<Self>, job: u64) {
        self.act("deleteFiles", json!({"job": job}));
    }

    /// Deletes the download's files and downloads the link again with the current settings.
    pub fn redownload(self: &Arc<Self>, job: u64) {
        self.act("redownload", json!({"job": job}));
    }

    /// "Ver" / "Abrir página": a file or a web address, opened by the back.
    pub fn open(&self, target: &str) {
        self.send("open", json!({"url": target}));
    }

    /// "Mostrar en Finder / carpeta", by the back.
    pub fn reveal(&self, file: &Path) {
        self.send("reveal", json!({"path": file.to_string_lossy()}));
    }

    /// The back's videos folder, where it is.
    pub fn open_folder(&self) {
        self.send("openFolder", json!({}));
    }

    /// The tool output of a row, for Detalles (asked only while Detalles shows it).
    pub fn output(&self, job: u64, answer: impl FnOnce(String) + Send + 'static) {
        self.ask_once("output", json!({"job": job}), |m| wire::str_or(m, "text", "").to_string(), answer);
    }

    // ---------------------------------------------------------------- links coming in (IntakeHost)

    /// Downloads every link in text (re-downloads allowed); the back answers only when it found none.
    pub fn submit(self: &Arc<Self>, text: &str, on_nothing_found: impl FnOnce() + Send + 'static) {
        self.ask_once("submit", json!({"text": text}), |_| (), |()| on_nothing_found());
        self.refresh();
    }

    fn clear_notice(self: &Arc<Self>, op: &str) {
        self.local_change(op, json!({}), |m| m.notice = None);
    }

    /// Downloads the notice's links and clears it.
    pub fn accept_notice(self: &Arc<Self>) {
        self.clear_notice("acceptNotice");
    }

    pub fn dismiss_notice(self: &Arc<Self>) {
        self.clear_notice("dismissNotice");
    }

    /// Puts text on the clipboard without the back's watcher downloading it (the back sets it).
    pub fn copy(&self, text: &str) {
        self.send("copy", json!({"text": text}));
    }

    // ---------------------------------------------------------------- Acciones (ActionsHost)

    /// Twice: first with `planned_height` -1 (the file is known), then with the site's answer.
    pub fn inspect(&self, job: u64, mut answer: impl FnMut(Inspection) + Send + 'static) {
        self.ask("inspect", json!({"job": job}), true, move |m| {
            if m.contains_key("exists") {
                answer(wire::inspection(&m));
            }
        });
    }

    pub fn extract_audio(&self, job: u64, answer: impl FnOnce(AudioResult) + Send + 'static) {
        self.ask_once("extractAudio", json!({"job": job}), wire::audio, answer);
    }

    // ---------------------------------------------------------------- Ajustes (SetupHost)

    pub fn cookie_rows(&self, answer: impl FnOnce(Vec<CookieRow>) + Send + 'static) {
        self.ask_once("cookieRows", json!({}), wire::cookie_rows, answer);
    }

    pub fn find_residue(&self, answer: impl FnOnce(Residue) + Send + 'static) {
        self.ask_once("findResidue", json!({}), wire::residue, answer);
    }

    /// What was freed, as text (the back re-checks every path).
    pub fn delete_residue(&self, residue: &Residue, answer: impl FnOnce(Freed) + Send + 'static) {
        let files: Vec<String> = residue.files.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        self.ask_once("deleteResidue", json!({"files": files}), wire::freed, answer);
    }

    pub fn autostart(&self, answer: impl FnOnce(AutostartStatus) + Send + 'static) {
        self.ask_once("autostart", json!({}), wire::autostart, answer);
    }

    pub fn set_autostart(&self, on: bool, answer: impl FnOnce(AutostartStatus) + Send + 'static) {
        self.ask_once("setAutostart", json!({"on": on}), wire::autostart, answer);
    }

    pub fn missing_tools(&self, answer: impl FnOnce(Vec<String>) + Send + 'static) {
        self.ask_once("missingTools", json!({}), |m| wire::strings(m, "tools"), answer);
    }

    /// Installs or upgrades the tools: progress lines, then done.
    pub fn install_tools(
        &self,
        mut progress: impl FnMut(String) + Send + 'static,
        done: impl FnOnce() + Send + 'static,
    ) {
        let mut done = Some(done);
        self.ask("installTools", json!({}), true, move |m| {
            if wire::boolean(&m, "end", false) {
                if let Some(d) = done.take() {
                    d();
                }
            } else {
                progress(wire::str_or(&m, "progress", "").into());
            }
        });
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::BufRead;
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// A scripted back: answers hello, "state" with the given body (the fixtures), "output", "submit" (nothing
    /// found), "inspect" (two replies) and "installTools" (progress, end); records every other request; sends
    /// what the test pushes into `events`.
    pub struct FakeBack {
        pub port: u16,
        pub requests: Arc<Mutex<Vec<Obj>>>,
        pub events: mpsc::Sender<String>,
    }

    impl FakeBack {
        pub fn start(state: Obj) -> FakeBack {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let requests = Arc::new(Mutex::new(Vec::new()));
            let (events, ev_rx) = mpsc::channel::<String>();
            let seen = requests.clone();
            std::thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let out = Arc::new(Mutex::new(s.try_clone().unwrap()));
                let o2 = out.clone();
                std::thread::spawn(move || {
                    for ev in ev_rx {
                        let mut o = o2.lock().unwrap();
                        if ev == "close" {
                            let _ = o.shutdown(std::net::Shutdown::Both);
                            return;
                        }
                        let _ = writeln!(o, "{}", json!({"ev": ev}));
                    }
                });
                let say = |v: Value| {
                    let _ = writeln!(out.lock().unwrap(), "{v}");
                };
                for line in BufReader::new(s).lines() {
                    let Ok(line) = line else { break };
                    let m = instatray_shared::wire::obj(serde_json::from_str(&line).unwrap());
                    if m.contains_key("hello") {
                        say(json!({"hello": "back", "v": 1, "pid": 1}));
                        continue;
                    }
                    let id = wire::num(&m, "id", 0);
                    let op = wire::str_or(&m, "op", "").to_string();
                    match op.as_str() {
                        "state" => {
                            let mut body = state.clone();
                            body.insert("id".into(), id.into());
                            say(Value::Object(body));
                        }
                        "output" => say(json!({"id": id, "text": "line 1\nline 2"})),
                        "submit" => say(json!({"id": id, "found": false})),
                        "inspect" => {
                            say(
                                json!({"id": id, "file": "/v.mp4", "exists": true, "fileHeight": 1080, "setting": "P720",
                                       "ownSetting": true, "plannedHeight": -1, "original": false}),
                            );
                            say(
                                json!({"id": id, "file": "/v.mp4", "exists": true, "fileHeight": 1080, "setting": "P720",
                                       "ownSetting": true, "plannedHeight": 720, "original": false, "end": true}),
                            );
                        }
                        "installTools" => {
                            say(json!({"id": id, "progress": "brew upgrade"}));
                            say(json!({"id": id, "end": true}));
                        }
                        _ => say(json!({"id": id})),
                    }
                    seen.lock().unwrap().push(m);
                }
            });
            FakeBack { port, requests, events }
        }

        pub fn ops(&self) -> Vec<String> {
            self.requests.lock().unwrap().iter().map(|m| wire::str_or(m, "op", "").to_string()).collect()
        }
    }

    /// Tasks for the "UI thread", run by the test when it wants.
    fn queue_dispatch() -> (Dispatch, mpsc::Receiver<Task>) {
        let (tx, rx) = mpsc::channel::<Task>();
        let tx = Mutex::new(tx);
        (Arc::new(move |t| tx.lock().unwrap().send(t).unwrap()), rx)
    }

    fn wait_for(rx: &mpsc::Receiver<Task>) {
        rx.recv_timeout(Duration::from_secs(3)).expect("a task for the UI")();
    }

    fn wait_until(what: &str, f: impl Fn() -> bool) {
        for _ in 0..300 {
            if f() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out waiting for {what}");
    }

    #[test]
    fn talks_to_a_back() {
        let back =
            FakeBack::start(crate::preview::fixture_state(&Query::default(), &crate::preview::Fixture::default()));
        let (dispatch, ui) = queue_dispatch();
        let r = Remote::connect(back.port, dispatch).expect("hello");
        let events = Arc::new(Mutex::new(Vec::new()));
        let (ev, closed) = (events.clone(), Arc::new(AtomicBool::new(false)));
        let c = closed.clone();
        r.start(move |e| ev.lock().unwrap().push(e.to_string()), move || c.store(true, Ordering::SeqCst));
        assert!(r.first_state());
        {
            let m = r.mirror.lock().unwrap();
            assert_eq!(m.queue_jobs().len(), 2);
            assert_eq!(m.finished_jobs().len(), 3);
            assert_eq!(m.shown().len(), 5);
            assert_eq!(m.filtered.as_ref().unwrap().count(Filter::FAILED), 2);
        }
        assert_eq!(r.prefs().quality(), instatray_engine::Quality::P1080);
        assert!(r.prefs().videos_folder_label().ends_with("Videos"));

        // the query travels with the state; a change asks at once
        let refreshed = Arc::new(AtomicBool::new(false));
        let rf = refreshed.clone();
        r.on_state("test", move || rf.store(true, Ordering::SeqCst));
        r.set_query(Query { status: Filter::FAILED, text: "insta".into(), ..Query::default() });
        wait_for(&ui);
        assert!(refreshed.load(Ordering::SeqCst));
        let last_state =
            back.requests.lock().unwrap().iter().rev().find(|m| wire::str_or(m, "op", "") == "state").cloned().unwrap();
        let f = wire::obj(last_state.get("filter"));
        assert_eq!((wire::str_or(&f, "status", ""), wire::str_or(&f, "text", "")), ("FAILED", "insta"));

        // actions, each with its fields
        let first = r.mirror.lock().unwrap().queue[0];
        r.move_job(first, None);
        r.remove_finished(&[4, 5]);
        r.prefs().set_watching(false);
        r.set_paused(true);
        assert!(r.mirror.lock().unwrap().paused, "shown at once");
        r.reveal(Path::new("/v/a.mp4"));
        wait_until("requests", || back.ops().contains(&"reveal".to_string()));
        let reqs = back.requests.lock().unwrap().clone();
        let find = |op: &str| reqs.iter().find(|m| wire::str_or(m, "op", "") == op).cloned().unwrap();
        assert_eq!(find("move").get("delta"), Some(&json!("top")));
        assert_eq!(find("removeFinished").get("jobs"), Some(&json!([4, 5])));
        let sets: Vec<(String, String)> = reqs
            .iter()
            .filter(|m| wire::str_or(m, "op", "") == "set")
            .map(|m| (wire::str_or(m, "key", "").into(), wire::str_or(m, "value", "").into()))
            .collect();
        assert_eq!(sets, [("watching".to_string(), "false".to_string()), ("paused".into(), "true".into())]);
        assert_eq!(find("reveal").get("path"), Some(&json!("/v/a.mp4")));
        // a state answered after the pause was asked for doesn't undo it... but the fixture says false: the newest
        // state (asked after the set) is the back's word
        while let Ok(t) = ui.recv_timeout(Duration::from_millis(300)) {
            t();
        }

        // async replies by id, on the UI thread
        let got = Arc::new(Mutex::new(Vec::<String>::new()));
        let g = got.clone();
        r.output(first, move |text| g.lock().unwrap().push(text));
        let g = got.clone();
        r.submit("nothing here", move || g.lock().unwrap().push("nothing found".into()));
        let g = got.clone();
        r.inspect(first, move |i| g.lock().unwrap().push(format!("planned {}", i.planned_height)));
        let (g, g2) = (got.clone(), got.clone());
        r.install_tools(move |p| g.lock().unwrap().push(p), move || g2.lock().unwrap().push("done".into()));
        wait_until("answers", || {
            while let Ok(t) = ui.try_recv() {
                t();
            }
            got.lock().unwrap().len() >= 6
        });
        let got = got.lock().unwrap().clone();
        for want in ["line 1\nline 2", "nothing found", "planned -1", "planned 720", "brew upgrade", "done"] {
            assert!(got.contains(&want.to_string()), "{want} in {got:?}");
        }

        // events, then the back goes away
        back.events.send("show".into()).unwrap();
        wait_until("show", || {
            while let Ok(t) = ui.try_recv() {
                t();
            }
            events.lock().unwrap().contains(&"show".to_string())
        });
        back.events.send("close".into()).unwrap();
        wait_until("closed", || closed.load(Ordering::SeqCst));
    }

    #[test]
    fn nobody_listening() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert!(Remote::connect(port, Arc::new(|t: Task| t())).is_none());
    }

    #[test]
    fn mirror_keeps_rows_and_local_changes() {
        let state = crate::preview::fixture_state(&Query::default(), &crate::preview::Fixture::default());
        let mut m = Mirror::default();
        assert!(m.apply(1, &state).is_some());
        assert_eq!(m.jobs.len(), 5);
        // only changed rows travel; rows in neither list go
        let mut next = state.clone();
        next.insert("jobs".into(), json!([]));
        let keep: Vec<u64> = m.queue.clone();
        next.insert("finished".into(), json!([]));
        m.changed_at = 5;
        assert!(m.apply(3, &next).is_none(), "older than a local change");
        assert_eq!(m.jobs.len(), keep.len());
        assert!(m.apply(6, &next).is_some());
    }

    #[test]
    fn choices_read_from_states_and_sent_as_set() {
        use instatray_engine::Quality;
        use instatray_shared::prefs::Appearance;
        use instatray_shared::query::Sort;
        let sent = Arc::new(Mutex::new(Vec::new()));
        let s = sent.clone();
        let mut state = Obj::new();
        state.insert("prefs".into(), json!({"quality": "P1080", "site.KICK": "off"}));
        let r = Remote::offline(
            &state,
            Query::default(),
            Box::new(move |op, m| {
                if op == "set" {
                    let v = m.get("value").and_then(Value::as_str).unwrap_or("null");
                    s.lock().unwrap().push(format!("{}={v}", wire::str_or(m, "key", "")));
                }
                None
            }),
        );
        let p = r.prefs();
        assert!(p.is_watching() && p.notifications() && p.fast() && !p.front_at_start() && !p.details_open());
        assert_eq!((p.max_retries(), p.retry_delay_sec(), p.quality()), (2, 30, Quality::P1080));
        assert_eq!(p.site_quality(Site::YOUTUBE), None);
        assert!(!p.site_on(Site::KICK) && p.site_on(Site::YOUTUBE));
        assert_eq!(p.sort(), Sort::NEWEST);
        p.set_watching(false);
        p.set_sort(Sort::TITLE);
        p.set_chosen_cookies(Site::X, None);
        assert!(!p.is_watching() && p.sort() == Sort::TITLE, "shown at once");
        assert_eq!(*sent.lock().unwrap(), ["watching=false", "sort=TITLE", "cookies.X=null"]);
        // a newer state is the back's word
        let mut newer = Props::new();
        newer.insert("details".into(), "true".into());
        p.reload(&newer);
        assert!(p.details_open() && p.is_watching() && p.site_on(Site::KICK));
        sent.lock().unwrap().clear();
        p.set_site_on(Site::KICK, false);
        p.set_site_quality(Site::YOUTUBE, Some(Quality::P720));
        p.set_max_retries(4);
        p.set_appearance(Appearance::Dark);
        p.set_site_on(Site::KICK, true);
        p.set_site_quality(Site::YOUTUBE, None);
        assert!(p.site_on(Site::KICK) && p.site_quality(Site::YOUTUBE).is_none() && p.max_retries() == 4);
        assert_eq!(p.appearance(), Appearance::Dark);
        assert_eq!(
            *sent.lock().unwrap(),
            [
                "site.KICK=off",
                "quality.YOUTUBE=P720",
                "maxRetries=4",
                "appearance=dark",
                "site.KICK=null",
                "quality.YOUTUBE=null"
            ]
        );
    }
}
