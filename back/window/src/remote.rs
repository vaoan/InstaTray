//! The front's side of the channel (PROTOCOL.md): everything the windows show comes
//! from the back's last "state", everything they do is a request. Nothing here blocks the UI: replies arrive on
//! the reader thread and their callbacks run on the UI thread through `Dispatch`.
//!
//! The rows are kept by id in `Mirror` (mirror.rs); the window's chip, search, menus and order (a query
//! `Request`) go with every state and the back answers which rows to list. The choices are `Prefs`, whose changes
//! are "set".

use crate::mirror::Mirror;
use instatray_shared::channel;
use instatray_shared::job::Row;
use instatray_shared::message::Message;
use instatray_shared::ops::{Event, Op};
use instatray_shared::prefs::{self, key, Prefs, Props};
use instatray_shared::query::Request;
use instatray_shared::replies::{AudioResult, AutostartStatus, CookieRow, Freed, Inspection, Residue};
use instatray_shared::wire::{self, Obj};
use serde_json::Value;
use std::collections::HashMap;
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

type Reply = Box<dyn FnMut(Obj) -> bool + Send>;

type Listener = Arc<dyn Fn() + Send + Sync>;

/// The windows that follow the states (one refresh each).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    Downloads,
    Settings,
    Actions,
}

/// Answers in place of a back (the previews): op and request → the reply, or None for no reply.
pub type Offline = Box<dyn Fn(Op, &Obj) -> Option<Obj> + Send + Sync>;

pub struct Remote {
    out: Option<Mutex<TcpStream>>,
    offline: Option<Offline>,
    reader: Mutex<Option<BufReader<TcpStream>>>,
    ids: AtomicI64,
    /// Request id → what to do with each reply; true when it was the last one.
    waiting: Mutex<HashMap<i64, Reply>>,
    mirror: Mutex<Mirror>,
    query: Mutex<Request>,
    prefs: Prefs,
    dispatch: Dispatch,
    /// Each window's refresh, after each state (on the UI thread).
    on_state: Mutex<Vec<(Window, Listener)>>,
    in_flight: AtomicBool,
    again: AtomicBool,
}

/// The back's choices as the window sees them: the back's own Prefs (its defaults and keys), refreshed from each
/// state, its changes shown at once and sent as "set" (PROTOCOL.md), which the back saves and applies.
fn sent_prefs(remote: Weak<Remote>) -> Prefs {
    let prefs = Prefs::memory(Props::new());
    prefs.on_change(move |key| {
        if let Some(r) = remote.upgrade() {
            // None: back to the default. The mirror has nothing to change: Prefs already shows it
            let value = r.prefs.snapshot().get(key).cloned();
            r.local_change(Op::Set, wire::setting(key, value.as_deref()), |_| {});
        }
    });
    prefs
}

