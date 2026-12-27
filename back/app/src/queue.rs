//! The downloads: the list the window shows (saved in jobs.tsv), the ordered queue of the ones that wait, and the
//! one worker thread that runs them through fetch, retries the ones that fail for a passing reason and records the
//! finished ones in the history (downloaded.txt). (Port of DownloadQueue.java.)

use crate::cookiefiles::CookieFiles;
use crate::hosts::QueueHost;
use crate::job::{self, Job, JobRef, Status};
use crate::lang;
use crate::message::Message;
use crate::names;
use crate::opener;
use crate::prefs::{BackPrefs, Prefs};
use crate::residues::Running;
use crate::time::now_ms;
use crate::toolsetup::{self, Gate, ToolSetup};
use crate::tray::{Source, Ui};
use instatray_engine::fetch::{self, FetchResult, Listener, Outcome, Request};
use instatray_engine::Cancel;
use instatray_engine::{links, progress, Engine, Link, Quality, Site};
use std::collections::{HashSet, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::time::Duration;

const MAX_JOBS: usize = 200;
/// The published-date lookups (`start_details`): first after the startup work, then this often while busy …
const DETAILS_FIRST: Duration = Duration::from_secs(20);
const DETAILS_RECHECK: Duration = Duration::from_secs(60);
/// … one video at a time, this far apart (longer after no answer), each given this long.
const DETAILS_GAP: Duration = Duration::from_secs(3);
const DETAILS_GAP_NO_ANSWER: Duration = Duration::from_secs(5);
const DETAILS_TIMEOUT: Duration = Duration::from_secs(45);

/// The waiting jobs in download order (includes automatic retries waiting for their delay) and the one running:
/// one lock, so a job is never both or neither.
#[derive(Default)]
struct Pending {
    list: VecDeque<JobRef>,
    current: Option<JobRef>,
}

pub struct DownloadQueue {
    jobs_file: PathBuf,
    history_file: PathBuf,
    prefs: Arc<Prefs>,
    cookies: Arc<CookieFiles>,
    tools: OnceLock<Arc<ToolSetup>>,
    /// Fixed tool paths instead of looking for them (the tests' fake tools).
    tool_paths: OnceLock<toolsetup::Located>,
    ui: Arc<dyn Ui>,
    me: OnceLock<Weak<DownloadQueue>>,

    /// Newest first.
    jobs: Mutex<Vec<JobRef>>,
    pending: Mutex<Pending>,
    wakeup: Condvar,
    paused: AtomicBool,
    /// True while tools are installed or upgraded: the queue waits so yt-dlp is never replaced mid-download.
    tools_busy: AtomicBool,
    /// Keys of everything downloaded so far (the history file).
    done: Mutex<HashSet<String>>,
    /// Keys of what is downloading or waiting.
    queued: Mutex<HashSet<String>>,
    active_site: Mutex<Option<Site>>,
    active_percent: AtomicI32,
    /// The running fetch's cancel switch; a cancel reaches the worker only while it is inside `fetch::run`.
    fetching: Mutex<Option<Cancel>>,
    /// When the running download started (its temporary cookie copy is newer): Limpiar residuos leaves it.
    fetch_started_at: AtomicI64,
}

impl DownloadQueue {
    pub fn new(state_dir: &Path, prefs: Arc<Prefs>, cookies: Arc<CookieFiles>, ui: Arc<dyn Ui>) -> Arc<DownloadQueue> {
        let q = Arc::new(DownloadQueue {
            jobs_file: state_dir.join("jobs.tsv"),
            history_file: state_dir.join("downloaded.txt"),
            prefs,
            cookies,
            tools: OnceLock::new(),
            tool_paths: OnceLock::new(),
            ui,
            me: OnceLock::new(),
            jobs: Mutex::new(Vec::new()),
            pending: Mutex::new(Pending::default()),
            wakeup: Condvar::new(),
            paused: AtomicBool::new(false),
            tools_busy: AtomicBool::new(false),
            done: Mutex::new(HashSet::new()),
            queued: Mutex::new(HashSet::new()),
            active_site: Mutex::new(None),
            active_percent: AtomicI32::new(-1),
            fetching: Mutex::new(None),
            fetch_started_at: AtomicI64::new(0),
        });
        let _ = q.me.set(Arc::downgrade(&q));
        q
    }

    /// The tools part is made after the queue (it holds the queue as its Gate).
    pub fn set_tools(&self, tools: Arc<ToolSetup>) {
        let _ = self.tools.set(tools);
    }

    /// Runs the downloads with these tools instead of the installed ones (tests).
    pub fn use_tools(&self, paths: toolsetup::Located) {
        let _ = self.tool_paths.set(paths);
    }

    /// Where the tools are now.
    fn locate(&self) -> toolsetup::Located {
        self.tool_paths.get().cloned().unwrap_or_else(toolsetup::locate)
    }

    fn tools(&self) -> &Arc<ToolSetup> {
        self.tools.get().expect("set_tools before start")
    }

    // ---------------------------------------------------------------- start

    /// Reads the history and the saved list. Before `start()`.
    pub fn load(&self) {
        if let Ok(text) = std::fs::read_to_string(&self.history_file) {
            self.done.lock().unwrap().extend(text.lines().map(String::from));
        }
        let Ok(text) = std::fs::read_to_string(&self.jobs_file) else { return };
        let mut jobs = self.jobs.lock().unwrap();
        for line in text.lines() {
            let Some(j) = crate::jobline::from_line(line) else { continue };
            if j.status() == Status::DONE && !j.state().files.is_empty() {
                check_file(&j);
            }
            jobs.push(j);
        }
    }

    /// Starts the worker and puts back in the queue what was unfinished when the app closed.
    pub fn start(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::Builder::new().name("downloader".into()).spawn(move || me.worker_loop()).expect("downloader");
        for j in self.jobs_snapshot() {
            if !j.is_finished() && !self.is_queued(&j.link.key) {
                crate::log::write(format!("Resuming {}", j.link.url));
                self.enqueue(&j);
            }
        }
    }

    /// Finished downloads saved before dates and authors were recorded (or whose site didn't say during the
    /// download): asks the site for both, one video at a time, only while nothing downloads and the tools aren't
    /// being installed, a few seconds apart. What the site answered without is "-" (never asked again), and so is
    /// everything on gallery-dl sites (it can't be asked); no answer is retried at the next start, since it may just
    /// be the network.
    pub fn start_details(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::Builder::new()
            .name("video-details".into())
            .spawn(move || {
                let mut asked = HashSet::new();
                std::thread::sleep(DETAILS_FIRST);
                loop {
                    let Some(next) = me.next_without_details(&asked) else {
                        std::thread::sleep(DETAILS_RECHECK);
                        continue;
                    };
                    asked.insert(next.id);
                    std::thread::sleep(if me.fill_details(&next) { DETAILS_GAP } else { DETAILS_GAP_NO_ANSWER });
                }
            })
            .ok();
    }

    /// While idle (nothing downloading or waiting, no tools being installed): the first finished row without a
    /// date or an author that wasn't asked about yet this session.
    fn next_without_details(&self, asked: &HashSet<u64>) -> Option<JobRef> {
        let idle = !self.downloading() && !self.tools_busy.load(Ordering::Relaxed) && self.queue_snapshot().is_empty();
        if !idle {
            return None;
        }
        self.jobs_snapshot().into_iter().find(|j| {
            let s = j.state();
            s.status == Status::DONE && (s.published.is_empty() || s.author.is_empty()) && !asked.contains(&j.id)
        })
    }

    /// Asks the site for the job's date and author and saves them ("-" for what it answered without). False when
    /// no answer came (left empty: asked again at the next start).
    fn fill_details(&self, job: &JobRef) -> bool {
        let found = if job.link.site.engine() == Engine::GALLERY_DL {
            Some(fetch::Details { published: None, author: None })
        } else {
            let req = self.cookies.probe_request(&job.link, DETAILS_TIMEOUT, Quality::BEST);
            fetch::details(&req, &self.locate(), &Cancel::new()).ok().flatten()
        };
        let Some(found) = found else {
            crate::log::write(format!("Details of {}: no answer", job.link.key));
            return false;
        };
        {
            let mut s = job.state();
            if s.published.is_empty() {
                s.published = found.published.unwrap_or_else(|| "-".into());
            }
            if s.author.is_empty() {
                s.author = found.author.unwrap_or_else(|| "-".into());
            }
            crate::log::write(format!("Details of {}: {} · {}", job.link.key, s.published, s.author));
        }
        self.save();
        true
    }

    fn save(&self) {
        let lines: Vec<String> = {
            let mut jobs = self.jobs.lock().unwrap();
            jobs.truncate(MAX_JOBS);
            jobs.iter().map(|j| crate::jobline::to_line(j)).collect()
        };
        let mut text = lines.join("\n");
        if !text.is_empty() {
            text.push('\n');
        }
        // write then rename: a crash mid-write must not lose the list
        let tmp = self.jobs_file.with_extension("tsv.tmp");
        let r = std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, &self.jobs_file));
        if let Err(e) = r {
            crate::log::write(format!("ERROR saving jobs: {e}"));
        }
    }

    // ---------------------------------------------------------------- what is there

    /// The link was downloaded before (it is in the history).
    pub fn is_done(&self, key: &str) -> bool {
        self.done.lock().unwrap().contains(key)
    }

    /// The link is downloading or waiting.
    pub fn is_queued(&self, key: &str) -> bool {
        self.queued.lock().unwrap().contains(key)
    }

    pub fn jobs_snapshot(&self) -> Vec<JobRef> {
        self.jobs.lock().unwrap().clone()
    }

    pub fn running(&self) -> Running {
        let mut busy = Vec::new();
        for j in self.jobs_snapshot() {
            if j.status() == Status::DOWNLOADING {
                busy.extend(j.destinations.lock().unwrap().iter().cloned());
            }
        }
        let active = self.fetching.lock().unwrap().is_some() || !busy.is_empty();
        Running { active, started_at: self.fetch_started_at.load(Ordering::Relaxed), destinations: busy }
    }

    pub fn downloading(&self) -> bool {
        self.pending.lock().unwrap().current.is_some()
    }

    // ---------------------------------------------------------------- putting in, taking out

    /// A new download of the link; it replaces the link's finished rows. page: the pasted page it came from.
    pub fn add(&self, link: Link, page: Option<String>) {
        let job = Job::new(link, now_ms());
        if let Some(p) = page {
            job.state().page = p;
        }
        {
            let mut jobs = self.jobs.lock().unwrap();
            jobs.retain(|j| !(j.is_finished() && j.link.key == job.link.key));
            jobs.insert(0, job.clone());
        }
        self.enqueue(&job);
    }

    fn enqueue(&self, job: &JobRef) {
        self.queued.lock().unwrap().insert(job.link.key.clone());
        {
            let mut s = job.state();
            s.attempt = 0;
            s.status = Status::QUEUED;
            s.percent = -1;
            s.message = Message::default();
            s.files.clear();
        }
        job.clear_output();
        self.active_site.lock().unwrap().get_or_insert(job.link.site);
        self.ui.refresh();
        self.ui.status("En cola: %s %s", &[names::label(&job.link), links::short_key(&job.link.key)]);
        self.save();
        self.wake(Some(job.clone()));
    }

    /// Puts the job at the end of the queue (None: nothing new) and wakes the worker.
    fn wake(&self, job: Option<JobRef>) {
        let mut p = self.pending.lock().unwrap();
        if let Some(j) = job {
            p.list.push_back(j);
        }
        self.wakeup.notify_all();
    }

    /// No longer downloading nor waiting; with nothing left the tray goes back to idle.
    fn unqueue(&self, job: &JobRef) {
        let mut q = self.queued.lock().unwrap();
        q.remove(&job.link.key);
        if q.is_empty() {
            *self.active_site.lock().unwrap() = None;
        }
    }

    fn mark_cancelled(&self, job: &JobRef) {
        {
            let mut s = job.state();
            s.status = Status::CANCELLED;
            s.percent = -1;
            s.message = Message::new("Cancelado");
            s.not_before = 0;
        }
        self.unqueue(job);
        self.ui.refresh();
        self.save();
        crate::log::write(format!("Cancelled {}", job.link.url));
    }

    // ---------------------------------------------------------------- the worker

    fn worker_loop(&self) {
        loop {
            let next = self.take_next();
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.download(&next)));
            if r.is_err() {
                crate::log::write("ERROR worker: panic");
            }
            self.pending.lock().unwrap().current = None;
            self.ui.refresh(); // tooltip back to "sin descargas" / next in queue
        }
    }

    /// Waits for the first job in the queue whose time has come and makes it the current one. It sleeps until
    /// something changes (enqueue, resume, tools done: they all notify) or the next retry is due; never on a fixed
    /// tick, so an idle queue costs no wakeups.
    fn take_next(&self) -> JobRef {
        let mut p = self.pending.lock().unwrap();
        loop {
            let now = now_ms();
            let mut wait: Option<i64> = None; // None = until notified
            if !self.paused.load(Ordering::Relaxed) && !self.tools_busy.load(Ordering::Relaxed) {
                let mut found = None;
                for (i, j) in p.list.iter().enumerate() {
                    let nb = j.state().not_before;
                    if nb <= now {
                        found = Some(i);
                        break;
                    }
                    let left = (nb - now).max(1);
                    wait = Some(wait.map_or(left, |w| w.min(left)));
                }
                if let Some(i) = found {
                    let j = p.list.remove(i).unwrap();
                    p.current = Some(j.clone());
                    return j;
                }
            }
            p = match wait {
                None => self.wakeup.wait(p).unwrap(),
                Some(ms) => self.wakeup.wait_timeout(p, Duration::from_millis(ms as u64)).unwrap().0,
            };
        }
    }

    fn download(&self, job: &JobRef) {
        let link = &job.link;
        let name = names::job_name(link);
        let gallery = link.site.engine() == Engine::GALLERY_DL;
        job.cancel_requested.store(false, Ordering::Relaxed);
        {
            let mut s = job.state();
            s.title.clear();
            s.speed.clear();
            s.eta.clear();
        }
        let tool = if gallery { "gallery-dl" } else { "yt-dlp" };
        let found = |at: &toolsetup::Located| if gallery { at.gallery_dl.is_some() } else { at.yt_dlp.is_some() };
        if !found(&self.locate()) && (!self.tools().ensure_tools() || !found(&self.locate())) {
            let msg = Message::new("Falta %s y no se pudo instalar (mira el registro)").arg(tool);
            self.fail(job, &name, &msg, true, false);
        } else {
            let out_dir = self.prefs.out_dir(link.site);
            let paths = self.locate();
            let result = self.fetch(job, &name, &out_dir, &paths);
            match result.outcome {
                Outcome::CANCELLED => {
                    crate::log::write(format!(
                        "Cleaned partials of {} in {}",
                        links::short_key(&link.key),
                        out_dir.display()
                    ));
                    job.destinations.lock().unwrap().clear();
                    self.mark_cancelled(job);
                    self.ui.status("Cancelado: %s", std::slice::from_ref(&name));
                }
                Outcome::DONE => {
                    if let Err(e) = self.finish(job, &name, &out_dir, &result.files, paths.ffmpeg.as_deref()) {
                        let line = format!("ERROR {}", e.text());
                        crate::log::write(&line);
                        job.add_output(&line);
                        self.fail(job, &name, &e, false, false);
                    }
                }
                _ => {
                    let permanent = result.outcome == Outcome::FAILED_PERMANENT;
                    let reason = result.reason.as_str();
                    if permanent && reason == fetch::PIXIV_LOGIN {
                        self.tools().connect_pixiv();
                    }
                    // a page without video was most likely copied for its text: never notify
                    let msg = if permanent { reason_text(reason, link) } else { Message::new(reason) };
                    self.fail(job, &name, &msg, permanent, reason == fetch::NO_VIDEO_ON_PAGE);
                }
            }
        }
        if job.status() != Status::QUEUED {
            self.unqueue(job); // a retry keeps its place
        }
        self.active_percent.store(-1, Ordering::Relaxed);
        self.ui.refresh();
        self.save();
    }

    /// Runs the tool for the job. A cancel asked before it starts (e.g. while tools were installed) counts too.
    fn fetch(&self, job: &JobRef, name: &str, out_dir: &Path, paths: &toolsetup::Located) -> FetchResult {
        let link = &job.link;
        let gallery = link.site.engine() == Engine::GALLERY_DL;
        let cookie_file = self.cookies.of_link(link);
        *self.active_site.lock().unwrap() = Some(link.site);
        // gallery-dl prints no percentage while it reads the post: until then the site-colored tile shows the arrow
        let percent = if gallery { -1 } else { 0 };
        self.active_percent.store(percent, Ordering::Relaxed);
        {
            let mut s = job.state();
            s.status = Status::DOWNLOADING;
            s.percent = percent;
        }
        self.ui.refresh();
        self.ui.status("Descargando %s…", &[name.to_string()]);
        let cap = if gallery { Quality::BEST } else { self.prefs.quality_for(link.site) };
        crate::log::write(format!(
            "Downloading {}{}{}",
            link.url,
            match &cookie_file {
                Some(c) => format!(" with cookies {}", c.display()),
                None => " without cookies".into(),
            },
            if cap == Quality::BEST { String::new() } else { format!(", up to {}", cap.label()) }
        ));
        let cancel = Cancel::new();
        {
            let mut f = self.fetching.lock().unwrap();
            if job.cancel_requested.load(Ordering::Relaxed) {
                return FetchResult::new(Outcome::CANCELLED, fetch::CANCELLED.into(), Vec::new(), String::new());
            }
            *f = Some(cancel.clone());
            self.fetch_started_at.store(now_ms() - 1000, Ordering::Relaxed);
        }
        let req = Request::new(
            link.clone(),
            out_dir.to_path_buf(),
            None,
            cookie_file,
            None,
            cap,
            if self.prefs.fast() { fetch::FAST_FRAGMENTS } else { 1 },
        );
        let mut listener = JobListener { queue: self, job: job.clone(), name: name.to_string() };
        let result = fetch::run(&req, paths, &mut listener, &cancel);
        *self.fetching.lock().unwrap() = None;
        result
    }

    /// The download ended well. gallery-dl keeps the site's own format (webm, gif…): those become mp4 with ffmpeg.
    fn finish(
        &self,
        job: &JobRef,
        name: &str,
        out_dir: &Path,
        saved: &[String],
        ffmpeg: Option<&str>,
    ) -> Result<(), Message> {
        if saved.is_empty() {
            return Err(Message::new("No se guardó ningún archivo"));
        }
        let convert = job.link.site.engine() == Engine::GALLERY_DL;
        let files: Vec<String> =
            saved.iter().map(|f| if convert { to_playable_mp4(f, ffmpeg, job) } else { f.clone() }).collect(); // QuickTime-friendly
        self.done.lock().unwrap().insert(job.link.key.clone());
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.history_file)
            .and_then(|mut h| h.write_all(format!("{}\n", job.link.key).as_bytes()))
            .map_err(|e| Message::new(e.to_string()))?;
        let wrote_nothing = job.destinations.lock().unwrap().is_empty();
        let mut s = job.state();
        s.bytes = file_size(Path::new(&files[0]));
        s.percent = 100;
        s.message = if wrote_nothing {
            Message::new(job::ALREADY_THERE) // nothing was written: they were there
        } else if files.len() > 1 {
            Message::new("%d videos en %s").arg(files.len()).path(out_dir)
        } else {
            Message::new("Guardado en %s").path(&out_dir.join(names::file_name(Path::new(&files[0]))))
        };
        s.files = files;
        s.status = Status::DONE;
        drop(s);
        self.ui.status("Listo: %s", &[name.to_string()]); // success is silent: only failures notify
        Ok(())
    }

    /// Transient failures are retried silently (configurable count, growing delay); only the final failure
    /// notifies, unless silent. Permanent ones (live stream, no video, login needed, yt-dlp missing) fail at once.
    fn fail(&self, job: &JobRef, name: &str, msg: &Message, permanent: bool, silent: bool) {
        let max = self.prefs.max_retries();
        let attempt = job.state().attempt;
        if !permanent && attempt < max {
            let attempt = attempt + 1;
            let wait = i64::from(self.prefs.retry_delay_sec()) * i64::from(attempt);
            let when = if wait < 60 { format!("{wait} s") } else { format!("{} min", wait / 60) };
            {
                let mut s = job.state();
                s.attempt = attempt;
                s.status = Status::QUEUED; // keeps its slot in the queue (and in the tray count) while waiting
                s.percent = -1;
                s.message = Message::new("Falló (%s). Reintento %d/%d en %s")
                    .nested(msg.clone())
                    .arg(attempt)
                    .arg(max)
                    .arg(when);
                s.not_before = now_ms() + wait * 1000;
            }
            job.add_output(&format!(
                "--- {} ---",
                lang::f("reintento automático %d/%d en %d s", &[&attempt, &max, &wait])
            ));
            crate::log::write(format!("Auto-retry {attempt}/{max} in {wait}s: {}", job.link.url));
            self.ui.status("Reintentará %s en %d s", &[name.to_string(), wait.to_string()]);
            self.wake(Some(job.clone()));
            return;
        }
        let message = match attempt {
            0 => msg.clone(),
            1 => Message::new("%s (tras 1 reintento)").nested(msg.clone()),
            n => Message::new("%s (tras %d reintentos)").nested(msg.clone()).arg(n),
        };
        {
            let mut s = job.state();
            s.status = Status::FAILED;
            s.message.clone_from(&message);
        }
        self.ui.status("Falló %s — mira Fallidas en la ventana", &[name.to_string()]);
        if silent {
            return;
        }
        self.ui.notify(
            &lang::f("No se pudo descargar %s", &[&name]),
            &lang::f("%s — abre la ventana (Fallidas) para ver qué pasó o reintentar", &[&message.text()]),
        );
    }
}

