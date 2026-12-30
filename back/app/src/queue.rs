//! The downloads: the list the window shows (saved in jobs.tsv), the ordered queue of the ones that wait, and the
//! one worker thread that runs them through fetch, retries the ones that fail for a passing reason and records the
//! finished ones in the history (downloaded.txt). Its parts: `history` (the downloaded.txt keys), `details` (dates
//! and authors looked up later), `reasons` (failures in the user's words).

mod details;
mod history;
mod reasons;

use crate::cookiefiles::CookieFiles;
use crate::hosts::{QueueHost, QueueStatus};
use crate::job::{self, Job, JobRef, Status};
use crate::lang;
use crate::message::Message;
use crate::names;
use crate::opener;
use crate::prefs::{BackPrefs, Prefs};
use crate::residues::{Running, RunningDownload};
use crate::time::now_ms;
use crate::toolsetup::{self, Gate, ToolSetup};
use crate::tray::{Source, Ui};
use crate::wire;
use history::History;
use instatray_engine::fetch::{self, FetchResult, Listener, Outcome, Request};
use instatray_engine::Cancel;
use instatray_engine::{links, progress, Link, Quality, Site};
pub use reasons::reason_message;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::time::Duration;

const MAX_JOBS: usize = 200;
/// A finished download's notification shortens its title to this many characters.
const TITLE_CHARS: usize = 80;
/// The running download's start, set this much early: the cookie copy it makes may carry a stamp just before.
const FETCH_START_MARGIN_MS: i64 = 1000;
/// The waiting jobs in download order (includes automatic retries waiting for their delay) and the one running:
/// one lock, so a job is never both or neither.
#[derive(Default)]
struct Pending {
    list: VecDeque<JobRef>,
    current: Option<JobRef>,
    /// The current job's cancel switch, new with each job: a cancel at any moment of its run (while tools are
    /// installed, before or during the tool) reaches `fetch::run`, which then stops or doesn't start.
    cancel: Cancel,
}

impl Pending {
    /// Takes the job out of the waiting list: whether it was waiting there, and whether it is the running one.
    fn take(&mut self, job: &JobRef) -> (bool, bool) {
        let before = self.list.len();
        self.list.retain(|j| !Arc::ptr_eq(j, job));
        (self.list.len() != before, self.current.as_ref().is_some_and(|c| Arc::ptr_eq(c, job)))
    }
}

/// How a failed download goes on: retried later (while retries are left), or failed at once, with or without a
/// notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    /// A passing reason (network, rate limit…): retried silently while retries are left.
    Retry,
    /// Retrying can't help (live stream, no video, login needed, tool missing): fails now and notifies.
    Permanent,
    /// Permanent, without a notification (a page with no video was most likely copied for its text).
    PermanentSilent,
}

pub struct DownloadQueue {
    jobs_file: PathBuf,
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
    /// Keys of everything downloaded so far (downloaded.txt).
    history: History,
    /// Keys of what is downloading or waiting.
    queued: Mutex<HashSet<String>>,
    active_site: Mutex<Option<Site>>,
    active_percent: AtomicI32,
    /// True while the download tool runs (`fetch::run`): what an install waits for. Set and cleared under its lock
    /// after a look at `tools_busy`, so a tool never starts while another is being replaced.
    fetching: Mutex<bool>,
    /// When the running download started (its temporary cookie copy is newer): Limpiar residuos leaves it.
    fetch_started_at: AtomicI64,
    /// The date/author lookups (details.rs): whether their thread runs, and the rows asked about this session.
    details_running: AtomicBool,
    details_asked: Mutex<HashSet<u64>>,
}

impl DownloadQueue {
    pub fn new(state_dir: &Path, prefs: Arc<Prefs>, cookies: Arc<CookieFiles>, ui: Arc<dyn Ui>) -> Arc<DownloadQueue> {
        let q = Arc::new(DownloadQueue {
            jobs_file: state_dir.join("jobs.tsv"),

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
            history: History::new(state_dir.join("downloaded.txt")),
            queued: Mutex::new(HashSet::new()),
            active_site: Mutex::new(None),
            active_percent: AtomicI32::new(-1),
            fetching: Mutex::new(false),
            fetch_started_at: AtomicI64::new(0),
            details_running: AtomicBool::new(false),
            details_asked: Mutex::new(HashSet::new()),
        });
        let _ = q.me.set(Arc::downgrade(&q));
        q
    }