/// The back's choices from a state's "prefs": every value at once, not sent back.
fn reload(prefs: &Prefs, p: &Props) {
    prefs.replace(prefs::read(p));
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
                query: Mutex::new(Request::default()),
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
        let hello = wire::line(&wire::hello(wire::Side::Front, None));
        (&s).write_all(hello.as_bytes()).ok()?;
        // on the half that reads (Windows keeps a time limit per clone of the socket), and off again for good
        reader.get_ref().set_read_timeout(Some(TIMEOUT)).ok()?;
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        reader.get_ref().set_read_timeout(None).ok()?;
        s.set_read_timeout(None).ok()?;
        let version = wire::read_hello(&line, wire::Side::Back)?;
        if version != wire::VERSION {
            crate::log!("the back speaks protocol {version}, this front {}", wire::VERSION);
        }
        Some(Remote::build(Some(s), None, Some(reader), dispatch))
    }

    /// No back at all (the --preview renders): shows a given state; `answer` replies in place of the back, on the
    /// calling thread; everything else is dropped.
    pub fn offline(state: &Obj, query: Request, answer: Offline) -> Arc<Remote> {
        let r = Remote::build(None, Some(answer), None, Arc::new(|t: Task| t()));
        *r.query.lock().unwrap() = query;
        r.apply_state(1, state);
        r
    }

    /// Starts reading: events (show, quit) go to `on_event` on the UI thread (unknown ones are dropped);
    /// `on_closed` runs (on the reader thread) when the back goes away.
    pub fn start(
        self: &Arc<Self>,
        on_event: impl Fn(Event) + Send + Sync + 'static,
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
                    let Some(m) = wire::read_line(&line) else { continue };
                    if let Some(ev) = wire::read_event(&m) {
                        if let Some(ev) = ev {
                            let on_event = on_event.clone();
                            (me.dispatch)(Box::new(move || on_event(ev)));
                        }
                        continue;
                    }
                    let id = wire::read_id(&m);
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

    /// The id of the row of a link key ("yt:…"), None when the back doesn't list one.
    pub fn id_by_key(&self, key: &str) -> Option<u64> {
        self.with_mirror(|m| m.by_key(key).map(|j| j.id))
    }

    /// A copy of a row, None when the back no longer lists it.
    pub fn job(&self, id: u64) -> Option<Row> {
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
    pub fn on_state(&self, window: Window, f: impl Fn() + Send + Sync + 'static) {
        let mut all = self.on_state.lock().unwrap();
        all.retain(|(w, _)| *w != window);
        all.push((window, Arc::new(f)));
    }

    // ---------------------------------------------------------------- the wire

    fn write(&self, m: &Value) -> bool {
        let Some(out) = &self.out else {
            return self.answer_offline(m);
        };
        let line = wire::line(m);
        let mut s = out.lock().unwrap();
        s.write_all(line.as_bytes()).and_then(|()| s.flush()).is_ok()
    }

    /// Offline: the reply goes to whoever waits for it, at once.
    fn answer_offline(&self, m: &Value) -> bool {
        let (Some(answer), Value::Object(req)) = (&self.offline, m) else { return false };
        let (id, name) = wire::read_request(req);
        let Some(op) = Op::parse(name) else { return true };
        let Some(reply) = answer(op, req) else { return true };
        let waiting = self.waiting.lock().unwrap().remove(&id);
        if let Some(mut w) = waiting {
            w(reply);
        }
        true
    }

    fn request(&self, op: Op, fields: Obj) -> (i64, Value) {
        let id = self.ids.fetch_add(1, Ordering::Relaxed) + 1;
        (id, wire::request(id, op, fields))
    }

    /// Sends request `m` with `on_reply` waiting for its replies (taken back when it could not be sent): whether it
    /// was sent.
    fn expect(&self, id: i64, m: &Value, on_reply: Reply) -> bool {
        self.waiting.lock().unwrap().insert(id, on_reply);
        let sent = self.write(m);
        if !sent {
            self.waiting.lock().unwrap().remove(&id);
        }
        sent
    }

    /// Fire and forget (the back still answers; nobody waits for it). The request's id.
    fn send(&self, op: Op, fields: Obj) -> i64 {
        let (id, m) = self.request(op, fields);
        self.write(&m);
        id
    }

    /// Each reply to `on_reply` on the UI thread; a multi request ends with the reply that says "end", any request
    /// with an "error" (logged: the back didn't know the op).
    fn ask(&self, op: Op, fields: Obj, multi: bool, on_reply: impl FnMut(Obj) + Send + 'static) {
        let (id, m) = self.request(op, fields);
        let dispatch = self.dispatch.clone();
        let on_reply = Arc::new(Mutex::new(on_reply));
        self.expect(
            id,
            &m,
            Box::new(move |reply: Obj| {
                let error = wire::read_error(&reply);
                if let Some(e) = error {
                    crate::log!("the back answered {}: {e}", op.name());
                }
                let done = !multi || wire::is_end(&reply) || error.is_some();
                let f = on_reply.clone();
                dispatch(Box::new(move || (f.lock().unwrap())(reply)));
                done
            }),
        );
    }

    /// One reply, read with `read`, to `answer` on the UI thread; None when the back answered an error (logged by
    /// `ask`), never a value read from the error.
    fn ask_once<T: 'static>(
        &self,
        op: Op,
        fields: Obj,
        read: fn(&Obj) -> T,
        answer: impl FnOnce(Option<T>) + Send + 'static,
    ) {
        let mut a = Some(answer);
        self.ask(op, fields, false, move |m| {
            if let Some(a) = a.take() {
                a(wire::read_error(&m).is_none().then(|| read(&m)));
            }
        });
    }

    /// `ask_once` for an answer only worth showing when there is one: nothing happens after an error.
    fn ask_value<T: 'static>(&self, op: Op, fields: Obj, read: fn(&Obj) -> T, answer: impl FnOnce(T) + Send + 'static) {
        self.ask_once(op, fields, read, |v| {
            if let Some(v) = v {
                answer(v);
            }
        });
    }

    /// A change the window shows at once: sent, the mirror changed to match (a state that left before it is not
    /// applied over it), and a state asked for behind it.
    fn local_change(self: &Arc<Self>, op: Op, fields: Obj, change: impl FnOnce(&mut Mirror)) {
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
        let fields = wire::with_filter(&self.query.lock().unwrap());
        self.request(Op::State, fields)
    }

    /// A state answer into the mirror and the choices; an error answer changes nothing (logged).
    pub(crate) fn apply_state(&self, id: i64, m: &Obj) {
        if let Some(e) = wire::read_error(m) {
            crate::log!("the back answered state: {e}");
            return;
        }
        let props = self.mirror.lock().unwrap().apply(id, m);
        if let Some(p) = props {
            reload(&self.prefs, &p);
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
        let sent = self.expect(
            id,
            &m,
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
        if !sent {
            self.in_flight.store(false, Ordering::Release);
        }
    }

    /// The first state, waited for (before any window shows): false when the back did not answer in time.
    pub fn first_state(self: &Arc<Self>) -> bool {
        let (tx, rx) = std::sync::mpsc::channel();
        let (id, m) = self.state_request();
        let on_reply: Reply = Box::new(move |reply| {
            let _ = tx.send(reply);
            true
        });
        if !self.expect(id, &m, on_reply) {
            return false;
        }
        let Ok(reply) = rx.recv_timeout(TIMEOUT) else {
            self.waiting.lock().unwrap().remove(&id);
            return false;
        };
        self.apply_state(id, &reply);
        wire::read_error(&reply).is_none()
    }

    pub fn query(&self) -> Request {
        self.with_query(Clone::clone)
    }

    /// Reads the window's query (held only while `f` runs).
    pub fn with_query<T>(&self, f: impl FnOnce(&Request) -> T) -> T {
        f(&self.query.lock().unwrap())
    }

    /// The window's chip / search / menus / order changed: the back answers the new list at once.
    pub fn set_query(self: &Arc<Self>, q: Request) {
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
    fn act(self: &Arc<Self>, op: Op, fields: Obj) {
        self.send(op, fields);
        self.refresh();
    }

    // ---------------------------------------------------------------- the list (QueueHost)

    /// First in the queue.
    pub fn to_top(self: &Arc<Self>, job: u64) {
        self.act(Op::Top, wire::job_ref(job));
    }

    pub fn cancel(self: &Arc<Self>, job: u64) {
        self.act(Op::Cancel, wire::job_ref(job));
    }

    /// Cancels the download in progress and takes the waiting ones out of the list.
    pub fn cancel_all(self: &Arc<Self>) {
        self.act(Op::CancelAll, Obj::new());
    }

    pub fn retry(self: &Arc<Self>, job: u64) {
        self.act(Op::Retry, wire::job_ref(job));
    }

    /// Takes a waiting or finished row out of the list (never its files).
    pub fn remove(self: &Arc<Self>, job: u64) {
        self.act(Op::Remove, wire::job_ref(job));
    }

    pub fn remove_finished(self: &Arc<Self>, jobs: &[u64]) {
        self.act(Op::RemoveFinished, wire::job_ids(jobs));
    }

    pub fn set_paused(self: &Arc<Self>, on: bool) {
        self.local_change(Op::Set, wire::setting(key::PAUSED, Some(&on.to_string())), |m| m.paused = on);
    }

    /// Re-checks finished rows' files (missing, bytes in later states).
    pub fn check_files(&self) {
        self.send(Op::CheckFiles, Obj::new());
    }

    /// Deletes the download's files for good (not to the Trash); the row stays, shown as gone.
    pub fn delete_files(self: &Arc<Self>, job: u64) {
        self.act(Op::DeleteFiles, wire::job_ref(job));
    }

    /// Deletes the download's files and downloads the link again with the current settings.
    pub fn redownload(self: &Arc<Self>, job: u64) {
        self.act(Op::Redownload, wire::job_ref(job));
    }

    /// "Ver" / "Abrir página": a file or a web address, opened by the back.
    pub fn open(&self, target: &str) {
        self.send(Op::Open, wire::url(target));
    }

    /// "Mostrar en Finder / carpeta", by the back.
    pub fn reveal(&self, file: &Path) {
        self.send(Op::Reveal, wire::path(file));
    }

    /// The back's videos folder, where it is.
    pub fn open_folder(&self) {
        self.send(Op::OpenFolder, Obj::new());
    }

    /// The tool output of a row, for Detalles (asked only while Detalles shows it); None after an error.
    pub fn output(&self, job: u64, answer: impl FnOnce(Option<String>) + Send + 'static) {
        self.ask_once(Op::Output, wire::job_ref(job), wire::read_text, answer);
    }

    /// The picture of a row's video (PNG); None: it has none (or the back answered an error).
    pub fn thumbnail(&self, job: u64, answer: impl FnOnce(Option<Vec<u8>>) + Send + 'static) {
        self.ask_once(Op::Thumbnail, wire::job_ref(job), wire::read_thumbnail, |png| answer(png.flatten()));
    }

    // ---------------------------------------------------------------- links coming in (IntakeHost)

    /// Downloads every link in text (re-downloads allowed); `answer`: whether the back found a link in it (None:
    /// it answered an error).
    pub fn submit(self: &Arc<Self>, text: &str, answer: impl FnOnce(Option<bool>) + Send + 'static) {
        self.ask_once(Op::Submit, wire::text(text), wire::read_found, answer);
        self.refresh();
    }

    /// The same with what is on the clipboard (the back reads it); `on_nothing_found` when nothing there was a link.
    pub fn submit_copied(self: &Arc<Self>, on_nothing_found: impl FnOnce() + Send + 'static) {
        self.ask_value(Op::SubmitCopied, Obj::new(), wire::read_found, |found| {
            if !found {
                on_nothing_found();
            }
        });
        self.refresh();
    }

    fn clear_notice(self: &Arc<Self>, op: Op) {
        self.local_change(op, Obj::new(), |m| m.notice = None);
    }

    /// Downloads the notice's links and clears it.
    pub fn accept_notice(self: &Arc<Self>) {
        self.clear_notice(Op::AcceptNotice);
    }

    pub fn dismiss_notice(self: &Arc<Self>) {
        self.clear_notice(Op::DismissNotice);
    }

    /// Puts text on the clipboard without the back's watcher downloading it (the back sets it).
    pub fn copy(&self, text: &str) {
        self.send(Op::Copy, wire::text(text));
    }

    // ---------------------------------------------------------------- Acciones (ActionsHost)

    /// Twice: first `asking` (the file is known), then with the site's answer.
    pub fn inspect(&self, job: u64, mut answer: impl FnMut(Inspection) + Send + 'static) {
        self.ask(Op::Inspect, wire::job_ref(job), true, move |m| {
            if let Some(i) = wire::read_inspection(&m) {
                answer(i);
            }
        });
    }

    /// None after an error.
    pub fn extract_audio(&self, job: u64, answer: impl FnOnce(Option<AudioResult>) + Send + 'static) {
        self.ask_once(Op::ExtractAudio, wire::job_ref(job), wire::read_audio, answer);
    }

    // ---------------------------------------------------------------- Ajustes (SetupHost)

    pub fn cookie_rows(&self, answer: impl FnOnce(Vec<CookieRow>) + Send + 'static) {
        self.ask_value(Op::CookieRows, Obj::new(), wire::read_cookie_rows, answer);
    }

    /// None after an error.
    pub fn find_residue(&self, answer: impl FnOnce(Option<Residue>) + Send + 'static) {
        self.ask_once(Op::FindResidue, Obj::new(), wire::read_residue, answer);
    }

    /// Deletes the residue found; the answer is what was freed (the back re-checks every path), None after an error.
    pub fn delete_residue(&self, residue: &Residue, answer: impl FnOnce(Option<Freed>) + Send + 'static) {
        self.ask_once(Op::DeleteResidue, wire::files(&residue.files), wire::read_freed, answer);
    }

    pub fn autostart(&self, answer: impl FnOnce(AutostartStatus) + Send + 'static) {
        self.ask_value(Op::Autostart, Obj::new(), wire::read_autostart, answer);
    }

    /// None after an error.
    pub fn set_autostart(&self, on: bool, answer: impl FnOnce(Option<AutostartStatus>) + Send + 'static) {
        self.ask_once(Op::SetAutostart, wire::on(on), wire::read_autostart, answer);
    }

    pub fn missing_tools(&self, answer: impl FnOnce(Vec<String>) + Send + 'static) {
        self.ask_value(Op::MissingTools, Obj::new(), wire::read_tools, answer);
    }

    /// Installs or upgrades the tools: progress lines (worded where they are shown), then done.
    pub fn install_tools(
        &self,
        mut progress: impl FnMut(Message) + Send + 'static,
        done: impl FnOnce() + Send + 'static,
    ) {
        let mut done = Some(done);
        self.ask(Op::InstallTools, Obj::new(), true, move |m| {
            if wire::is_end(&m) || wire::read_error(&m).is_some() {
                if let Some(d) = done.take() {
                    d();
                }
            } else {
                progress(wire::read_progress(&m));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use instatray_engine::{Quality, Site};
    use instatray_shared::job::Filter;
    use std::io::BufRead;
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// A scripted back: answers hello, "state" with the given body (the fixtures), "output", "submit" (nothing
    /// found), "inspect" (two replies) and "installTools" (progress, end); records every other request; sends
    /// what the test pushes into `events`.
    struct FakeBack {
        port: u16,
        requests: Arc<Mutex<Vec<Obj>>>,
        events: mpsc::Sender<String>,
    }

    impl FakeBack {
        fn start(state: Obj) -> FakeBack {
            let listener = TcpListener::bind(channel::loopback(0)).unwrap();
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
                        let ev = Event::parse(&ev).expect("an event");
                        let _ = writeln!(o, "{}", wire::event(ev));
                    }
                });
                let say = |v: Value| {
                    let _ = writeln!(out.lock().unwrap(), "{v}");
                };
                for line in BufReader::new(s).lines() {
                    let Ok(line) = line else { break };
                    if wire::read_hello(&line, wire::Side::Front).is_some() {
                        say(wire::hello(wire::Side::Back, Some(1)));
                        continue;
                    }
                    let m = wire::read_line(&line).expect("a request");
                    let (id, op) = wire::read_request(&m);
                    let op = op.to_string();
                    match op.as_str() {
                        "state" => {
                            let mut body = state.clone();
                            body.insert("id".into(), id.into());
                            say(Value::Object(body));
                        }
                        "output" => say(wire::reply(id, wire::text("line 1\nline 2"))),
                        "submit" => say(wire::reply(id, wire::found(false))),
                        "inspect" => {
                            let asking = Inspection {
                                file: Some("/v.mp4".into()),
                                exists: true,
                                file_height: 1080,
                                setting: Quality::P720,
                                own_setting: true,
                                planned_height: Inspection::ASKING,
                                original: false,
                            };
                            say(wire::reply(id, wire::inspection(&asking)));
                            let mut last = wire::inspection(&Inspection { planned_height: 720, ..asking });
                            last.extend(wire::end());
                            say(wire::reply(id, last));
                        }
                        "installTools" => {
                            say(wire::reply(id, wire::progress(&Message::new("brew upgrade"))));
                            say(wire::reply(id, wire::end()));
                        }
                        _ => say(wire::reply(id, Obj::new())),
                    }
                    seen.lock().unwrap().push(m);
                }
            });
            FakeBack { port, requests, events }
        }

        fn ops(&self) -> Vec<String> {
            self.requests.lock().unwrap().iter().map(|m| wire::read_request(m).1.to_string()).collect()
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
            FakeBack::start(crate::preview::fixture_state(&Request::default(), &crate::preview::Fixture::default()));
        let (dispatch, ui) = queue_dispatch();
        let r = Remote::connect(back.port, dispatch).expect("hello");
        let events = Arc::new(Mutex::new(Vec::new()));
        let (ev, closed) = (events.clone(), Arc::new(AtomicBool::new(false)));
        let c = closed.clone();
        r.start(move |e| ev.lock().unwrap().push(e.name().to_string()), move || c.store(true, Ordering::SeqCst));
        assert!(r.first_state());
        {
            let m = r.mirror.lock().unwrap();
            assert_eq!(m.queue_jobs().len(), 2);
            assert_eq!(m.finished_jobs().len(), 3);
            assert_eq!(m.shown().len(), 5);
            assert_eq!(m.filtered.as_ref().unwrap().count(Filter::FAILED), 2);
        }
        assert_eq!(r.prefs().quality(), Quality::P1080);
        assert!(crate::settings_view::videos_folder_label(r.prefs()).ends_with("Videos"));

        // the query travels with the state; a change asks at once
        let refreshed = Arc::new(AtomicBool::new(false));
        let rf = refreshed.clone();
        r.on_state(Window::Downloads, move || rf.store(true, Ordering::SeqCst));
        r.set_query(Request { status: Filter::FAILED, text: "insta".into(), ..Request::default() });
        wait_for(&ui);
        assert!(refreshed.load(Ordering::SeqCst));
        let last_state =
            back.requests.lock().unwrap().iter().rev().find(|m| wire::read_request(m).1 == Op::State.name()).cloned();
        let last_state = last_state.unwrap();
        let f = wire::read_with_filter(&last_state).unwrap();
        assert_eq!((f.status, f.text.as_str()), (Filter::FAILED, "insta"));

        // actions, each with its fields
        let first = r.mirror.lock().unwrap().queue[0];
        r.to_top(first);
        r.remove_finished(&[4, 5]);
        r.prefs().set_watching(false);
        r.set_paused(true);
        assert!(r.mirror.lock().unwrap().paused, "shown at once");
        r.reveal(Path::new("/v/a.mp4"));
        wait_until("requests", || back.ops().contains(&Op::Reveal.name().to_string()));
        let reqs = back.requests.lock().unwrap().clone();
        let find = |op: Op| reqs.iter().find(|m| wire::read_request(m).1 == op.name()).cloned().unwrap();
        assert_eq!(wire::read_job_ref(&find(Op::Top)), Some(first));
        assert_eq!(wire::read_job_ids(&find(Op::RemoveFinished)), [4, 5]);
        let sets: Vec<(String, Option<String>)> =
            reqs.iter().filter(|m| wire::read_request(m).1 == Op::Set.name()).map(wire::read_setting).collect();
        let set = |k: &str, v: &str| (k.to_string(), Some(v.to_string()));
        assert_eq!(sets, [set(key::WATCHING, "false"), set(key::PAUSED, "true")]);
        assert_eq!(wire::read_path(&find(Op::Reveal)), Path::new("/v/a.mp4"));
        // the states asked after the pause are the back's word: the fake back says it isn't paused
        wait_until("the back's word on the pause", || !r.paused());
        while let Ok(t) = ui.recv_timeout(Duration::from_millis(300)) {
            t();
        }

        // async replies by id, on the UI thread
        let got = Arc::new(Mutex::new(Vec::<String>::new()));
        let g = got.clone();
        r.output(first, move |text| g.lock().unwrap().push(text.unwrap_or_default()));
        let g = got.clone();
        r.submit("nothing here", move |found| g.lock().unwrap().push(format!("found {found:?}")));
        let g = got.clone();
        r.inspect(first, move |i| g.lock().unwrap().push(format!("planned {}", i.planned_height)));
        let (g, g2) = (got.clone(), got.clone());
        r.install_tools(move |p| g.lock().unwrap().push(p.text()), move || g2.lock().unwrap().push("done".into()));
        wait_until("answers", || {
            while let Ok(t) = ui.try_recv() {
                t();
            }
            got.lock().unwrap().len() >= 6
        });
        let got = got.lock().unwrap().clone();
        for want in ["line 1\nline 2", "found Some(false)", "planned -1", "planned 720", "brew upgrade", "done"] {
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

    /// Every request ends in `waiting` once answered: a found link, a found nothing, an error.
    #[test]
    fn answers_end_their_requests() {
        let r = Remote::offline(
            &Obj::new(),
            Request::default(),
            Box::new(|op, m| match op {
                Op::Submit => Some(wire::found(wire::read_text(m) == "https://youtu.be/a")),
                Op::InstallTools | Op::Inspect | Op::MissingTools | Op::FindResidue | Op::Output => {
                    Some(wire::error("unknown op"))
                }
                _ => None,
            }),
        );
        let said = Arc::new(Mutex::new(Vec::<String>::new()));
        let s = said.clone();
        r.submit("https://youtu.be/a", move |f| {
            if f == Some(false) {
                s.lock().unwrap().push("nothing in a link".into());
            }
        });
        let s = said.clone();
        r.submit("hola", move |f| {
            if f == Some(false) {
                s.lock().unwrap().push("nothing found".into());
            }
        });
        let (s, s2) = (said.clone(), said.clone());
        r.install_tools(move |p| s.lock().unwrap().push(p.text()), move || s2.lock().unwrap().push("done".into()));
        let s = said.clone();
        r.inspect(1, move |_| s.lock().unwrap().push("inspected".into()));
        // an error is never read as an answer: no "nothing missing", no "no leftovers", no empty output
        let s = said.clone();
        r.missing_tools(move |m| s.lock().unwrap().push(format!("missing {m:?}")));
        let s = said.clone();
        r.find_residue(move |found| s.lock().unwrap().push(format!("residue {:?}", found.map(|f| f.files))));
        let s = said.clone();
        r.output(1, move |out| s.lock().unwrap().push(format!("output {out:?}")));
        assert_eq!(*said.lock().unwrap(), ["nothing found", "done", "residue None", "output None"]);
        assert!(r.waiting.lock().unwrap().is_empty(), "nothing left waiting");
    }

    #[test]
    fn nobody_listening() {
        let port = TcpListener::bind(channel::loopback(0)).unwrap().local_addr().unwrap().port();
        assert!(Remote::connect(port, Arc::new(|t: Task| t())).is_none());
    }

    #[test]
    fn choices_read_from_states_and_sent_as_set() {
        use instatray_engine::Quality;
        use instatray_shared::prefs::Appearance;
        use instatray_shared::query::Sort;
        let sent = Arc::new(Mutex::new(Vec::new()));
        let s = sent.clone();
        let prefs = Props::from([
            (key::QUALITY.to_string(), Quality::P1080.name().to_string()),
            (key::of(key::SITE, Site::KICK), "off".to_string()),
        ]);
        let state = wire::state(&wire::State { prefs, ..wire::State::default() });
        let r = Remote::offline(
            &state,
            Request::default(),
            Box::new(move |op, m| {
                if op == Op::Set {
                    let (k, v) = wire::read_setting(m);
                    s.lock().unwrap().push(format!("{k}={}", v.as_deref().unwrap_or("null")));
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
        p.set_sort(Sort::TITLE);
        assert!(!p.is_watching() && p.sort() == Sort::TITLE, "shown at once");
        assert_eq!(*sent.lock().unwrap(), ["watching=false", "sort=TITLE"], "what changes nothing isn't sent");
        // a newer state is the back's word
        let mut newer = Props::new();
        newer.insert(key::DETAILS.into(), "true".into());
        reload(p, &newer);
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
