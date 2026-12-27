//! The published date and author of finished downloads saved without them: looked up one video at a time, only
//! while the queue is idle (`DownloadQueue::start_details`).

use super::DownloadQueue;
use crate::hosts::QueueHost;
use crate::job::{JobRef, Status};
use instatray_engine::fetch;
use instatray_engine::{Cancel, Engine, Quality};
use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

/// The published-date lookups (`start_details`): first after the startup work, then this often while busy …
const DETAILS_FIRST: Duration = Duration::from_secs(20);
const DETAILS_RECHECK: Duration = Duration::from_secs(60);
/// … one video at a time, this far apart (longer after no answer), each given this long.
const DETAILS_GAP: Duration = Duration::from_secs(3);
const DETAILS_GAP_NO_ANSWER: Duration = Duration::from_secs(5);
const DETAILS_TIMEOUT: Duration = Duration::from_secs(45);

impl DownloadQueue {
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
}
