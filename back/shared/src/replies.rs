//! What the back answers the front's questions with (Acciones, Ajustes): plain data, written and read by wire.rs.
//! The questions themselves are the back's host traits (the app's hosts.rs).

use instatray_engine::{Quality, Site};
use std::path::PathBuf;

/// What the Acciones window shows of a download.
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

/// One site's cookies in Ajustes → Cookies.
#[derive(Clone, Debug, PartialEq)]
pub struct CookieRow {
    pub site: Site,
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

/// Ajustes → Limpiar residuos, after the Yes: how many files went and how much space they freed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Freed {
    pub count: u64,
    pub bytes: u64,
}

/// Ajustes → Inicio → "Abrir al iniciar sesión" (the app's autostart.rs finds and changes it).
/// OTHER: the system opens InstaTray, but another copy (or also another copy).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(non_camel_case_types, clippy::upper_case_acronyms)]
pub enum AutostartState {
    OFF,
    ON,
    OTHER,
    UNAVAILABLE,
}

impl AutostartState {
    pub const VALUES: [AutostartState; 4] =
        [AutostartState::OFF, AutostartState::ON, AutostartState::OTHER, AutostartState::UNAVAILABLE];

    /// The state a name stands for (what crosses the channel).
    pub fn parse(name: &str) -> Option<AutostartState> {
        AutostartState::VALUES.into_iter().find(|s| s.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            AutostartState::OFF => "OFF",
            AutostartState::ON => "ON",
            AutostartState::OTHER => "OTHER",
            AutostartState::UNAVAILABLE => "UNAVAILABLE",
        }
    }
}

/// other: the copy opened instead of this one (OTHER only), as a path to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutostartStatus {
    pub state: AutostartState,
    pub other: String,
}

impl AutostartStatus {
    pub fn of(state: AutostartState) -> AutostartStatus {
        AutostartStatus { state, other: String::new() }
    }
}
