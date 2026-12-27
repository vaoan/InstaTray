//! What the front can ask the back, split by who asks (port of `QueueHost`, `IntakeHost`, `ActionsHost` and SetupHost):
//! the queue, the links coming in, Acciones and Ajustes. The channel (backlink.rs) only forwards to these, so
//! tests drive it with stubs.

use crate::autostart;
use crate::job::{Filter, JobRef, Notice};
use crate::query::{self, Menus, QueryResult, Sort};
use instatray_engine::{Quality, Site};
use std::path::PathBuf;

/// A callback the back calls once, from any thread.
pub type Once<T> = Box<dyn FnOnce(T) + Send>;
/// A callback the back may call several times, from any thread.
pub type Many<T> = Box<dyn Fn(T) + Send + Sync>;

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

    /// The tool output of a row, for Detalles.
    fn output(&self, job: &JobRef) -> String {
        job.output_text()
    }

    /// The rows the window lists for a chip, the search box, the site/author menus and an order, out of ordered.
    fn filter(&self, status: Filter, search: &str, sort: Sort, menus: &Menus, ordered: &[JobRef]) -> QueryResult {
        query::run(status, search, sort, menus, ordered, crate::time::now_ms())
    }
}

/// How links get in: typed or pasted into the window, or seen on the clipboard and left for the user to decide.
pub trait IntakeHost: Send + Sync {
    /// Downloads every link in text (like the clipboard, re-downloads allowed); calls `on_nothing_found` if none.
    fn submit(&self, text: &str, on_nothing_found: Once<()>);
    /// Links the clipboard watcher did not download.
    fn notice(&self) -> Option<Notice>;
    fn accept_notice(&self);
    fn dismiss_notice(&self);
    /// Copies text without the clipboard watcher treating it as a new link to download.
    fn copy_to_clipboard_silently(&self, text: &str);
}

/// What the Acciones window shows of a download (see ActionsHost.java).
#[derive(Clone, Debug, PartialEq)]
pub struct Inspection {
    pub file: Option<PathBuf>,
    pub exists: bool,
    pub file_height: i32,
    pub setting: Quality,
    pub own_setting: bool,
    /// -1 while still asking the site, 0 unknown.
    pub planned_height: i32,
    /// gallery-dl site: always the original file, no quality.
    pub original: bool,
}

impl Inspection {
    /// Downloading again would give another quality.
    pub fn differs(&self) -> bool {
        if self.original || self.file_height <= 0 {
            return false;
        }
        if self.planned_height > 0 {
            return self.planned_height != self.file_height;
        }
        self.setting.height() > 0 && self.file_height > self.setting.height() as i32
    }

    pub fn can_redownload(&self) -> bool {
        self.exists && self.differs()
    }
}

/// Acciones → Sonido → Extraer (audio.rs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(non_camel_case_types, clippy::upper_case_acronyms)]
pub enum AudioOutcome {
    SAVED,
    ALREADY_THERE,
    NO_AUDIO,
    NO_FFMPEG,
    NO_FILE,
    FAILED,
}

impl AudioOutcome {
    pub const VALUES: [AudioOutcome; 6] = [
        AudioOutcome::SAVED,
        AudioOutcome::ALREADY_THERE,
        AudioOutcome::NO_AUDIO,
        AudioOutcome::NO_FFMPEG,
        AudioOutcome::NO_FILE,
        AudioOutcome::FAILED,
    ];

    /// The outcome a name stands for (what crosses the channel).
    pub fn parse(name: &str) -> Option<AudioOutcome> {
        AudioOutcome::VALUES.into_iter().find(|o| o.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            AudioOutcome::SAVED => "SAVED",
            AudioOutcome::ALREADY_THERE => "ALREADY_THERE",
            AudioOutcome::NO_AUDIO => "NO_AUDIO",
            AudioOutcome::NO_FFMPEG => "NO_FFMPEG",
            AudioOutcome::NO_FILE => "NO_FILE",
            AudioOutcome::FAILED => "FAILED",
        }
    }
}

/// file: the audio file (SAVED, `ALREADY_THERE`); codec: the video's sound as ffprobe names it; encoder: what
/// wrote the file ("copy", "FLAC"…); tried: how many encoders competed.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioResult {
    pub outcome: AudioOutcome,
    pub file: Option<PathBuf>,
    pub codec: String,
    pub encoder: String,
    pub tried: u32,
}

impl AudioResult {
    pub fn of(outcome: AudioOutcome) -> AudioResult {
        AudioResult { outcome, file: None, codec: String::new(), encoder: String::new(), tried: 0 }
    }
}

pub trait ActionsHost: Send + Sync {
    /// Calls back twice: first with `planned_height` -1 (the file is known), then with the site's answer.
    fn inspect(&self, job: &JobRef, answer: Many<Inspection>);
    fn extract_audio(&self, job: &JobRef, answer: Once<AudioResult>);
}

/// One site's cookies in Ajustes → Cookies.
#[derive(Clone, Debug, PartialEq)]
pub struct CookieRow {
    pub site: Site,
    pub name: String,
    pub file: Option<PathBuf>,
    pub chosen: bool,
    pub on: bool,
}

/// Ajustes → Limpiar residuos.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Residue {
    pub files: Vec<PathBuf>,
    pub bytes: u64,
    pub folder_unreadable: bool,
}

pub trait SetupHost: Send + Sync {
    fn cookies_summary(&self, answer: Once<String>);
    fn cookie_rows(&self, answer: Once<Vec<CookieRow>>);
    fn find_residue(&self, answer: Once<Residue>);
    fn delete_residue(&self, residue: Residue, answer: Once<String>);
    fn autostart(&self, answer: Once<autostart::Status>);
    fn set_autostart(&self, on: bool, answer: Once<autostart::Status>);
    fn missing_tools(&self) -> Vec<String>;
    fn install_tools(&self, progress: Many<String>, done: Once<()>);
}
