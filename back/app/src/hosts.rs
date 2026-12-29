//! What the front can ask the back, split by who asks: the queue, the links coming in, Acciones and Ajustes. The
//! channel (backlink.rs) only forwards to these, so tests drive it with stubs. Their answers' data are the shared
//! crate's replies.rs (`crate::replies`).

use crate::job::{JobRef, Notice};
use crate::message::Message;
use crate::replies::{AudioResult, AutostartStatus, CookieRow, Freed, Inspection, Residue};
use std::path::PathBuf;

/// A callback the back calls once, from any thread: the answer to one question.
pub type Reply<T> = Box<dyn FnOnce(T) + Send>;
/// A callback the back may call several times, from any thread.
pub type Many<T> = Box<dyn Fn(T) + Send + Sync>;

/// Works the answer out on a thread of its own and hands it over (the channel's thread never waits for slow work).
pub fn answer<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, to: Reply<T>) {
    if let Err(e) = std::thread::Builder::new().name("answer".into()).spawn(move || to(work())) {
        crate::log::write(format!("ERROR starting a thread for an answer: {e}"));
    }
}

/// Whether the queue goes on: what the window (`QueueHost`) and the tray icon (`tray::Source`) both read.
pub trait QueueStatus: Send + Sync {
    fn is_paused(&self) -> bool;
    /// Tools are being installed or upgraded: the queue waits.
    fn tools_busy(&self) -> bool;
}

pub trait QueueHost: QueueStatus {
    /// Downloading first, then waiting, in order.
    fn queue_snapshot(&self) -> Vec<JobRef>;
    fn finished_snapshot(&self) -> Vec<JobRef>;
    /// Moves a waiting row to the top of the queue (next to start).
    fn to_top(&self, job: &JobRef);
    /// Stops a running download (the tool is killed, its partial files deleted) or takes a waiting one out of the
    /// queue; either ends as cancelled.
    fn cancel(&self, job: &JobRef);
    /// "Cancelar todas": cancels the running download and removes the waiting rows from the list.
    fn cancel_all(&self);
    fn retry(&self, job: &JobRef);
    fn remove(&self, job: &JobRef);
    fn remove_finished(&self, which: &dyn Fn(&JobRef) -> bool);
    fn set_paused(&self, on: bool);
    /// Re-checks finished rows' files (missing, bytes).
    fn check_files(&self);
    /// Deletes the download's files for good; the row stays (then shows as missing).
    fn delete_files(&self, job: &JobRef);
    /// Deletes the download's files and downloads the link again with the current settings.
    fn redownload(&self, job: &JobRef);

    /// The row of a link key: downloading or waiting first, then finished.
    fn find_key(&self, key: &str) -> Option<JobRef> {
        self.find_job(&|j| j.link.key == key)
    }

    /// The row of a session id (how the channel names rows).
    fn find_id(&self, id: u64) -> Option<JobRef> {
        self.find_job(&|j| j.id == id)
    }

    /// The first row that matches: downloading or waiting first, then finished.
    fn find_job(&self, matches: &dyn Fn(&JobRef) -> bool) -> Option<JobRef> {
        self.queue_snapshot().into_iter().chain(self.finished_snapshot()).find(|j| matches(j))
    }

    /// The tool output of a row, for Detalles.
    fn output(&self, job: &JobRef) -> String {
        job.output_text()
    }
}

/// How links get in: typed or pasted into the window, or seen on the clipboard and left for the user to decide.
pub trait IntakeHost: Send + Sync {
    /// Downloads every link in text (like the clipboard, re-downloads allowed); false when it had none.
    fn submit(&self, text: &str) -> bool;
    /// The same with what is on the clipboard (text, and the page when it was a rich copy); false: no link there.
    fn submit_copied(&self) -> bool;
    /// Links the clipboard watcher did not download.
    fn notice(&self) -> Option<Notice>;
    fn accept_notice(&self);
    fn dismiss_notice(&self);
    /// Copies text without the clipboard watcher treating it as a new link to download.
    fn copy_to_clipboard_silently(&self, text: &str);
}

/// Questions about one row's file: Acciones', and the downloads window's thumbnails.
pub trait ActionsHost: Send + Sync {
    /// Calls back twice: first `asking` (the file is known), then with the site's answer.
    fn inspect(&self, job: &JobRef, answer: Many<Inspection>);
    fn extract_audio(&self, job: &JobRef, answer: Reply<AudioResult>);
    /// The picture of the row's video (PNG, `replies::THUMB_W` × `THUMB_H`), or None.
    fn thumbnail(&self, job: &JobRef, answer: Reply<Option<Vec<u8>>>);
}

pub trait SetupHost: Send + Sync {
    fn cookie_rows(&self, answer: Reply<Vec<CookieRow>>);
    fn find_residue(&self, answer: Reply<Residue>);
    /// Deletes the files `find_residue` listed that are still residue now.
    fn delete_residue(&self, files: Vec<PathBuf>, answer: Reply<Freed>);
    fn autostart(&self, answer: Reply<AutostartStatus>);
    fn set_autostart(&self, on: bool, answer: Reply<AutostartStatus>);
    /// The download tools not found (looking takes a moment: off the channel's thread).
    fn missing_tools(&self, answer: Reply<Vec<String>>);
    fn install_tools(&self, progress: Many<Message>, done: Reply<()>);
}