    /// The tools part is made after the queue (it holds the queue as its Gate).
    pub fn set_tools(&self, tools: Arc<ToolSetup>) {
        let _ = self.tools.set(tools);
    }

    /// Runs the downloads with these tools instead of the installed ones (the tests' fake tools: shell scripts).
    #[cfg(all(test, unix))]
    fn use_tools(&self, paths: toolsetup::Located) {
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

    /// Makes sure the videos folder exists, reads the history and the saved list. Before `start()`.
    pub fn load(&self) {
        let _ = std::fs::create_dir_all(self.prefs.videos_dir());
        self.history.load();
        let Ok(text) = std::fs::read_to_string(&self.jobs_file) else { return };
        let mut jobs = self.jobs.lock().unwrap();
        for line in text.lines() {
            let Some(j) = crate::jobline::from_line(line) else { continue };
            check_file(&j);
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
        if let Err(e) = crate::files::write_atomically(&self.jobs_file, &text) {
            crate::log::write(format!("ERROR saving jobs: {e}"));
        }
    }

    // ---------------------------------------------------------------- what is there

    /// The link was downloaded before (it is in the history).
    pub fn was_downloaded(&self, key: &str) -> bool {
        self.history.contains(key)
    }

    /// The link is downloading or waiting.
    pub fn is_queued(&self, key: &str) -> bool {
        self.queued.lock().unwrap().contains(key)
    }

    fn jobs_snapshot(&self) -> Vec<JobRef> {
        self.jobs.lock().unwrap().clone()
    }

    /// A job is being worked on (its tool running, or about to).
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
            s.downloaded = 0;
        }
        job.clear_output();
        self.active_site.lock().unwrap().get_or_insert(job.link.site);
        self.ui.refresh();
        self.ui.status(&Message::new("En cola: %s").arg(names::job_name(&job.link)));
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

    /// A finished row whose link isn't downloading or waiting in another row: Reintentar / Borrar y volver a bajar.
    fn can_start_again(&self, job: &JobRef) -> bool {
        job.is_finished() && !self.is_queued(&job.link.key)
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
            if let Err(panic) = r {
                self.after_panic(&next, panic.as_ref());
            }
            self.pending.lock().unwrap().current = None;
            self.ui.refresh(); // tooltip back to "sin descargas" / next in queue
            self.details_when_idle();
        }
    }

    /// A bug stopped the download half-way: logged with its words, and the row fails instead of staying
    /// "downloading" for good.
    fn after_panic(&self, job: &JobRef, panic: &(dyn std::any::Any + Send)) {
        let what = panic
            .downcast_ref::<&str>()
            .map(ToString::to_string)
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        crate::log::write(format!("ERROR worker: panic on {}: {what}", job.link.url));
        *self.fetching.lock().unwrap() = false;
        let name = names::job_name(&job.link);
        self.fail(job, &name, &Message::new("Error interno (mira el registro)"), Failure::Permanent);
        self.end_job(job);
    }