/// fetch's reports → the job, the tray icon, the tooltip, the status line and the log.
struct JobListener<'a> {
    queue: &'a DownloadQueue,
    job: JobRef,
    name: String,
}

impl Listener for JobListener<'_> {
    fn progress(&mut self, fraction: f64, speed: &str, eta: &str) {
        let pct = progress::percent(fraction);
        let changed = {
            let mut s = self.job.state();
            s.speed = speed.to_string();
            s.eta = eta.to_string();
            let changed = pct >= 0 && pct != s.percent;
            if changed {
                s.percent = pct;
            }
            changed
        };
        self.queue.ui.refresh_tooltip();
        if changed {
            self.queue.active_percent.store(pct, Ordering::Relaxed);
            self.queue.ui.refresh();
            if pct % 10 == 0 {
                self.queue.ui.status("Descargando %s… %d%%", &[self.name.clone(), pct.to_string()]);
            }
        }
    }

    fn title(&mut self, title: &str) {
        self.job.state().title = title.to_string();
        self.queue.ui.refresh_tooltip();
    }

    fn published(&mut self, yyyymmdd: &str) {
        self.job.state().published = yyyymmdd.to_string();
    }

    fn author(&mut self, name: &str) {
        self.job.state().author = name.to_string();
    }

    fn line(&mut self, line: &str) {
        crate::log::write(format!("  {line}"));
        if let Some(found) = line.strip_prefix(fetch::FOUND_PREFIX) {
            for l in names::found(found).split('\n') {
                self.job.add_output(l);
            }
        } else {
            self.job.add_output(line);
        }
    }

    fn destination(&mut self, path: &str) {
        self.job.destinations.lock().unwrap().push(path.to_string());
    }

    fn log(&mut self, message: &str) {
        crate::log::write(message);
    }
}

