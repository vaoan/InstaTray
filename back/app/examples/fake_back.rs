//! A back for trying the window without the real one: the real `BackLink` serving fake parts with fixed rows,
//! recording what the front asks for (`instatray-window --port N --show` against it). `fake_back PORT` (0 = any
//! free port) prints the port it took, then serves. Besides the front's hello it answers text lines, to look
//! inside and change things:
//!   calls                      what the front asked for, " | "-separated
//!   pref KEY                   the back's value of a setting ("null" when unset)
//!   watching true|false        the tray switch flipped in the back
//!   percent KEY N              a row's progress
//!   status KEY STATUS          a row's status (QUEUED, DOWNLOADING, DONE, FAILED, CANCELLED)
//!   dropfinished               the first finished row goes away
//!   published DATE             the first finished row's publication date
//!   id KEY                     a row's id
//!   clip TEXT                  what the window's Descargar finds copied (empty: it asks for a link)
//!   event NAME / close         an event to the front / the connection closed

use instatray::backlink::{Back, BackLink};
use instatray::channel::{self, Handoff};
use instatray::hosts::{ActionsHost, IntakeHost, Many, QueueHost, QueueStatus, Reply, SetupHost};
use instatray::job::{Job, JobRef, Notice, Status};
use instatray::ops::Event;
use instatray::prefs::{key, Prefs};
use instatray::queue::reason_message;
use instatray::replies::{
    AudioOutcome, AudioResult, AutostartState, AutostartStatus, CookieRow, Freed, Inspection, Residue, THUMB_H, THUMB_W,
};
use instatray::time;
use instatray_engine::{fetch, Link, Quality, Site};
use std::io::BufReader;
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Fake {
    queue: Mutex<Vec<JobRef>>,
    finished: Mutex<Vec<JobRef>>,
    calls: Mutex<Vec<String>>,
    paused: AtomicBool,
    /// What "Descargar" finds on the clipboard (`clip TEXT`).
    clip: Mutex<String>,
}

impl Fake {
    fn call(&self, c: String) {
        self.calls.lock().unwrap().push(c);
    }
}

fn job(site: Site, key: &str, at: i64, status: Status, title: &str) -> JobRef {
    let j = Job::new(Link::new(site, key.into(), format!("https://embed.ejemplo.com/video/{key}")), at);
    {
        let mut s = j.state();
        s.status = status;
        s.title = title.into();
    }
    j
}

impl QueueStatus for Fake {
    fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }
    fn tools_busy(&self) -> bool {
        false
    }
}

impl QueueHost for Fake {
    fn queue_snapshot(&self) -> Vec<JobRef> {
        self.queue.lock().unwrap().clone()
    }
    fn finished_snapshot(&self) -> Vec<JobRef> {
        self.finished.lock().unwrap().clone()
    }
    fn to_top(&self, job: &JobRef) {
        self.call(format!("top {}", job.link.key));
    }
    fn cancel(&self, job: &JobRef) {
        self.call(format!("cancel {}", job.link.key));
    }
    fn cancel_all(&self) {}
    fn retry(&self, _: &JobRef) {}
    fn remove(&self, _: &JobRef) {}
    fn remove_finished(&self, which: &dyn Fn(&JobRef) -> bool) {
        for j in self.finished_snapshot() {
            if which(&j) {
                self.call(format!("removeFinished {}", j.link.key));
            }
        }
    }
    fn set_paused(&self, on: bool) {
        self.paused.store(on, Ordering::Relaxed);
        self.call(format!("paused {on}"));
    }
    fn check_files(&self) {}
    fn delete_files(&self, _: &JobRef) {}
    fn redownload(&self, _: &JobRef) {}
    fn output(&self, job: &JobRef) -> String {
        format!("out of {}", job.link.key)
    }
}

