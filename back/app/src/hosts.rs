//! What the front can ask the back, split by who asks (port of `QueueHost`, `IntakeHost`, `ActionsHost` and
//! `SetupHost`): the queue, the links coming in, Acciones and Ajustes. The channel (backlink.rs) only forwards to
//! these, so tests drive it with stubs. Their answers' data are the shared crate's replies.rs (`crate::replies`).

use crate::job::{JobRef, Notice};
use crate::message::Message;
use crate::replies::AutostartStatus;
use crate::replies::{AudioResult, CookieRow, Freed, Inspection, Residue};

/// A callback the back calls once, from any thread.
pub type Once<T> = Box<dyn FnOnce(T) + Send>;
/// A callback the back may call several times, from any thread.
pub type Many<T> = Box<dyn Fn(T) + Send + Sync>;

/// Works the answer out on a thread of its own and hands it over (the channel's thread never waits for slow work).
pub fn answer<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, to: Once<T>) {
    std::thread::spawn(move || to(work()));
}

pub trait QueueHost: Send + Sync {
    /// Downloading first, then waiting, in order.
    fn queue_snapshot(&self) -> Vec<JobRef>;
    fn finished_snapshot(&self) -> Vec<JobRef>;
    fn tools_busy(&self) -> bool;
    /// delta: -1 up, 1 down, `i32::MIN` = first.
    fn move_job(&self, job: &JobRef, delta: i32);
    fn cancel(&self, job: &JobRef);
    fn cancel_all(&self);
    fn retry(&self, job: &JobRef);
    fn remove(&self, job: &JobRef);
    fn remove_finished(&self, which: &dyn Fn(&JobRef) -> bool);
    fn is_paused(&self) -> bool;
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
    /// Links the clipboard watcher did not download.
    fn notice(&self) -> Option<Notice>;
    fn accept_notice(&self);
    fn dismiss_notice(&self);
    /// Copies text without the clipboard watcher treating it as a new link to download.
    fn copy_to_clipboard_silently(&self, text: &str);
}

pub trait ActionsHost: Send + Sync {
    /// Calls back twice: first with `planned_height` -1 (the file is known), then with the site's answer.
    fn inspect(&self, job: &JobRef, answer: Many<Inspection>);
    fn extract_audio(&self, job: &JobRef, answer: Once<AudioResult>);
}

pub trait SetupHost: Send + Sync {
    fn cookie_rows(&self, answer: Once<Vec<CookieRow>>);
    fn find_residue(&self, answer: Once<Residue>);
    fn delete_residue(&self, residue: Residue, answer: Once<Freed>);
    fn autostart(&self, answer: Once<AutostartStatus>);
    fn set_autostart(&self, on: bool, answer: Once<AutostartStatus>);
    fn missing_tools(&self) -> Vec<String>;
    fn install_tools(&self, progress: Many<Message>, done: Once<()>);
}