/// `fetch::to_playable_mp4` with what it did in the job's output. Returns the final path.
fn to_playable_mp4(file: &str, ffmpeg: Option<&str>, job: &JobRef) -> String {
    match fetch::to_playable_mp4(Path::new(file), ffmpeg, &Cancel::new()) {
        Ok(out) => {
            let out = out.to_string_lossy().into_owned();
            if out != file {
                job.add_output(&format!("[InstaTray] {}", lang::f("convertido a mp4: %s", &[&out])));
            }
            out
        }
        Err(e) => {
            job.add_output(&format!("[InstaTray] {}", lang::f("no se pudo convertir %s: %s", &[&file, &e])));
            file.to_string()
        }
    }
}

/// The library's reason for a permanent failure, in the user's words.
pub fn reason_text(reason: &str, link: &Link) -> Message {
    match reason {
        fetch::NO_VIDEO_IN_POST => Message::new("Ese post no tiene video ni animación (solo imágenes)"),
        fetch::PIXIV_LOGIN => {
            Message::new("Pixiv pide conectar tu cuenta (solo una vez): sigue los pasos en la Terminal y reintenta")
        }
        fetch::LOGIN_NEEDED => {
            let m = Message::new("%s pide sesión: exporta cookies nuevas de %s a Descargas");
            let m = match link.library_name() {
                Some(extractor) => m.arg(extractor),
                None => m.nested(Message::new(names::folder_name(link.site))),
            };
            if link.site.is_catch_all() {
                m.arg(names::cookie_source(link))
            } else {
                m.nested(Message::new(names::folder_name(link.site)))
            }
        }
        fetch::ANTI_BOT => Message::new("El sitio bloquea las descargas automáticas (Cloudflare)"),
        fetch::JS_SOLVER => Message::new(
            "A yt-dlp le falta su componente para YouTube: pulsa «Instalar o actualizar» en Ajustes y reintenta",
        ),
        // the server refuses anything but its own player: no workaround, the user can still open the page
        fetch::PAGE_ONLY => {
            Message::new("El sitio no deja bajar este video fuera de su página (403): usa «Abrir página»")
        }
        fetch::NO_VIDEO_ON_PAGE => Message::new("No se encontró ningún video en la página"),
        fetch::NOT_FOUND => Message::new("No existe, se borró o es privado"),
        fetch::LIVE => Message::new("Es una transmisión en vivo: no se graba"),
        fetch::NO_VIDEO => Message::new("Ese post no tiene video"),
        fetch::DISK_FULL => Message::new("El disco está lleno: libera espacio y reintenta"),
        other => Message::new(other),
    }
}