impl IntakeHost for Fake {
    fn submit(&self, text: &str) -> bool {
        self.call(format!("submit {text}"));
        !text.trim().is_empty()
    }
    /// The clipboard as `clip TEXT` set it (nothing at first: Descargar asks for a link).
    fn submit_copied(&self) -> bool {
        let clip = self.clip.lock().unwrap().clone();
        self.call(format!("submitCopied {clip}"));
        !clip.trim().is_empty()
    }
    fn notice(&self) -> Option<Notice> {
        None
    }
    fn accept_notice(&self) {}
    fn dismiss_notice(&self) {}
    fn copy_to_clipboard_silently(&self, text: &str) {
        self.call(format!("copy {text}"));
    }
}

impl ActionsHost for Fake {
    /// A 1080p file that would now come at 720p.
    fn inspect(&self, job: &JobRef, answer: Many<Inspection>) {
        answer(Inspection {
            file: job.first_file(),
            exists: true,
            file_height: 1080,
            setting: Quality::P720,
            own_setting: true,
            planned_height: 720,
            original: false,
        });
    }
    fn extract_audio(&self, _: &JobRef, answer: Reply<AudioResult>) {
        answer(AudioResult {
            outcome: AudioOutcome::SAVED,
            file: Some("/tmp/a.m4a".into()),
            codec: "aac".into(),
            encoder: "copy".into(),
            tried: 1,
        });
    }
    /// A finished row's picture: its site's tile, cut to a thumbnail; nothing for the others.
    fn thumbnail(&self, job: &JobRef, answer: Reply<Option<Vec<u8>>>) {
        self.call(format!("thumbnail {}", job.link.key));
        let done = job.status() == Status::DONE;
        let tile = instatray_icon::render(
            128,
            instatray_icon::Palette::for_site(job.link.site.name()),
            instatray_icon::Mark::Arrow,
            None,
        );
        answer(done.then(|| instatray_icon::cover_png(&tile, THUMB_W, THUMB_H)).flatten());
    }
}

impl SetupHost for Fake {
    fn cookie_rows(&self, answer: Reply<Vec<CookieRow>>) {
        let row = |site, file: Option<&str>, chosen, on| CookieRow { site, file: file.map(PathBuf::from), chosen, on };
        answer(vec![
            row(Site::INSTAGRAM, Some("/tmp/www.instagram.com_cookies.txt"), false, true),
            row(Site::YOUTUBE, Some("/tmp/youtube.txt"), true, true),
            row(Site::TIKTOK, None, false, false),
            row(Site::X, None, false, true),
        ]);
    }
    fn find_residue(&self, answer: Reply<Residue>) {
        answer(Residue { files: vec![], bytes: 0, folder_unreadable: false });
    }
    /// Nothing is deleted: the files count as freed (none were listed anyway).
    fn delete_residue(&self, files: Vec<PathBuf>, answer: Reply<Freed>) {
        self.call(format!("deleteResidue {}", files.len()));
        answer(Freed { count: files.len() as u64, bytes: 0 });
    }
    fn autostart(&self, answer: Reply<AutostartStatus>) {
        answer(AutostartStatus::of(AutostartState::ON));
    }
    fn set_autostart(&self, _: bool, answer: Reply<AutostartStatus>) {
        answer(AutostartStatus::of(AutostartState::ON));
    }
    fn missing_tools(&self, answer: Reply<Vec<String>>) {
        answer(vec![]);
    }
    fn install_tools(&self, _: Many<instatray::message::Message>, done: Reply<()>) {
        done(());
    }
}

struct Front {
    back: Back,
    link: Mutex<Option<Arc<BackLink>>>,
}

/// The channel's handoff (the trait is the library's, Arc is std's: a type of our own between them).
struct Handle(Arc<Front>);

impl Handoff for Handle {
    fn take(&self, socket: TcpStream, input: BufReader<TcpStream>, hello: &str) -> bool {
        let Some((link, _)) = BackLink::accept(&socket, hello, self.0.back.clone()) else { return false };
        *self.0.link.lock().unwrap() = Some(link.clone());
        std::thread::spawn(move || link.serve(input, || {}));
        true
    }
}

