//! The published date and author of finished downloads saved without them: looked up one video at a time, only
//! while the queue is idle (`DownloadQueue::start_details`, `details_when_idle`).

use super::DownloadQueue;
use crate::hosts::QueueHost;
use crate::job::{self, JobRef, Status, NOT_SAID};
use instatray_engine::fetch;
use instatray_engine::{Cancel, Quality};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::Duration;

/// The first lookup waits for the startup work …
const DETAILS_FIRST: Duration = Duration::from_secs(20);
/// … then one video at a time, this far apart (longer after no answer), each given this long.
const DETAILS_GAP: Duration = Duration::from_secs(3);
const DETAILS_GAP_NO_ANSWER: Duration = Duration::from_secs(5);

impl DownloadQueue {
    /// At start: finished downloads saved before dates and authors were recorded get them (see `look_up_details`).
    pub fn start_details(self: &Arc<Self>) {
        self.look_up_details(DETAILS_FIRST);
    }

    /// The queue went idle: a download that just finished without its date or author gets them.
    pub(super) fn details_when_idle(&self) {
        if let Some(me) = self.me.get().and_then(Weak::upgrade) {
            me.look_up_details(DETAILS_GAP);
        }
    }

    /// Finished downloads without a date or an author (saved before they were recorded, or the site didn't say
    /// during the download): asks the site for both, one video at a time, only while nothing downloads and the
    /// tools aren't being installed, a few seconds apart. What the site answered without is `NOT_SAID` (never asked
    /// again), and so is everything on gallery-dl sites (it can't be asked); no answer is retried at the next
    /// start, since it may just be the network. One thread, started after `first` when there is something to ask
    /// and ended when there is nothing left (or the queue got busy: it is started again when it goes idle), so an
    /// idle app has no thread waking up for this.
    fn look_up_details(self: &Arc<Self>, first: Duration) {
        if self.next_without_details().is_none() || self.details_running.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        let started = std::thread::Builder::new().name("video-details".into()).spawn(move || {
            std::thread::sleep(first);
            loop {
                if let Some(next) = me.next_without_details() {
                    me.details_asked.lock().unwrap().insert(next.id);
                    std::thread::sleep(if me.fill_details(&next) { DETAILS_GAP } else { DETAILS_GAP_NO_ANSWER });
                    continue;
                }
                me.details_running.store(false, Ordering::SeqCst);
                // one may have finished between the look and the store: go on unless another thread took it
                if me.next_without_details().is_none() || me.details_running.swap(true, Ordering::SeqCst) {
                    return;
                }
            }
        });
        if started.is_err() {
            self.details_running.store(false, Ordering::SeqCst);
        }
    }

    /// While idle (nothing downloading or waiting, no tools being installed): the first finished row without a
    /// date or an author that wasn't asked about yet this session.
    fn next_without_details(&self) -> Option<JobRef> {
        let idle = !self.downloading() && !self.tools_busy.load(Ordering::SeqCst) && self.queue_snapshot().is_empty();
        if !idle {
            return None;
        }
        let asked = self.details_asked.lock().unwrap();
        self.jobs_snapshot().into_iter().find(|j| {
            let s = j.state();
            s.status == Status::DONE && (s.published.is_empty() || s.author.is_empty()) && !asked.contains(&j.id)
        })
    }

    /// Asks the site for the job's date and author and saves them (`NOT_SAID` for what it answered without), within
    /// the engine's time limit for the question. False when no answer came (left empty: asked again at the next
    /// start).
    fn fill_details(&self, job: &JobRef) -> bool {
        let found = if job::keeps_originals(job.link.site) {
            Some(fetch::Details { published: None, author: None })
        } else {
            let req = self.cookies.probe_request(&job.link, Quality::BEST);
            fetch::details(&req, &self.locate(), &Cancel::new()).ok().flatten()
        };
        let Some(found) = found else {
            crate::log::write(format!("Details of {}: no answer", job.link.key));
            return false;
        };
        {
            let mut s = job.state();
            if s.published.is_empty() {
                s.published = found.published.unwrap_or_else(|| NOT_SAID.into());
            }
            if s.author.is_empty() {
                s.author = found.author.unwrap_or_else(|| NOT_SAID.into());
            }
            crate::log::write(format!("Details of {}: {} · {}", job.link.key, s.published, s.author));
        }
        self.save();
        true
    }
}