/// Whether the job's first file is still there, and its size (-1 when gone).
fn check_file(j: &JobRef) {
    let Some(file) = j.first_file() else { return };
    let mut s = j.state();
    s.missing = !file.is_file();
    s.bytes = if s.missing { -1 } else { file_size(&file) };
}

/// -1 when the file is gone (moved or deleted by the user).
fn file_size(file: &Path) -> i64 {
    std::fs::metadata(file).map_or(-1, |m| m.len() as i64)
}

/// The job's files, permanently, and their "Ver" hard links (a link alone keeps the data on disk).
fn delete_download_files(job: &JobRef, log_prefix: &str) {
    let files = job.state().files.clone();
    for f in files {
        let file = PathBuf::from(&f);
        match std::fs::remove_file(&file) {
            Ok(()) => crate::log::write(format!("{log_prefix}{f}")),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => crate::log::write(format!("ERROR deleting {f}: {e}")),
            Err(_) => {}
        }
        if let Some(name) = file.file_name() {
            let _ = std::fs::remove_file(opener::play_dir().join(name));
        }
    }
}

impl QueueHost for DownloadQueue {
    fn queue_snapshot(&self) -> Vec<JobRef> {
        let p = self.pending.lock().unwrap();
        p.current.iter().cloned().chain(p.list.iter().cloned()).collect()
    }

