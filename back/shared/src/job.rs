//! One download request: what was asked, what happened, and the tool's output for "Detalles"; plus what the
//! window's list is made of: Filter (the chips), Notice (links the watcher skipped), ordered, `ALREADY_THERE`.
//! (Port of Job.java and JobView.java.) jobs.tsv, the saved list, is the back's (app/src/jobline.rs).
//!
//! A Job is shared (Arc) between the queue's worker, the channel and the tray; its changing part sits behind one
//! mutex (`state()`), taken briefly.

use crate::lang::{self, t};
use instatray_engine::Link;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

pub type JobRef = Arc<Job>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(non_camel_case_types, clippy::upper_case_acronyms)]
pub enum Status {
    QUEUED,
    DOWNLOADING,
    DONE,
    FAILED,
    CANCELLED,
}

impl Status {
    pub const ALL: [Status; 5] = [Status::QUEUED, Status::DOWNLOADING, Status::DONE, Status::FAILED, Status::CANCELLED];

    pub fn name(self) -> &'static str {
        match self {
            Status::QUEUED => "QUEUED",
            Status::DOWNLOADING => "DOWNLOADING",
            Status::DONE => "DONE",
            Status::FAILED => "FAILED",
            Status::CANCELLED => "CANCELLED",
        }
    }

    pub fn parse(s: &str) -> Option<Status> {
        Status::ALL.into_iter().find(|st| st.name() == s)
    }

    /// Spanish key.
    pub fn label(self) -> &'static str {
        match self {
            Status::QUEUED => lang::key("En cola"),
            Status::DOWNLOADING => lang::key("Descargando"),
            Status::DONE => lang::key("Listo"),
            Status::FAILED => lang::key("Falló"),
            Status::CANCELLED => lang::key("Cancelado"),
        }
    }
}

/// The window's status chips.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(non_camel_case_types, clippy::upper_case_acronyms)]
pub enum Filter {
    ALL,
    DOWNLOADING,
    QUEUED,
    DONE,
    FAILED,
}

impl Filter {
    pub const VALUES: [Filter; 5] = [Filter::ALL, Filter::DOWNLOADING, Filter::QUEUED, Filter::DONE, Filter::FAILED];

    pub fn name(self) -> &'static str {
        match self {
            Filter::ALL => "ALL",
            Filter::DOWNLOADING => "DOWNLOADING",
            Filter::QUEUED => "QUEUED",
            Filter::DONE => "DONE",
            Filter::FAILED => "FAILED",
        }
    }

    pub fn parse(s: &str) -> Filter {
        Filter::VALUES.into_iter().find(|f| f.name().eq_ignore_ascii_case(s)).unwrap_or(Filter::ALL)
    }

    pub fn matches(self, status: Status) -> bool {
        match self {
            Filter::ALL => true,
            Filter::DOWNLOADING => status == Status::DOWNLOADING,
            Filter::QUEUED => status == Status::QUEUED,
            Filter::DONE => status == Status::DONE,
            Filter::FAILED => status == Status::FAILED || status == Status::CANCELLED,
        }
    }
}

/// Job.message of a download that finished without new data: its files were already in the folder.
pub const ALREADY_THERE: &str = lang::key("Ya estaba en la carpeta");

const MAX_OUTPUT_LINES: usize = 400;
static IDS: AtomicU64 = AtomicU64::new(0);

/// What changes while a job lives (the window's copy of a row holds one too, read from the channel).
#[derive(Clone, Debug, PartialEq)]
pub struct JobState {
    pub status: Status,
    /// 0..100 while downloading, -1 when unknown.
    pub percent: i32,
    pub message: String,
    pub files: Vec<String>,
    /// Page the link was found in (pasted HTML), or "" when the link itself was copied.
    pub page: String,
    /// Automatic retries already used for the current request.
    pub attempt: u32,
    /// Video title (or file name): tray tooltip while downloading, and the row title in the window.
    pub title: String,
    /// When the site published the video, "YYYYMMDD"; "" not known yet, "-" the site doesn't say.
    pub published: String,
    /// Who posted the video; "" not known yet, "-" the site doesn't say (or it can't be asked: gallery-dl).
    pub author: String,
    pub speed: String,
    pub eta: String,
    /// Size of the first downloaded file in bytes, -1 when unknown or missing (not persisted).
    pub bytes: i64,
    /// DONE, but its file is no longer where it was saved (not persisted).
    pub missing: bool,
    /// A waiting automatic retry is not started before this time (epoch ms).
    pub not_before: i64,
}

impl Default for JobState {
    /// A new job: waiting, nothing known yet.
    fn default() -> JobState {
        JobState {
            status: Status::QUEUED,
            percent: -1,
            message: String::new(),
            files: Vec::new(),
            page: String::new(),
            attempt: 0,
            title: String::new(),
            published: String::new(),
            author: String::new(),
            speed: String::new(),
            eta: String::new(),
            bytes: -1,
            missing: false,
            not_before: 0,
        }
    }
}

