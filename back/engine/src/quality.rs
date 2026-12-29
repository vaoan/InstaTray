//! The highest video resolution to download (yt-dlp sites; gallery-dl always takes the original file). A cap, not a
//! demand: the best format that fits is taken, and when none fits the download still happens at what there is.

named_enum! {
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
}

impl Quality {
    /// The enum name as saved (e.g. "P720"); anything unknown (or "", Java's null) is BEST.
    pub fn parse(name: &str) -> Quality {
        Self::from_name(name).unwrap_or(Quality::BEST)
    }

    /// Maximum height in pixels; 0 for BEST (no cap). Read from the name ("P720" → 720), so the list of values is
    /// the only place a height is written.
    pub fn height(&self) -> u32 {
        self.name().strip_prefix('P').and_then(|h| h.parse().ok()).unwrap_or(0)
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