    fn finished_snapshot(&self) -> Vec<JobRef> {
        self.jobs_snapshot().into_iter().filter(|j| j.is_finished()).collect()
    }

    fn tools_busy(&self) -> bool {
        self.tools_busy.load(Ordering::Relaxed)
    }

    fn move_job(&self, job: &JobRef, delta: i32) {
        {
            let mut p = self.pending.lock().unwrap();
            let Some(i) = p.list.iter().position(|j| Arc::ptr_eq(j, job)) else { return };
            let last = p.list.len() as i64 - 1;
            let to = if delta == i32::MIN { 0 } else { (i as i64 + i64::from(delta)).clamp(0, last) as usize };
            let j = p.list.remove(i).unwrap();
            p.list.insert(to, j);
            self.wakeup.notify_all();
        }
        let how = if delta == i32::MIN { "top".to_string() } else { delta.to_string() };
        crate::log::write(format!("Queue move {} -> {how}", job.link.url));
    }

    fn cancel(&self, job: &JobRef) {
        let (was_pending, is_current) = {
            let mut p = self.pending.lock().unwrap();
            let before = p.list.len();
            p.list.retain(|j| !Arc::ptr_eq(j, job));
            (p.list.len() != before, p.current.as_ref().is_some_and(|c| Arc::ptr_eq(c, job)))
        };
        if was_pending {
            self.mark_cancelled(job);
            return;
        }
        if is_current {
            // seen by fetch() before fetch::run starts
            job.cancel_requested.store(true, Ordering::Relaxed);
            // fetch::run kills the tool (ffmpeg children too), deletes partial files and returns CANCELLED
            if let Some(c) = self.fetching.lock().unwrap().as_ref() {
                c.cancel();
            }
            crate::log::write(format!("Cancel requested {}", job.link.url));
        }
    }

