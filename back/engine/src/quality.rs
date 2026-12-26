//! The highest video resolution to download (yt-dlp sites; gallery-dl always takes the original file). A cap, not a
//! demand: the best format that fits is taken, and when none fits the download still happens at what there is.

#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum Quality {
    #[default]
    BEST,
    P2160,
    P1440,
    P1080,
    P720,
    P480,
    P360,
}

impl Quality {
    /// Every quality, in Java order.
    pub const ALL: &'static [Quality] =
        &[Quality::BEST, Quality::P2160, Quality::P1440, Quality::P1080, Quality::P720, Quality::P480, Quality::P360];

    pub fn values() -> &'static [Quality] {
        Self::ALL
    }

    /// The Java constant's name, as saved ("P720").
    pub fn name(&self) -> &'static str {
        match self {
            Quality::BEST => "BEST",
            Quality::P2160 => "P2160",
            Quality::P1440 => "P1440",
            Quality::P1080 => "P1080",
            Quality::P720 => "P720",
            Quality::P480 => "P480",
            Quality::P360 => "P360",
        }
    }

    /// The quality with this exact name, or None.
    pub fn from_name(name: &str) -> Option<Quality> {
        Self::ALL.iter().copied().find(|q| q.name() == name)
    }

    /// The enum name as saved (e.g. "P720"); anything unknown (or "", Java's null) is BEST.
    pub fn parse(name: &str) -> Quality {
        Self::from_name(name).unwrap_or(Quality::BEST)
    }

    /// Maximum height in pixels; 0 for BEST (no cap).
    pub fn height(&self) -> u32 {
        match self {
            Quality::BEST => 0,
            Quality::P2160 => 2160,
            Quality::P1440 => 1440,
            Quality::P1080 => 1080,
            Quality::P720 => 720,
            Quality::P480 => 480,
            Quality::P360 => 360,
        }
    }

    /// "Best" or "720p", "2160p"…
    pub fn label(&self) -> String {
        match self.height() {
            0 => "Best".to_string(),
            h => format!("{h}p"),
        }
    }

    /// yt-dlp's -f: video+audio within the cap first, then a single file within it, then anything.
    pub fn yt_dlp_format(&self) -> String {
        match self.height() {
            0 => "bv*+ba/b".to_string(),
            h => {
                let cap = format!("[height<={h}]");
                format!("bv*{cap}+ba/b{cap}/bv*+ba/b")
            }
        }
    }
}
