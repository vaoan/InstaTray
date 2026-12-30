//! The whole channel, both ends real: the window's `Remote` talking over loopback to the back's `BackLink`, which
//! serves the back's own parts (queue, link intake, Acciones, Ajustes, choices) built in a temporary folder. No
//! worker runs, so nothing downloads; nothing opens a Finder window or touches the user's folders.

use instatray::backlink::{Back, BackLink};
use instatray::channel::{self, Handoff};
use instatray::cookiefiles::CookieFiles;
use instatray::hosts::QueueStatus;
use instatray::intake::LinkIntake;
use instatray::job::{Job, Status};
use instatray::jobfiles::JobFiles;
use instatray::message::Message;
use instatray::ops::Event;
use instatray::prefs::Prefs;
use instatray::query::Request;
use instatray::queue::DownloadQueue;
use instatray::setup::Setup;
use instatray::thumbs::Thumbs;
use instatray::toolsetup::ToolSetup;
use instatray::tray::Ui;
use instatray_engine::{Link, Quality, Site};
use instatray_shared::prefs::key;
use instatray_window::remote::{Remote, Task};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct Quiet;

impl Ui for Quiet {
    fn status(&self, _: &Message) {}
    fn status_idle(&self) {}
    fn notify(&self, _: &str, _: &str) {}
    fn notify_done(&self, _: &str, _: &str, _: &std::path::Path) {}
    fn refresh(&self) {}
    fn refresh_tooltip(&self) {}
}

/// Hands the front's connection to a `BackLink` (as frontlink.rs does), and keeps it for the events.
struct Front {
    back: Back,
    link: Arc<Mutex<Option<Arc<BackLink>>>>,
}

impl Handoff for Front {
    fn take(&self, socket: TcpStream, input: BufReader<TcpStream>, hello: &str) -> bool {
        let Some((link, _)) = BackLink::accept(&socket, hello, self.back.clone()) else { return false };
        *self.link.lock().unwrap() = Some(link.clone());
        std::thread::spawn(move || link.serve(input, || {}));
        true
    }
}