    fn cancel_all(&self) {
        let (waiting, current) = {
            let p = self.pending.lock().unwrap();
            (p.list.iter().cloned().collect::<Vec<_>>(), p.current.clone())
        };
        for j in &waiting {
            self.remove(j);
        }
        if let Some(c) = current {
            self.cancel(&c);
        }
    }

    fn retry(&self, job: &JobRef) {
        if !job.is_finished() || self.is_queued(&job.link.key) {
            return;
        }
        crate::log::write(format!("Retry {}", job.link.url));
        self.enqueue(job);
    }

    fn remove(&self, job: &JobRef) {
        let was_pending = {
            let mut p = self.pending.lock().unwrap();
            if p.current.as_ref().is_some_and(|c| Arc::ptr_eq(c, job)) {
                return; // only cancelled, never removed while downloading
            }
            let before = p.list.len();
            p.list.retain(|j| !Arc::ptr_eq(j, job));
            p.list.len() != before
        };
        if was_pending {
            self.unqueue(job);
        }
        self.jobs.lock().unwrap().retain(|j| !Arc::ptr_eq(j, job));
        self.save();
        self.ui.refresh();
        crate::log::write(format!("Removed {}", job.link.url));
    }

    fn remove_finished(&self, which: &dyn Fn(&JobRef) -> bool) {
        self.jobs.lock().unwrap().retain(|j| !(j.is_finished() && which(j)));
        self.save();
    }

    fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    fn set_paused(&self, on: bool) {
        self.paused.store(on, Ordering::Relaxed);
        self.wake(None);
        crate::log::write(format!("Queue {}", if on { "paused" } else { "resumed" }));
        if on {
            self.ui.status("Cola en pausa (lo que se está bajando termina)", &[]);
        } else {
            self.ui.status_idle();
        }
        self.ui.refresh();
    }

    fn check_files(&self) {
        let jobs = self.jobs_snapshot();
        std::thread::spawn(move || {
            for j in jobs {
                let has_files = j.status() == Status::DONE && !j.state().files.is_empty();
                if has_files {
                    check_file(&j);
                } else {
                    j.state().missing = false;
                }
            }
        });
    }

    fn delete_files(&self, job: &JobRef) {
        if !job.is_finished() {
            return;
        }
        delete_download_files(job, "Deleted at the user's request ");
        let mut s = job.state();
        s.missing = !s.files.is_empty();
        s.bytes = -1;
    }

