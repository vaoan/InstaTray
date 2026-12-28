//! The back's live download: what was asked (`link`), its state behind one mutex (taken briefly), and the worker's
//! own part: the cancel flag, the files the tool announced, its output for "Detalles". Shared (Arc) between the
//! queue's worker, the channel and the tray. What both sides read of a job (its status, `JobState`, the channel's
//! `Row`, the chips) is the shared crate's job.rs, re-exported here. jobs.tsv, the saved list, is jobline.rs.

pub use instatray_shared::job::*;

use instatray_engine::{Engine, Link, Site};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

pub type JobRef = Arc<Job>;

/// gallery-dl sites save the site's original files: no quality cap, nothing to ask the site before downloading
/// (planned height, date, author).
pub fn keeps_originals(site: Site) -> bool {
    site.engine() == Engine::GALLERY_DL
}

const MAX_OUTPUT_LINES: usize = 400;
static IDS: AtomicU64 = AtomicU64::new(0);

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

    /// The job as the channel and the search read it: its names and a copy of its state.
    pub fn row(&self) -> Row {
        Row { id: self.id, link: self.link.clone(), created: self.created_at, state: self.snapshot() }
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
        self.state().status_text(crate::time::now_ms())
    }
}

/// What is downloading and waiting (in queue order), then finished jobs, newest first.
pub fn ordered(queue: &[JobRef], finished: &[JobRef]) -> Vec<JobRef> {
    let mut list: Vec<JobRef> = queue.to_vec();
    let mut done: Vec<JobRef> = finished.to_vec();
    done.sort_by_key(|j| std::cmp::Reverse(j.created_at));
    list.extend(done);
    list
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
    fn rows_and_order() {
        let at = |key: &str, created| Job::new(Link::new(Site::X, key.into(), "u".into()), created);
        let (q, old, new) = (at("x:q", 1), at("x:old", 2), at("x:new", 3));
        new.state().title = "t".into();
        let r = new.row();
        assert_eq!((r.id, r.created, r.title.as_str(), r.link.key.as_str()), (new.id, 3, "t", "x:new"));
        let keys: Vec<String> = ordered(&[q], &[old, new]).iter().map(|j| j.link.key.clone()).collect();
        assert_eq!(keys, ["x:q", "x:new", "x:old"]);
    }
}