struct World {
    dir: PathBuf,
    queue: Arc<DownloadQueue>,
    prefs: Arc<Prefs>,
    link: Arc<Mutex<Option<Arc<BackLink>>>>,
    port: u16,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The back's parts in a folder of their own; one finished download (with its file) already in the list.
fn world(name: &str) -> World {
    world_with(name, &[])
}

/// `world`, with more finished downloads saved before that one in jobs.tsv.
fn world_with(name: &str, earlier: &[&instatray::job::JobRef]) -> World {
    instatray::log::to(None);
    let dir = std::env::temp_dir().join(format!("instatray-channel-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("Videos")).unwrap();
    std::fs::create_dir_all(dir.join("Downloads")).unwrap();
    let video = dir.join("Videos").join("baile.mp4");
    std::fs::write(&video, b"not really a video").unwrap();
    let done = Job::new(
        Link::new(Site::TIKTOK, "tt:3".into(), "https://www.tiktok.com/@a/video/3".into()),
        instatray::time::now_ms(),
    );
    {
        let mut s = done.state();
        s.status = Status::DONE;
        s.title = "Baile viral".into();
        s.files = vec![video.to_string_lossy().into_owned()];
    }
    let lines: Vec<String> =
        earlier.iter().map(|j| instatray::jobline::to_line(j)).chain([instatray::jobline::to_line(&done)]).collect();
    std::fs::write(dir.join("jobs.tsv"), lines.join("\n") + "\n").unwrap();
    std::fs::write(dir.join("downloaded.txt"), "tt:3\n").unwrap();

    let mut start = instatray_shared::prefs::Props::new();
    start.insert(key::VIDEOS_DIR.into(), dir.join("Videos").to_string_lossy().into_owned());
    let prefs = Arc::new(Prefs::memory(start));
    let cookies = Arc::new(CookieFiles::new(prefs.clone(), dir.join("Downloads")));
    let ui: Arc<dyn Ui> = Arc::new(Quiet);
    let queue = DownloadQueue::new(&dir, prefs.clone(), cookies.clone(), ui.clone());
    let tools = ToolSetup::new(ui.clone(), queue.clone());
    queue.set_tools(tools.clone());
    queue.load();
    let intake = LinkIntake::new(prefs.clone(), queue.clone(), ui);
    let back = Back {
        queue: queue.clone(),
        intake,
        actions: Arc::new(JobFiles::new(prefs.clone(), cookies.clone(), Thumbs::new(dir.join("thumbs")))),
        setup: Arc::new(Setup::new(prefs.clone(), cookies, tools, queue.clone())),
        prefs: prefs.clone(),
    };
    let link = Arc::new(Mutex::new(None));
    let listener = channel::bind(0).unwrap();
    let port = listener.local_addr().unwrap().port();
    channel::serve(listener, |cmd: &str| format!("echo {cmd}"), Front { back, link: link.clone() });
    World { dir, queue, prefs, link, port }
}

fn wait_until(what: &str, f: impl Fn() -> bool) {
    for _ in 0..500 {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {what}");
}

fn connect(w: &World) -> Arc<Remote> {
    // the "UI thread" is whichever thread the reply arrives on: nothing here needs one
    Remote::connect(w.port, Arc::new(|t: Task| t())).expect("hello")
}

/// Asks for a state until the mirror shows what is wanted.
fn shows(r: &Arc<Remote>, what: &str, f: impl Fn(&Remote) -> bool) {
    wait_until(what, || {
        r.refresh();
        std::thread::sleep(Duration::from_millis(5));
        f(r)
    });
}

fn key_status(r: &Remote, key: &str) -> Option<Status> {
    r.with_mirror(|m| m.by_key(key).map(|j| j.status))
}

fn id_of(r: &Remote, key: &str) -> u64 {
    r.id_by_key(key).expect(key)
}

#[test]
fn finished_rows_come_newest_first() {
    // saved oldest first: the state still lists the finished rows newest first (PROTOCOL.md)
    let old = Job::new(Link::new(Site::X, "x:1".into(), "https://x.com/a/status/1".into()), 1_000);
    old.state().status = Status::FAILED;
    let w = world_with("order", &[&old]);
    let r = connect(&w);
    r.start(|_| {}, || {});
    assert!(r.first_state());
    let keys: Vec<String> = r.with_mirror(|m| m.finished_jobs().iter().map(|j| j.link.key.clone()).collect());
    assert_eq!(keys, ["tt:3", "x:1"]);
}

#[test]
fn text_commands_still_answer() {
    let w = world("text");
    let mut s = TcpStream::connect(channel::loopback(w.port)).unwrap();
    s.write_all(b"queue\n").unwrap();
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).unwrap();
    assert_eq!(line.trim(), "echo queue");
}

#[test]
fn the_window_drives_the_back() {
    let w = world("drive");
    let r = connect(&w);
    let events = Arc::new(Mutex::new(Vec::<String>::new()));
    let closed = Arc::new(AtomicBool::new(false));
    let (ev, c) = (events.clone(), closed.clone());
    r.start(move |e| ev.lock().unwrap().push(e.name().to_string()), move || c.store(true, Ordering::SeqCst));
    assert!(r.first_state());
    assert_eq!(key_status(&r, "tt:3"), Some(Status::DONE), "the saved list");
    assert_eq!(r.prefs().videos_dir(), w.prefs.videos_dir(), "the back's choices");

    // a pasted link: the back's intake finds it and queues it (no worker: it waits)
    let nothing = Arc::new(AtomicBool::new(false));
    let n = nothing.clone();
    r.submit("mira https://www.youtube.com/watch?v=dQw4w9WgXcQ", move |f| n.store(f == Some(false), Ordering::SeqCst));
    shows(&r, "the new row", |r| key_status(r, "yt:dQw4w9WgXcQ") == Some(Status::QUEUED));
    assert!(w.queue.is_queued("yt:dQw4w9WgXcQ"));
    let n = nothing.clone();
    r.submit("nada que bajar aquí", move |f| n.store(f == Some(false), Ordering::SeqCst));
    wait_until("nothing found", || nothing.load(Ordering::SeqCst));

    // the row's buttons, each a request the queue carries out
    r.submit("https://www.youtube.com/watch?v=aaaaaaaaaaa", |_| {});
    shows(&r, "a second row", |r| r.with_mirror(|m| m.queue.len() == 2));
    let second = id_of(&r, "yt:aaaaaaaaaaa");
    r.to_top(second);
    shows(&r, "moved first", |r| r.with_mirror(|m| m.queue.first() == Some(&second)));
    let first = id_of(&r, "yt:dQw4w9WgXcQ");
    r.cancel(first);
    shows(&r, "cancelled", |r| key_status(r, "yt:dQw4w9WgXcQ") == Some(Status::CANCELLED));
    r.retry(first);
    shows(&r, "queued again", |r| key_status(r, "yt:dQw4w9WgXcQ") == Some(Status::QUEUED));
    r.remove(second);
    shows(&r, "removed", |r| key_status(r, "yt:aaaaaaaaaaa").is_none());
    assert!(!w.queue.is_queued("yt:aaaaaaaaaaa"));

    // choices and the pause reach the back's own
    r.prefs().set_quality(Quality::P480);
    r.prefs().set_site_on(Site::X, false);
    r.set_paused(true);
    wait_until("the choices", || {
        w.prefs.quality() == Quality::P480 && !w.prefs.site_on(Site::X) && w.queue.is_paused()
    });

    // the query travels with each state: the back filters and counts
    r.set_query(Request { status: instatray::job::Filter::DONE, ..Request::default() });
    shows(&r, "only the finished row", |r| {
        r.with_mirror(|m| {
            m.shown().len() == 1 && m.filtered.as_ref().is_some_and(|f| f.count(instatray::job::Filter::ALL) == 2)
        })
    });

    // Ajustes asks the machine through the back
    let got = Arc::new(Mutex::new(Vec::<String>::new()));
    let g = got.clone();
    r.cookie_rows(move |rows| g.lock().unwrap().push(format!("rows {}", rows.len())));
    let g = got.clone();
    r.output(first, move |t| g.lock().unwrap().push(format!("output {}", t.unwrap_or_default().len())));
    let g = got.clone();
    r.thumbnail(first, move |png| g.lock().unwrap().push(format!("thumbnail {}", png.is_some())));
    wait_until("answers", || got.lock().unwrap().len() == 3);
    let got = got.lock().unwrap().clone();
    assert!(got.contains(&format!("rows {}", Site::named().len())), "{got:?}");
    assert!(got.contains(&"thumbnail false".to_string()), "a waiting row has no picture: {got:?}");

    // Borrar archivo: the file goes, the row stays (as gone)
    let done = id_of(&r, "tt:3");
    let video = w.dir.join("Videos").join("baile.mp4");
    r.delete_files(done);
    wait_until("the file deleted", || !video.exists());
    shows(&r, "the row says gone", |r| r.job(done).is_some_and(|j| j.missing));

    // events from the back, then the back closes the connection
    let link = w.link.lock().unwrap().clone().expect("the front's link");
    link.event(Event::Show);
    wait_until("show", || events.lock().unwrap().contains(&"show".to_string()));
    link.close();
    wait_until("closed", || closed.load(Ordering::SeqCst));
}