    fn redownload(&self, job: &JobRef) {
        if !job.is_finished() || self.is_queued(&job.link.key) {
            return;
        }
        delete_download_files(job, "Deleted for a new download ");
        job.state().files.clear();
        crate::log::write(format!(
            "Download again {} (quality {})",
            job.link.url,
            self.prefs.quality_for(job.link.site).label()
        ));
        self.enqueue(job);
    }
}

impl Source for DownloadQueue {
    fn pending_count(&self) -> usize {
        self.queued.lock().unwrap().len()
    }

    fn active_site(&self) -> Option<Site> {
        *self.active_site.lock().unwrap()
    }

    fn active_percent(&self) -> i32 {
        self.active_percent.load(Ordering::Relaxed)
    }

    fn current(&self) -> Option<JobRef> {
        self.pending.lock().unwrap().current.clone()
    }
}

impl Gate for DownloadQueue {
    fn hold(&self, hold: bool) {
        self.tools_busy.store(hold, Ordering::Relaxed);
        self.ui.refresh();
        if !hold {
            self.wake(None);
        }
    }

    fn downloading(&self) -> bool {
        DownloadQueue::downloading(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::Prefs;

    struct Quiet;
    impl Ui for Quiet {
        fn status(&self, _: &str, _: &[String]) {}
        fn status_idle(&self) {}
        fn notify(&self, _: &str, _: &str) {}
        fn refresh(&self) {}
        fn refresh_tooltip(&self) {}
    }

    fn queue(dir: &Path) -> Arc<DownloadQueue> {
        let prefs = Arc::new(Prefs::memory(crate::settings::Props::new()));
        let cookies = Arc::new(CookieFiles::new(prefs.clone(), dir.join("Downloads")));
        DownloadQueue::new(dir, prefs, cookies, Arc::new(Quiet))
    }

    fn link(id: &str) -> Link {
        Link::new(Site::YOUTUBE, format!("yt:{id}"), format!("https://www.youtube.com/watch?v={id}"))
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("instatray-queue-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn add_move_cancel_remove() {
        let dir = temp("ops");
        let q = queue(&dir);
        q.add(link("a"), None);
        q.add(link("b"), None);
        q.add(link("c"), None);
        let order = |q: &DownloadQueue| q.queue_snapshot().iter().map(|j| j.link.key.clone()).collect::<Vec<_>>();
        assert_eq!(order(&q), ["yt:a", "yt:b", "yt:c"]);
        assert!(q.is_queued("yt:b"));
        let c = q.queue_snapshot()[2].clone();
        q.move_job(&c, i32::MIN);
        assert_eq!(order(&q), ["yt:c", "yt:a", "yt:b"]);
        let a = q.queue_snapshot()[1].clone();
        q.cancel(&a);
        assert_eq!(a.status(), Status::CANCELLED);
        assert!(!q.is_queued("yt:a"));
        assert_eq!(q.finished_snapshot().len(), 1);
        q.remove(&a);
        assert!(q.finished_snapshot().is_empty());
        // the saved list loads back
        let again = queue(&dir);
        again.load();
        assert_eq!(again.jobs_snapshot().len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Downloading a link again replaces its finished rows instead of piling up copies (`JobViewTest`).
    #[test]
    fn a_new_download_replaces_finished_rows() {
        let dir = temp("replace");
        let q = queue(&dir);
        q.add(link("a"), None);
        q.add(link("b"), None);
        let a = q.queue_snapshot()[0].clone();
        q.cancel(&a);
        assert_eq!(q.jobs_snapshot().len(), 2);
        q.add(link("a"), None);
        let keys: Vec<String> = q.jobs_snapshot().iter().map(|j| j.link.key.clone()).collect();
        assert_eq!(keys, ["yt:a", "yt:b"]);
        assert!(q.jobs_snapshot().iter().all(|j| !j.is_finished()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn retry_waits_then_fails() {
        let dir = temp("fail");
        let q = queue(&dir);
        q.prefs.set_max_retries(1);
        q.add(link("x"), None);
        let j = q.queue_snapshot()[0].clone();
        q.fail(&j, "YouTube x", &Message::new("boom"), false, false);
        assert_eq!(j.status(), Status::QUEUED);
        assert_eq!(j.state().attempt, 1);
        assert!(j.state().not_before > now_ms());
        q.fail(&j, "YouTube x", &Message::new("boom"), false, false);
        assert_eq!(j.status(), Status::FAILED);
        let m = j.state().message.text_in(false);
        assert!(m.contains("tras 1 reintento") && m.starts_with("boom"), "{m}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Notifications and status lines, kept.
    #[cfg(unix)]
    #[derive(Default)]
    struct Said(Mutex<Vec<String>>);

    #[cfg(unix)]
    impl Ui for Said {
        fn status(&self, es: &str, args: &[String]) {
            self.0.lock().unwrap().push(format!("status {es} {}", args.join(" ")));
        }
        fn status_idle(&self) {}
        fn notify(&self, title: &str, text: &str) {
            self.0.lock().unwrap().push(format!("notify {title}: {text}"));
        }
        fn refresh(&self) {}
        fn refresh_tooltip(&self) {}
    }

    /// A queue whose worker runs `script` (a shell script) as yt-dlp, saving into `dir`/Videos.
    #[cfg(unix)]
    fn working_queue(dir: &Path, script: &str) -> (Arc<DownloadQueue>, Arc<Said>) {
        use std::os::unix::fs::PermissionsExt;
        let videos = dir.join("Videos");
        std::fs::create_dir_all(&videos).unwrap();
        let tool = dir.join("yt-dlp");
        std::fs::write(&tool, format!("#!/bin/sh\nOUT='{}'\n{script}", videos.display())).unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut start = crate::settings::Props::new();
        start.insert("videosDir".into(), videos.to_string_lossy().into_owned());
        start.insert("retryDelaySec".into(), "10".into());
        let prefs = Arc::new(Prefs::memory(start));
        let cookies = Arc::new(CookieFiles::new(prefs.clone(), dir.join("Downloads")));
        let said = Arc::new(Said::default());
        let q = DownloadQueue::new(dir, prefs, cookies, said.clone());
        q.set_tools(ToolSetup::new(said.clone(), q.clone()));
        q.use_tools(toolsetup::Located { yt_dlp: Some(tool.to_string_lossy().into_owned()), ..Default::default() });
        q.start();
        (q, said)
    }

    #[cfg(unix)]
    fn wait_for(j: &JobRef, status: Status) {
        for _ in 0..500 {
            if j.status() == status {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("{} never became {status:?}: {:?} {}", j.link.key, j.status(), j.output_text());
    }

    #[cfg(unix)]
    #[test]
    fn the_worker_downloads() {
        let dir = temp("worker");
        let (q, said) = working_queue(
            &dir,
            r#"f="$OUT/clip.mp4"
echo "TITLE Fake clip"
echo "PUBLISHED 20261220"
echo "AUTHOR horse dentist"
echo "[download] Destination: $f"
echo "PROG 512 1024 2048 3"
printf video > "$f"
echo "$f"
"#,
        );
        q.add(link("ok"), None);
        let j = q.queue_snapshot()[0].clone();
        wait_for(&j, Status::DONE);
        let s = j.snapshot();
        assert_eq!(
            (s.title.as_str(), s.published.as_str(), s.author.as_str()),
            ("Fake clip", "20261220", "horse dentist")
        );
        assert_eq!(s.files, [dir.join("Videos").join("clip.mp4").to_string_lossy()]);
        assert_eq!(s.bytes, 5);
        assert!(q.is_done("yt:ok") && !q.is_queued("yt:ok"));
        assert!(std::fs::read_to_string(dir.join("downloaded.txt")).unwrap().contains("yt:ok"));
        assert!(!said.0.lock().unwrap().iter().any(|l| l.starts_with("notify")), "success never notifies");
        assert_eq!(q.pending_count(), 0);

        // Borrar archivo: the file goes, the row stays as gone; then the check sees it gone
        q.delete_files(&j);
        assert!(!dir.join("Videos").join("clip.mp4").exists());
        q.check_files();
        assert!(j.state().missing);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn the_worker_fails_for_good() {
        let dir = temp("worker-fail");
        let (q, said) = working_queue(&dir, "echo 'ERROR: [youtube] x: HTTP Error 404: Not Found' >&2\nexit 1\n");
        q.add(link("gone"), None);
        let j = q.queue_snapshot()[0].clone();
        wait_for(&j, Status::FAILED);
        assert!(j.state().message.is("No existe, se borró o es privado"));
        assert!(said.0.lock().unwrap().iter().any(|l| l.starts_with("notify")), "a final failure notifies");
        // Reintentar: back in the queue (and failing again)
        q.retry(&j);
        wait_for(&j, Status::FAILED);
        q.remove_finished(&|j: &JobRef| j.status() == Status::FAILED);
        assert!(q.finished_snapshot().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn pause_and_cancel_all() {
        let dir = temp("worker-pause");
        let (q, _) = working_queue(&dir, "sleep 5\n");
        q.set_paused(true);
        q.add(link("a"), None);
        q.add(link("b"), None);
        std::thread::sleep(Duration::from_millis(100));
        assert!(q.queue_snapshot().iter().all(|j| j.status() == Status::QUEUED), "paused: nothing starts");
        assert!(QueueHost::is_paused(&*q) && !q.downloading());
        q.cancel_all();
        assert!(q.queue_snapshot().is_empty());
        assert!(q.finished_snapshot().iter().all(|j| j.status() == Status::CANCELLED));
        q.set_paused(false);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reasons_in_the_users_words() {
        let l = link("x");
        let said = |r: &str, l: &Link| reason_text(r, l).text_in(false);
        assert_eq!(said(fetch::NOT_FOUND, &l), "No existe, se borró o es privado");
        assert_eq!(said(fetch::LIVE, &l), "Es una transmisión en vivo: no se graba");
        assert_eq!(said(fetch::LOGIN_NEEDED, &l), "YouTube pide sesión: exporta cookies nuevas de YouTube a Descargas");
        assert_eq!(said("something else", &l), "something else");
        let vimeo = Link::new(Site::OTHER, "ytdl:Vimeo:1".into(), "https://vimeo.com/1".into());
        assert_eq!(
            said(fetch::LOGIN_NEEDED, &vimeo),
            "Vimeo pide sesión: exporta cookies nuevas de vimeo.com a Descargas"
        );
        for r in [
            fetch::NO_VIDEO_IN_POST,
            fetch::PIXIV_LOGIN,
            fetch::ANTI_BOT,
            fetch::JS_SOLVER,
            fetch::PAGE_ONLY,
            fetch::NO_VIDEO_ON_PAGE,
            fetch::NO_VIDEO,
            fetch::DISK_FULL,
        ] {
            assert_ne!(reason_text(r, &l).text_in(false), r, "{r} has words of its own");
        }
    }
}
