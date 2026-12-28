//! What the back answers the front's questions with (Acciones, Ajustes): plain data, written and read by wire.rs.
//! The questions themselves are the back's host traits (the app's hosts.rs).

use instatray_engine::{Quality, Site};
use std::path::PathBuf;

/// The size of a row's thumbnail ("thumbnail"), in pixels: the 64 × 36 pt the window's rows show it at, at 2x.
pub const THUMB_W: u32 = 128;
pub const THUMB_H: u32 = 72;

/// What the Acciones window shows of a download.
#[derive(Clone, Debug, PartialEq)]
pub struct Inspection {
    pub file: Option<PathBuf>,
    pub exists: bool,
    pub file_height: i32,
    pub setting: Quality,
    pub own_setting: bool,
    /// What a download today would get: `ASKING` while the site is still being asked, 0 unknown.
    pub planned_height: i32,
    /// gallery-dl site: always the original file, no quality.
    pub original: bool,
}

impl Inspection {
    /// `planned_height` of the first answer: the file is known, the site not asked yet.
    pub const ASKING: i32 = -1;

    /// The site is still being asked (the first of two answers).
    pub fn asking(&self) -> bool {
        self.planned_height == Inspection::ASKING
    }

    /// The height a download today would get, when the site said one.
    pub fn planned(&self) -> Option<i32> {
        (self.planned_height > 0).then_some(self.planned_height)
    }
}

channel_enum! {
    /// Acciones → Sonido → Extraer (audio.rs).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[expect(non_camel_case_types, reason = "SCREAMING names: what the channel and the files carry")]
    pub enum AudioOutcome {
        SAVED,
        ALREADY_THERE,
        NO_AUDIO,
        NO_FFMPEG,
        NO_FILE,
        FAILED,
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

channel_enum! {
    /// Ajustes → Inicio → "Abrir al iniciar sesión" (the app's autostart.rs finds and changes it).
    /// OTHER: the system opens InstaTray, but another copy (or also another copy).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum AutostartState {
        OFF,
        ON,
        OTHER,
        UNAVAILABLE,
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
