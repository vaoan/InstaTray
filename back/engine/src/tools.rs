//! Where the caller's download tools are: absolute paths, or None when one is missing. This library never installs
//! anything.

use std::path::Path;

pub trait Tools {
    fn yt_dlp(&self) -> Option<String>;

    fn gallery_dl(&self) -> Option<String>;

    fn ffmpeg(&self) -> Option<String>;

    /// Variables put into the tools' environment (on top of the inherited one). Empty by default; Java's default
    /// (the tools' folders before PATH, Python printing UTF-8) is `default_environment`.
    fn environment(&self) -> Vec<(String, String)> {
        Vec::new()
    }
}

/// What Java's `Tools.environment()` gives by default: yt-dlp finds ffmpeg and deno (YouTube needs it) through PATH,
/// so the tools' own folders go before the inherited PATH; Python prints UTF-8 (gallery-dl's "✔", non-Latin titles)
/// even on a Windows console.
pub fn default_environment(tools: &dyn Tools) -> Vec<(String, String)> {
    let mut dirs: Vec<String> = Vec::new();
    for tool in [tools.yt_dlp(), tools.gallery_dl(), tools.ffmpeg()].into_iter().flatten() {
        if let Some(parent) = Path::new(&tool).parent() {
            let d = parent.to_string_lossy().to_string();
            if !dirs.contains(&d) {
                dirs.push(d);
            }
        }
    }
    let inherited = std::env::var("PATH").unwrap_or_default();
    if !inherited.is_empty() && !dirs.contains(&inherited) {
        dirs.push(inherited);
    }
    let sep = if cfg!(windows) { ";" } else { ":" };
    vec![
        ("PATH".to_string(), dirs.join(sep)), // Windows environments ignore the case of names
        ("PYTHONUTF8".to_string(), "1".to_string()),
        ("PYTHONIOENCODING".to_string(), "utf-8".to_string()),
    ]
}

/// Tools given as plain values (Java: "a record with the three accessors implements it").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolPaths {
    pub yt_dlp: Option<String>,
    pub gallery_dl: Option<String>,
    pub ffmpeg: Option<String>,
    pub environment: Vec<(String, String)>,
}

impl ToolPaths {
    pub fn new(
        yt_dlp: Option<String>,
        gallery_dl: Option<String>,
        ffmpeg: Option<String>,
        environment: Vec<(String, String)>,
    ) -> ToolPaths {
        ToolPaths { yt_dlp, gallery_dl, ffmpeg, environment }
    }
}

impl Tools for ToolPaths {
    fn yt_dlp(&self) -> Option<String> {
        self.yt_dlp.clone()
    }

    fn gallery_dl(&self) -> Option<String> {
        self.gallery_dl.clone()
    }

    fn ffmpeg(&self) -> Option<String> {
        self.ffmpeg.clone()
    }

    fn environment(&self) -> Vec<(String, String)> {
        self.environment.clone()
    }
}