    /// Waits for the first job in the queue whose time has come and makes it the current one. It sleeps until
    /// something changes (enqueue, resume, tools done: they all notify) or the next retry is due; never on a fixed
    /// tick, so an idle queue costs no wakeups.
    fn take_next(&self) -> JobRef {
        let mut p = self.pending.lock().unwrap();
        loop {
            let now = now_ms();
            let mut wait: Option<i64> = None; // None = until notified
            if !self.paused.load(Ordering::Relaxed) && !self.tools_busy.load(Ordering::SeqCst) {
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
                    p.cancel = Cancel::new();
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
        let name = names::job_name(&job.link);
        let engine = job.link.site.engine();
        {
            let mut s = job.state();
            s.title.clear();
            s.speed.clear();
            s.eta.clear();
        }
        let mut paths = self.locate();
        if paths.for_engine(engine).is_none() {
            self.tools().ensure_tools();
            paths = self.locate(); // installed, or still missing
        }
        if paths.for_engine(engine).is_some() {
            let out_dir = self.prefs.out_dir(job.link.site);
            let result = self.fetch(job, &name, &out_dir, &paths);
            self.after_fetch(job, &name, &out_dir, &paths, &result);
        } else {
            let msg =
                Message::new("Falta %s y no se pudo instalar (mira el registro)").arg(toolsetup::tool_name(engine));
            self.fail(job, &name, &msg, Failure::Permanent);
        }
        self.end_job(job);
    }

    /// The run is over (a retry waits in the queue): the tray, the list and jobs.tsv follow.
    fn end_job(&self, job: &JobRef) {
        if job.status() != Status::QUEUED {
            self.unqueue(job); // a retry keeps its place
        }
        self.active_percent.store(-1, Ordering::Relaxed);
        self.ui.refresh();
        self.save();
    }

    /// What the tool's run comes to: cancelled, saved, or failed (for now or for good).
    fn after_fetch(&self, job: &JobRef, name: &str, out_dir: &Path, paths: &toolsetup::Located, r: &FetchResult) {
        match r.outcome {
            Outcome::CANCELLED => {
                crate::log::write(format!(
                    "Cleaned partials of {} in {}",
                    links::short_key(&job.link.key),
                    out_dir.display()
                ));
                job.destinations.lock().unwrap().clear();
                self.mark_cancelled(job);
                self.ui.status(&Message::new("Cancelado: %s").arg(name));
            }
            Outcome::DONE => {
                let convert = job::keeps_originals(job.link.site);
                if let Err(e) = self.finish(job, name, out_dir, &r.files, convert, paths.ffmpeg.as_deref()) {
                    let line = format!("ERROR {}", e.text());
                    crate::log::write(&line);
                    job.add_output(&line);
                    self.fail(job, name, &e, Failure::Retry);
                }
            }
            _ => self.fetch_failed(job, name, r),
        }
    }

    /// A failed run: retried when the reason may pass, else failed for good (silently for a page without video).
    fn fetch_failed(&self, job: &JobRef, name: &str, r: &FetchResult) {
        let permanent = r.outcome == Outcome::FAILED_PERMANENT;
        let reason = r.reason.as_str();
        if permanent && reason == fetch::PIXIV_LOGIN {
            self.tools().connect_pixiv();
        }
        let how = if !permanent {
            Failure::Retry
        } else if reason == fetch::NO_VIDEO_ON_PAGE {
            Failure::PermanentSilent
        } else {
            Failure::Permanent
        };
        self.fail(job, name, &reason_message(reason, &job.link), how);
    }

    /// Runs the tool for the job, once no tool is being replaced. A cancel asked before it starts (e.g. while tools
    /// were installed) counts too: the job's cancel switch is already on, and `fetch::run` doesn't start.
    fn fetch(&self, job: &JobRef, name: &str, out_dir: &Path, paths: &toolsetup::Located) -> FetchResult {
        let link = &job.link;
        // gallery-dl sites keep the site's own files: no quality cap, and no percentage while it reads the post
        // (until then the site-colored tile shows the arrow)
        let originals = job::keeps_originals(link.site);
        let cookie_file = self.cookies.of_link(link);
        *self.active_site.lock().unwrap() = Some(link.site);
        let percent = if originals { -1 } else { 0 };
        self.active_percent.store(percent, Ordering::Relaxed);
        {
            let mut s = job.state();
            s.status = Status::DOWNLOADING;
            s.percent = percent;
        }
        self.ui.refresh();
        self.ui.status(&Message::new("Descargando %s…").arg(name));
        let cap = if originals { Quality::BEST } else { self.prefs.quality_for(link.site) };
        crate::log::write(format!(
            "Downloading {}{}{}",
            link.url,
            match &cookie_file {
                Some(c) => format!(" with cookies {}", c.display()),
                None => " without cookies".into(),
            },
            if cap == Quality::BEST { String::new() } else { format!(", up to {}", cap.label()) }
        ));
        let cancel = self.start_fetching();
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
        *self.fetching.lock().unwrap() = false;
        result
    }

    /// Marks the tool as running once no tool is being replaced (an install that held the queue after this job
    /// was taken), or at once when the job was cancelled meanwhile. Gives the job's cancel switch.
    fn start_fetching(&self) -> Cancel {
        loop {
            let cancel = {
                let mut p = self.pending.lock().unwrap();
                while self.tools_busy.load(Ordering::SeqCst) && !p.cancel.is_cancelled() {
                    p = self.wakeup.wait(p).unwrap(); // hold(false) and cancel() notify
                }
                p.cancel.clone()
            };
            let mut running = self.fetching.lock().unwrap();
            // looked at again under this lock: an install sets tools_busy first, then waits on this flag
            if !self.tools_busy.load(Ordering::SeqCst) || cancel.is_cancelled() {
                *running = true;
                self.fetch_started_at.store(now_ms() - FETCH_START_MARGIN_MS, Ordering::Relaxed);
                return cancel;
            }
        }
    }

    /// The download ended well. gallery-dl keeps the site's own format (webm, gif…): with `convert` those become
    /// mp4 with ffmpeg (QuickTime-friendly).
    fn finish(
        &self,
        job: &JobRef,
        name: &str,
        out_dir: &Path,
        saved: &[String],
        convert: bool,
        ffmpeg: Option<&str>,
    ) -> Result<(), Message> {
        if saved.is_empty() {
            return Err(Message::new("No se guardó ningún archivo"));
        }
        let files: Vec<String> =
            saved.iter().map(|f| if convert { to_playable_mp4(f, ffmpeg, job) } else { f.clone() }).collect();
        self.history.add(&job.link.key).map_err(|e| Message::new(e.to_string()))?;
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
        let title =
            if s.title.trim().is_empty() { name.to_string() } else { names::shorten(s.title.trim(), TITLE_CHARS) };
        let first = PathBuf::from(&files[0]);
        s.files = files;
        s.status = Status::DONE;
        s.downloaded = now_ms();
        drop(s);
        self.ui.status(&Message::new("Listo: %s").arg(name));
        // every finished download, "Ya estaba en la carpeta" too (user asked: "cuando sea"); a click plays it, as
        // "Ver" does (Ajustes → Avisos may mute it)
        self.ui.notify_done(&lang::t("Descarga lista"), &lang::f("%s — haz clic para verlo", &[&title]), &first);
        Ok(())
    }

    /// Transient failures are retried silently (configurable count, growing delay); only the final failure
    /// notifies, unless silent. Permanent ones (live stream, no video, login needed, yt-dlp missing) fail at once.
    fn fail(&self, job: &JobRef, name: &str, msg: &Message, how: Failure) {
        let max = self.prefs.max_retries();
        let attempt = job.state().attempt;
        if how == Failure::Retry && attempt < max {
            let attempt = attempt + 1;
            let wait = i64::from(self.prefs.retry_delay_sec()) * i64::from(attempt);
            let when = wait_message(wait);
            {
                let mut s = job.state();
                s.attempt = attempt;
                s.status = Status::QUEUED; // keeps its slot in the queue (and in the tray count) while waiting
                s.percent = -1;
                s.message = Message::new("Falló (%s). Reintento %d/%d en %s")
                    .nested(msg.clone())
                    .arg(attempt)
                    .arg(max)
                    .nested(when.clone());
                s.not_before = now_ms() + wait * 1000;
            }
            job.add_output(&wire::note(
                &Message::new("reintento automático %d/%d en %d s").arg(attempt).arg(max).arg(wait),
            ));
            crate::log::write(format!("Auto-retry {attempt}/{max} in {wait}s: {}", job.link.url));
            self.ui.status(&Message::new("Reintentará %s en %s").arg(name).nested(when));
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
        self.ui.status(&Message::new("Falló %s — mira Fallidas en la ventana").arg(name));
        if how == Failure::PermanentSilent {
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
                self.queue.ui.status(&Message::new("Descargando %s… %d%%").arg(&self.name).arg(pct));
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
        // FOUND lines too: the window words them (Detalles)
        self.job.add_output(line);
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
                job.add_output(&wire::note(&Message::new("convertido a mp4: %s").arg(&out)));
            }
            out
        }
        Err(e) => {
            job.add_output(&wire::note(&Message::new("no se pudo convertir %s: %s").arg(file).arg(&e)));
            file.to_string()
        }
    }
}

/// A finished download with files: whether its first file is still there, and its size (-1 when gone). Any other
/// row is never missing.
fn check_file(j: &JobRef) {
    let file = if j.status() == Status::DONE { j.first_file() } else { None };
    let mut s = j.state();
    match file {
        Some(file) => {
            s.missing = !file.is_file();
            s.bytes = if s.missing { -1 } else { file_size(&file) };
        }
        None => s.missing = false,
    }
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
        opener::forget_playable(&file);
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

    fn to_top(&self, job: &JobRef) {
        {
            let mut p = self.pending.lock().unwrap();
            let Some(i) = p.list.iter().position(|j| Arc::ptr_eq(j, job)) else { return };
            let j = p.list.remove(i).unwrap();
            p.list.push_front(j);
            self.wakeup.notify_all();
        }
        crate::log::write(format!("Queue move {} -> top", job.link.url));
    }

    fn cancel(&self, job: &JobRef) {
        let (was_pending, is_current) = {
            let mut p = self.pending.lock().unwrap();
            let (was_pending, is_current) = p.take(job);
            if is_current {
                // fetch::run kills the tool (ffmpeg children too), deletes partial files and returns CANCELLED; not
                // started yet, it returns CANCELLED at once
                p.cancel.cancel();
                self.wakeup.notify_all(); // a job waiting for the tools to be done
            }
            (was_pending, is_current)
        };
        if was_pending {
            self.mark_cancelled(job);
        } else if is_current {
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
        if self.can_start_again(job) {
            crate::log::write(format!("Retry {}", job.link.url));
            self.enqueue(job);
        }
    }

    fn remove(&self, job: &JobRef) {
        let (was_pending, is_current) = self.pending.lock().unwrap().take(job);
        if is_current {
            return; // only cancelled, never removed while downloading
        }
        if was_pending {
            self.unqueue(job);
        }
        self.jobs.lock().unwrap().retain(|j| !Arc::ptr_eq(j, job));
        self.save();
        self.ui.refresh();
        crate::log::write(format!("Removed {}", job.link.url));
    }

    fn remove_finished(&self, which: &dyn Fn(&JobRef) -> bool) {
        let removed = {
            let mut jobs = self.jobs.lock().unwrap();
            let before = jobs.len();
            jobs.retain(|j| !(j.is_finished() && which(j)));
            before - jobs.len()
        };
        self.save();
        self.ui.refresh();
        crate::log::write(format!("Removed {removed} finished rows"));
    }

    fn set_paused(&self, on: bool) {
        self.paused.store(on, Ordering::Relaxed);
        self.wake(None);
        crate::log::write(format!("Queue {}", if on { "paused" } else { "resumed" }));
        if on {
            self.ui.status(&Message::new("Cola en pausa (lo que se está bajando termina)"));
        } else {
            self.ui.status_idle();
        }
        self.ui.refresh();
    }

    fn check_files(&self) {
        let jobs = self.jobs_snapshot();
        std::thread::spawn(move || {
            for j in jobs {
                check_file(&j);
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
        if !self.can_start_again(job) {
            return;
        }
        delete_download_files(job, "Deleted for a new download "); // enqueue forgets them
        crate::log::write(format!(
            "Download again {} (quality {})",
            job.link.url,
            self.prefs.quality_for(job.link.site).label()
        ));
        self.enqueue(job);
    }
}

impl QueueStatus for DownloadQueue {
    fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    fn tools_busy(&self) -> bool {
        self.tools_busy.load(Ordering::SeqCst)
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
        self.tools_busy.store(hold, Ordering::SeqCst);
        self.ui.refresh();
        if !hold {
            self.wake(None);
            self.details_when_idle();
        }
    }

    fn fetching(&self) -> bool {
        *self.fetching.lock().unwrap()
    }
}

impl RunningDownload for DownloadQueue {
    fn running(&self) -> Running {
        let mut busy = Vec::new();
        for j in self.jobs_snapshot() {
            if j.status() == Status::DOWNLOADING {
                busy.extend(j.destinations.lock().unwrap().iter().cloned());
            }
        }
        let active = *self.fetching.lock().unwrap() || !busy.is_empty();
        Running { active, started_at: self.fetch_started_at.load(Ordering::Relaxed), destinations: busy }
    }
}

/// How long until a retry, as the row and the status line word it: "30 s", "2 min" (data: worded where shown).
fn wait_message(seconds: i64) -> Message {
    if seconds < 60 {
        Message::new("%d s").arg(seconds)
    } else {
        Message::new("%d min").arg(seconds / 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use crate::prefs::key;
    use crate::prefs::Prefs;
    #[cfg(unix)]
    use crate::testkit::Kept;
    use crate::testkit::{temp_dir, Said};

    fn queue(dir: &Path) -> Arc<DownloadQueue> {
        let prefs = Arc::new(Prefs::memory(crate::prefs::Props::new()));
        let cookies = Arc::new(CookieFiles::new(prefs.clone(), dir.join("Downloads")));
        DownloadQueue::new(dir, prefs, cookies, Arc::new(Said::default()))
    }

    fn link(id: &str) -> Link {
        Link::new(Site::YOUTUBE, format!("yt:{id}"), format!("https://www.youtube.com/watch?v={id}"))
    }

    fn temp(name: &str) -> PathBuf {
        temp_dir(&format!("queue-{name}"))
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
        q.to_top(&c);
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
        q.fail(&j, "YouTube x", &Message::new("boom"), Failure::Retry);
        assert_eq!(j.status(), Status::QUEUED);
        assert_eq!(j.state().attempt, 1);
        assert!(j.state().not_before > now_ms());
        q.fail(&j, "YouTube x", &Message::new("boom"), Failure::Retry);
        assert_eq!(j.status(), Status::FAILED);
        let m = j.state().message.text_in(false);
        assert!(m.contains("tras 1 reintento") && m.starts_with("boom"), "{m}");
        let _ = std::fs::remove_dir_all(&dir);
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
        let mut start = crate::prefs::Props::new();
        start.insert(key::VIDEOS_DIR.into(), videos.to_string_lossy().into_owned());
        start.insert(key::RETRY_DELAY_SEC.into(), "10".into());
        let prefs = Arc::new(Prefs::memory(start));
        let cookies = Arc::new(CookieFiles::new(prefs.clone(), dir.join("Downloads")));
        let said = Arc::new(Said::default());
        let q = DownloadQueue::new(dir, prefs, cookies, said.clone());
        q.set_tools(ToolSetup::with_store(said.clone(), q.clone(), Box::new(Kept::default())));
        q.use_tools(toolsetup::Located { yt_dlp: Some(tool.to_string_lossy().into_owned()), ..Default::default() });
        q.start();
        (q, said)
    }

    #[cfg(unix)]
    fn wait_until(what: &str, f: impl Fn() -> bool) {
        for _ in 0..500 {
            if f() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out waiting for {what}");
    }

    #[cfg(unix)]
    fn wait_for(j: &JobRef, status: Status) {
        wait_until(&format!("{} to become {status:?}: {}", j.link.key, j.output_text()), || j.status() == status);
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
        assert!(q.was_downloaded("yt:ok") && !q.is_queued("yt:ok"));
        assert!(std::fs::read_to_string(dir.join("downloaded.txt")).unwrap().contains("yt:ok"));
        assert!(!said.any("notify"), "success is no failure notification");
        let clip = dir.join("Videos").join("clip.mp4");
        let played = format!("[{}]", clip.display());
        assert!(
            said.0.lock().unwrap().iter().any(|l| l.starts_with("done ") && l.ends_with(&played)),
            "a click plays it"
        );
        assert_eq!(q.pending_count(), 0);

        // Borrar archivo: the file goes, the row stays as gone; then the check sees it gone
        q.delete_files(&j);
        assert!(!dir.join("Videos").join("clip.mp4").exists());
        q.check_files();
        wait_until("the check to see it gone", || j.state().missing);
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
        assert!(said.any("notify"), "a final failure notifies");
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
        assert!(q.is_paused() && !q.downloading());
        q.cancel_all();
        assert!(q.queue_snapshot().is_empty());
        assert!(q.finished_snapshot().iter().all(|j| j.status() == Status::CANCELLED));
        q.set_paused(false);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A download whose tool is gone installs it from the worker itself: the install must not wait for that
    /// download to end (it waited for itself, forever, and the queue stopped).
    #[cfg(unix)]
    #[test]
    fn an_install_from_the_worker_does_not_wait_for_itself() {
        let dir = temp("install-from-worker");
        let q = queue(&dir);
        let tools = ToolSetup::with_store(Arc::new(Said::default()), q.clone(), Box::new(Kept::default()));
        q.add(link("a"), None);
        let _job = q.take_next(); // the worker's job, before its tool runs: where download() installs
        assert!(q.downloading() && !Gate::fetching(&*q));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(tools.run_install(&crate::proc::strings(&["sh", "-c", "exit 0"]), "nothing"));
        });
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)), Ok(true), "the install waited for its own caller");
        assert!(!q.tools_busy(), "the queue goes on");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// "fetching" (what an install waits for) is true exactly while the tool runs.
    #[cfg(unix)]
    #[test]
    fn fetching_is_while_the_tool_runs() {
        let dir = temp("worker-fetching");
        let (q, _) = working_queue(&dir, "sleep 5\n");
        q.add(link("slow"), None);
        let j = q.queue_snapshot()[0].clone();
        wait_until("the tool to run", || Gate::fetching(&*q));
        assert!(q.running().active);
        q.cancel(&j);
        wait_for(&j, Status::CANCELLED);
        wait_until("the tool to stop", || !Gate::fetching(&*q));

        // held for an install: nothing starts, and a waiting job can still be cancelled
        Gate::hold(&*q, true);
        q.add(link("held"), None);
        let held = q.queue_snapshot().into_iter().find(|j| j.link.key == "yt:held").unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(held.status(), Status::QUEUED, "nothing starts while tools are replaced");
        q.cancel(&held);
        assert_eq!(held.status(), Status::CANCELLED);
        Gate::hold(&*q, false);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
