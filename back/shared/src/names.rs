//! How sites are called on screen and on disk, and small texts built from numbers and paths, as both sides show
//! them. The library's labels are English/tool words; these are the
//! app's. Each side has its own few more (the app's names.rs, the window's views).

use crate::lang::{self, t};
use instatray_engine::{Link, Site};
use std::path::Path;

/// A site's name in the current language (only the catch-alls have Spanish names).
pub fn display(site: Site) -> String {
    t(folder_name(site))
}

/// Spanish name of a site: its subfolder on disk (never changes with the language) and the key of its English
/// name. Only the catch-alls differ from the library's label.
pub fn folder_name(site: Site) -> &'static str {
    match site {
        Site::OTHER | Site::OTHER_GALLERY => lang::key("Otros sitios"),
        Site::EMBED => lang::key("Video embebido"),
        _ => site.label(),
    }
}

/// What the user sees as a link's site: its name, or the extractor/category name for catch-alls.
pub fn label(link: &Link) -> String {
    link.library_name().unwrap_or_else(|| display(link.site))
}

// ---------------------------------------------------------------- Format

pub fn bytes(b: f64) -> String {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.0} KB", b / 1024.0)
    }
}

/// Keeps the start of s within max characters (its first max-1 + "…"; max 0 = just "…").
pub fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max.saturating_sub(1)).collect::<String>() + "…"
    }
}

/// Keeps the end of s (a path's file name) within max characters ("…" + its last max-1; max 0 = just "…").
pub fn keep_end(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        s.to_string()
    } else {
        format!("…{}", chars[chars.len() - max.saturating_sub(1)..].iter().collect::<String>())
    }
}

/// A path's file name as text, "" without one.
pub fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// "~/Documents/Videos" -> "Documentos/Videos" (Finder's name for Documents in the current language; Windows:
/// "Documentos\\Videos", and a folder elsewhere in the home without "~\\").
pub fn path(p: &Path) -> String {
    path_from(p, crate::paths::home(), crate::paths::WINDOWS)
}

fn path_from(p: &Path, home: &Path, windows: bool) -> String {
    let docs = home.join("Documents");
    if let Ok(rest) = p.strip_prefix(&docs) {
        let separator = if windows { '\\' } else { '/' };
        return format!("{}{separator}{}", t("Documentos"), rest.to_string_lossy());
    }
    if let Ok(rest) = p.strip_prefix(home) {
        return if windows { rest.to_string_lossy().into_owned() } else { format!("~/{}", rest.to_string_lossy()) };
    }
    p.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(bytes(12_582_912.0), "12.0 MB");
        assert_eq!(bytes(2048.0), "2 KB");
        assert_eq!(bytes(3.5 * 1024.0 * 1024.0 * 1024.0), "3.50 GB");
        assert_eq!(shorten("abcdef", 4), "abc…");
        assert_eq!(keep_end("/a/b/video.mp4", 8), "…deo.mp4");
        assert_eq!(keep_end("video.mp4", 9), "video.mp4");
        let home = Path::new("/Users/me");
        assert_eq!(path_from(Path::new("/Users/me/Documents/Videos"), home, false), "Documentos/Videos");
        assert_eq!(path_from(Path::new("/Users/me/Movies"), home, false), "~/Movies");
        assert_eq!(path_from(Path::new("/Volumes/X"), home, false), "/Volumes/X");
        assert_eq!(path_from(Path::new("/Users/me/Documents/Videos"), home, true), "Documentos\\Videos");
        assert_eq!(path_from(Path::new("/Users/me/Movies"), home, true), "Movies");
        assert_eq!((shorten("abc", 0), keep_end("abc", 0)), ("…".to_string(), "…".to_string()));
        assert_eq!((shorten("abc", 1), keep_end("abc", 1)), ("…".to_string(), "…".to_string()));
        // ported from FormatTest
        assert_eq!(shorten("corto", 10), "corto");
        assert_eq!(shorten("un título larguísimo", 10), "un título…");
        assert_eq!(file_name(Path::new("a").join("b c.mp4").as_path()), "b c.mp4");
        assert_eq!(file_name(Path::new("")), "");
        let yt = Link::new(Site::YOUTUBE, "yt:abc".into(), "https://www.youtube.com/watch?v=abc".into());
        let other = Link::new(Site::OTHER, "ytdl:Vimeo:123".into(), "https://vimeo.com/123".into());
        assert_eq!(label(&yt), "YouTube");
        assert_eq!(label(&other), "Vimeo");
        assert_eq!(folder_name(Site::OTHER), "Otros sitios");
        assert_eq!(folder_name(Site::EMBED), "Video embebido");
    }
}
