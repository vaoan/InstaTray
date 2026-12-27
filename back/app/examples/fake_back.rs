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
//!   event NAME / close         an event to the front / the connection closed

use instatray::backlink::{Back, BackLink};
use instatray::channel::{self, Handoff};
use instatray::hosts::{
    ActionsHost, AudioOutcome, AudioResult, CookieRow, Inspection, IntakeHost, Many, Once, QueueHost, Residue,
    SetupHost,
};
use instatray::job::{Job, JobRef, Notice, Status};
use instatray::prefs::Prefs;
use instatray::{autostart, time};
use instatray_engine::{Link, Quality, Site};
use std::io::BufReader;
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Fake {
    queue: Mutex<Vec<JobRef>>,
    finished: Mutex<Vec<JobRef>>,
    calls: Mutex<Vec<String>>,
    paused: Mutex<bool>,
}

impl Fake {
    fn call(&self, c: String) {
        self.calls.lock().unwrap().push(c);
    }

    fn find(&self, key: &str) -> Option<JobRef> {
        let q = self.queue.lock().unwrap();
        let f = self.finished.lock().unwrap();
        q.iter().chain(f.iter()).find(|j| j.link.key == key).cloned()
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

impl QueueHost for Fake {
    fn queue_snapshot(&self) -> Vec<JobRef> {
        self.queue.lock().unwrap().clone()
    }
    fn finished_snapshot(&self) -> Vec<JobRef> {
        self.finished.lock().unwrap().clone()
    }
    fn tools_busy(&self) -> bool {
        false
    }
    fn move_job(&self, job: &JobRef, delta: i32) {
        self.call(format!("move {} {delta}", job.link.key));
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
    fn is_paused(&self) -> bool {
        *self.paused.lock().unwrap()
    }
    fn set_paused(&self, on: bool) {
        *self.paused.lock().unwrap() = on;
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
    fn submit(&self, text: &str, on_nothing_found: Once<()>) {
        self.call(format!("submit {text}"));
        if text.trim().is_empty() {
            on_nothing_found(());
        }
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
            file: job.state().files.first().map(PathBuf::from),
            exists: true,
            file_height: 1080,
            setting: Quality::P720,
            own_setting: true,
            planned_height: 720,
            original: false,
        });
    }
    fn extract_audio(&self, _: &JobRef, answer: Once<AudioResult>) {
        answer(AudioResult {
            outcome: AudioOutcome::SAVED,
            file: Some("/tmp/a.m4a".into()),
            codec: "aac".into(),
            encoder: "copy".into(),
            tried: 1,
        });
    }
}

impl SetupHost for Fake {
    fn cookies_summary(&self, answer: Once<String>) {
        answer("Cookies: Instagram, YouTube".into());
    }
    fn cookie_rows(&self, answer: Once<Vec<CookieRow>>) {
        let row = |site, name: &str, file: Option<&str>, chosen, on| CookieRow {
            site,
            name: name.into(),
            file: file.map(PathBuf::from),
            chosen,
            on,
        };
        answer(vec![
            row(Site::INSTAGRAM, "Instagram", Some("/tmp/www.instagram.com_cookies.txt"), false, true),
            row(Site::YOUTUBE, "YouTube", Some("/tmp/youtube.txt"), true, true),
            row(Site::TIKTOK, "TikTok", None, false, false),
            row(Site::X, "X", None, false, true),
        ]);
    }
    fn find_residue(&self, answer: Once<Residue>) {
        answer(Residue { files: vec![], bytes: 0, folder_unreadable: false });
    }
    fn delete_residue(&self, _: Residue, _: Once<String>) {}
    fn autostart(&self, answer: Once<autostart::Status>) {
        answer(autostart::Status { state: autostart::State::ON, other: String::new() });
    }
    fn set_autostart(&self, _: bool, answer: Once<autostart::Status>) {
        answer(autostart::Status { state: autostart::State::ON, other: String::new() });
    }
    fn missing_tools(&self) -> Vec<String> {
        vec![]
    }
    fn install_tools(&self, _: Many<String>, done: Once<()>) {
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
        if !hello.contains("\"front\"") {
            return false;
        }
        let Ok(link) = BackLink::new(&socket, self.0.back.clone()) else { return false };
        *self.0.link.lock().unwrap() = Some(link.clone());
        std::thread::spawn(move || link.serve(input, || {}));
        true
    }
}

fn main() {
    instatray::log::to(None);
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
    let f1 = job(Site::OTHER, "ytdl:Generic:4", now - 20 * 60_000, Status::FAILED, "");
    f1.state().message = "No deja bajar este video fuera de su página".into();
    f1.state().author = "bailarina_23".into();
    f1.add_output("[generic] Extracting URL: https://embed.ejemplo.com/video/123");
    f1.add_output("ERROR: HTTP Error 403: Forbidden");
    let f2 = job(Site::INSTAGRAM, "ig:5", now - 60 * 60_000, Status::FAILED, &"Un título larguísimo ".repeat(15));
    f2.state().message = "Faltan las cookies de Instagram".into();
    *fake.finished.lock().unwrap() = vec![done, f1, f2];

    let mut start = instatray::settings::Props::new();
    start.insert("quality".into(), Quality::P1080.name().into());
    start.insert(format!("quality.{}", Site::YOUTUBE.name()), Quality::P720.name().into());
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
                if let Some(j) = fake.find(a) {
                    j.state().percent = b.parse().unwrap_or(0);
                }
            }
            "status" => {
                if let (Some(j), Some(st)) = (fake.find(a), Status::parse(b)) {
                    j.state().status = st;
                }
            }
            "dropfinished" => {
                fake.finished.lock().unwrap().remove(0);
            }
            "published" => {
                if let Some(j) = fake.finished.lock().unwrap().first() {
                    j.state().published = a.into();
                }
            }
            "id" => return fake.find(a).map_or("none".into(), |j| j.id.to_string()),
            "event" | "close" => {
                let Some(link) = f.link.lock().unwrap().clone() else { return "no front".into() };
                if cmd == "event" {
                    link.event(a);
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