fn main() {
    let port: u16 = std::env::args().nth(1).and_then(|p| p.parse().ok()).unwrap_or(0);
    let fake = Arc::new(Fake::default());
    let now = time::now_ms();
    let dl = job(Site::YOUTUBE, "yt:1", now, Status::DOWNLOADING, "Cómo hacer pan casero en 10 minutos");
    {
        let mut s = dl.state();
        s.percent = 45;
        s.speed = "2.1 MB/s".into();
        s.eta = "0:12".into();
    }
    let waiting = job(Site::INSTAGRAM, "ig:2", now, Status::QUEUED, "Reel de @fulano");
    waiting.state().author = "fulano".into();
    *fake.queue.lock().unwrap() = vec![dl, waiting];
    let done = job(Site::TIKTOK, "tt:3", now - 5 * 60_000, Status::DONE, "Baile viral #fyp");
    {
        let mut s = done.state();
        s.files = vec!["/tmp/baile.mp4".into()];
        s.bytes = 12_582_912;
    }
    // the failures say what the real back says (queue::reason_message), so they follow the language too
    let f1 = job(Site::EMBED, "embed:ejemplo.com:4", now - 20 * 60_000, Status::FAILED, "");
    f1.state().message = reason_message(fetch::PAGE_ONLY, &f1.link);
    f1.state().author = "bailarina_23".into();
    f1.add_output("[generic] Extracting URL: https://embed.ejemplo.com/video/123");
    f1.add_output("ERROR: HTTP Error 403: Forbidden");
    let f2 = job(Site::INSTAGRAM, "ig:5", now - 60 * 60_000, Status::FAILED, &"Un título larguísimo ".repeat(15));
    f2.state().message = reason_message(fetch::LOGIN_NEEDED, &f2.link);
    *fake.finished.lock().unwrap() = vec![done, f1, f2];

    let mut start = instatray::prefs::Props::new();
    start.insert(key::QUALITY.into(), Quality::P1080.name().into());
    start.insert(key::of(key::QUALITY, Site::YOUTUBE), Quality::P720.name().into());
    let prefs = Arc::new(Prefs::memory(start));
    let f = fake.clone();
    prefs.on_change(move |key| f.call(format!("pref {key}")));
    let back = Back {
        queue: fake.clone(),
        intake: fake.clone(),
        actions: fake.clone(),
        setup: fake.clone(),
        prefs: prefs.clone(),
    };
    let front = Arc::new(Front { back, link: Mutex::new(None) });

    let listener = channel::bind(port).expect("port");
    println!("{}", listener.local_addr().unwrap().port());
    let f = front.clone();
    let commands = move |line: &str| -> String {
        let mut parts = line.splitn(3, ' ');
        let (cmd, a, b) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        match cmd {
            "calls" => return fake.calls.lock().unwrap().join(" | "),
            "pref" => return prefs.snapshot().get(a).cloned().unwrap_or_else(|| "null".into()),
            "watching" => prefs.set_watching(a == "true"),
            "percent" => {
                if let Some(j) = fake.find_key(a) {
                    j.state().percent = b.parse().unwrap_or(0);
                }
            }
            "status" => {
                if let (Some(j), Some(st)) = (fake.find_key(a), Status::parse(b)) {
                    j.state().status = st;
                }
            }
            "dropfinished" => {
                let mut finished = fake.finished.lock().unwrap();
                if finished.is_empty() {
                    return "no finished row".into();
                }
                finished.remove(0);
            }
            "published" => {
                if let Some(j) = fake.finished.lock().unwrap().first() {
                    j.state().published = a.into();
                }
            }
            "clip" => *fake.clip.lock().unwrap() = [a, b].join(" ").trim().to_string(),
            "id" => return fake.find_key(a).map_or("none".into(), |j| j.id.to_string()),
            "event" | "close" => {
                let Some(link) = f.link.lock().unwrap().clone() else { return "no front".into() };
                if cmd == "event" {
                    let Some(e) = Event::parse(a) else { return "unknown event".into() };
                    link.event(e);
                } else {
                    link.close();
                }
            }
            _ => return "unknown command".into(),
        }
        "ok".into()
    };
    channel::serve(listener, commands, Handle(front));
    loop {
        std::thread::park();
    }
}
