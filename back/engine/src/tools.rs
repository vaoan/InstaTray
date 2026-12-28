//! Where the caller's download tools are: absolute paths, or None when one is missing. This library never installs
//! anything.

use std::path::Path;

/// yt-dlp's command name (also the key of its Python in `Probe`).
pub const YT_DLP: &str = "yt-dlp";
/// gallery-dl's command name (also the key of its Python in `Probe`).
pub const GALLERY_DL: &str = "gallery-dl";

pub trait Tools {
    fn yt_dlp(&self) -> Option<String>;

    fn gallery_dl(&self) -> Option<String>;

    fn ffmpeg(&self) -> Option<String>;

    /// Variables put into the tools' environment (on top of the inherited one). yt-dlp finds ffmpeg and deno
    /// (YouTube needs it) through PATH, so the default puts the tools' own folders before the inherited PATH; Python
    /// prints UTF-8 (gallery-dl's "✔", non-Latin titles) even on a Windows console.
    fn environment(&self) -> Vec<(String, String)> {
        default_environment(self)
    }
}

fn default_environment<T: Tools + ?Sized>(tools: &T) -> Vec<(String, String)> {
    let mut dirs: Vec<String> = Vec::new();
    for tool in [tools.yt_dlp(), tools.gallery_dl(), tools.ffmpeg()].into_iter().flatten() {
        // a bare name ("yt-dlp") has the parent "" here and none in Java: no entry (an empty one means ".")
        if let Some(parent) = Path::new(&tool).parent().filter(|p| !p.as_os_str().is_empty()) {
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

#[cfg(test)]
mod tests {
    use super::Tools;

    struct Only(Option<String>);

    impl Tools for Only {
        fn yt_dlp(&self) -> Option<String> {
            self.0.clone()
        }

        fn gallery_dl(&self) -> Option<String> {
            self.0.clone()
        }

        fn ffmpeg(&self) -> Option<String> {
            None
        }
    }

    #[test]
    fn default_environment_puts_the_tools_folder_first() {
        let dir = std::env::temp_dir().join("tools");
        let env = Only(Some(dir.join("yt-dlp").to_string_lossy().to_string())).environment();
        let path = &env.iter().find(|(k, _)| k == "PATH").unwrap().1;
        assert!(path.starts_with(&*dir.to_string_lossy()), "{path}");
        assert_eq!(path.matches(&*dir.to_string_lossy()).count(), 1, "one entry per folder: {path}");
        assert!(env.contains(&("PYTHONUTF8".to_string(), "1".to_string())));
        assert!(env.contains(&("PYTHONIOENCODING".to_string(), "utf-8".to_string())));
        assert!(Only(None).environment().iter().any(|(k, v)| k == "PATH" && !v.starts_with(&*dir.to_string_lossy())));
        let bare = Only(Some("yt-dlp".to_string())).environment();
        let bare_path = &bare.iter().find(|(k, _)| k == "PATH").unwrap().1;
        assert_eq!(bare_path, &std::env::var("PATH").unwrap_or_default(), "a bare name adds no folder");
    }
}