impl JobState {
    pub fn is_finished(&self) -> bool {
        matches!(self.status, Status::DONE | Status::FAILED | Status::CANCELLED)
    }

    pub fn has_published(&self) -> bool {
        self.published.len() == 8
    }

    pub fn has_author(&self) -> bool {
        !self.author.is_empty() && self.author != "-"
    }
}

pub struct Job {
    /// Unique while the back runs (not persisted): how the front names a row over the channel (PROTOCOL.md).
    pub id: u64,
    pub link: Link,
    pub created_at: i64,
    state: Mutex<JobState>,
    pub cancel_requested: AtomicBool,
    /// Files the tool announced ("[download] Destination: …"), so a cancel can delete exactly those.
    pub destinations: Mutex<Vec<String>>,
    output: Mutex<VecDeque<String>>,
}

impl Job {
    pub fn new(link: Link, created_at: i64) -> JobRef {
        Arc::new(Job {
            id: IDS.fetch_add(1, Ordering::Relaxed) + 1,
            link,
            created_at,
            state: Mutex::new(JobState::default()),
            cancel_requested: AtomicBool::new(false),
            destinations: Mutex::new(Vec::new()),
            output: Mutex::new(VecDeque::new()),
        })
    }

    pub fn state(&self) -> MutexGuard<'_, JobState> {
        self.state.lock().unwrap()
    }

    pub fn snapshot(&self) -> JobState {
        self.state().clone()
    }

    pub fn status(&self) -> Status {
        self.state().status
    }

    pub fn is_finished(&self) -> bool {
        self.state().is_finished()
    }

    /// The download's first file (the video, for single-video posts), if it saved any.
    pub fn first_file(&self) -> Option<PathBuf> {
        self.state().files.first().map(PathBuf::from)
    }

    pub fn add_output(&self, line: &str) {
        let mut out = self.output.lock().unwrap();
        if out.len() >= MAX_OUTPUT_LINES {
            out.pop_front();
        }
        out.push_back(line.to_string());
    }

    pub fn clear_output(&self) {
        self.output.lock().unwrap().clear();
    }

    pub fn output_text(&self) -> String {
        self.output.lock().unwrap().iter().cloned().collect::<Vec<_>>().join("\n")
    }

    pub fn status_text(&self) -> String {
        let s = self.state();
        status_text(&s, crate::time::now_ms())
    }
}

pub fn status_text(s: &JobState, now: i64) -> String {
    if s.status == Status::DOWNLOADING && s.percent >= 0 {
        return format!("{} {}%", t(s.status.label()), s.percent);
    }
    if s.status == Status::QUEUED && s.not_before > now {
        return lang::f("Reintento en %d s", &[&((s.not_before - now) / 1000).max(1)]);
    }
    t(s.status.label())
}

/// What is downloading and waiting (in queue order), then finished jobs, newest first.
pub fn ordered(queue: &[JobRef], finished: &[JobRef]) -> Vec<JobRef> {
    let mut list: Vec<JobRef> = queue.to_vec();
    let mut done: Vec<JobRef> = finished.to_vec();
    done.sort_by_key(|j| std::cmp::Reverse(j.created_at));
    list.extend(done);
    list
}

// ---------------------------------------------------------------- the notice of skipped links

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(non_camel_case_types, clippy::upper_case_acronyms)]
pub enum NoticeKind {
    ALREADY_DONE,
    COPIED_BEFORE,
}

impl NoticeKind {
    pub const VALUES: [NoticeKind; 2] = [NoticeKind::ALREADY_DONE, NoticeKind::COPIED_BEFORE];

    /// The kind a name stands for (what crosses the channel).
    pub fn parse(name: &str) -> Option<NoticeKind> {
        NoticeKind::VALUES.into_iter().find(|k| k.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            NoticeKind::ALREADY_DONE => "ALREADY_DONE",
            NoticeKind::COPIED_BEFORE => "COPIED_BEFORE",
        }
    }
}

/// Links the clipboard watcher saw but did not download; a card in the window with a button to get them.
#[derive(Clone, Debug)]
pub struct Notice {
    pub kind: NoticeKind,
    pub links: Vec<Link>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use instatray_engine::Site;

    #[test]
    fn output_keeps_the_last_lines() {
        let j = Job::new(Link::new(Site::YOUTUBE, "yt:a".into(), "https://youtu.be/a".into()), 5);
        for i in 0..410 {
            j.add_output(&i.to_string());
        }
        assert!(j.output_text().starts_with("10\n") && j.output_text().ends_with("\n409"));
    }

    #[test]
    fn filters() {
        assert!(Filter::FAILED.matches(Status::CANCELLED));
        assert!(!Filter::DONE.matches(Status::FAILED));
        assert_eq!(Filter::parse("done"), Filter::DONE);
        assert_eq!(Filter::parse("?"), Filter::ALL);
    }
}
