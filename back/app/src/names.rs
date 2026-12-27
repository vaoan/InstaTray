//! How sites are called on screen and on disk, and small texts built from numbers and paths. (Port of
//! SiteNames.java and Format.java.) The library's labels are English/tool words; these are the app's.

use crate::lang::{self, t};
use instatray_engine::{links, Link, Site};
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

/// "YouTube dQw4w9WgXcQ": a download in status lines and notifications.
pub fn job_name(link: &Link) -> String {
    format!("{} {}", label(link), links::short_key(&link.key))
}

/// Where the user should export cookies from, as shown in messages.
pub fn cookie_source(link: &Link) -> String {
    if link.site.is_catch_all() {
        links::base_domain(&links::host(&link.url))
    } else {
        display(link.site)
    }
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

pub fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max - 1).collect::<String>() + "…"
    }
}

/// A path's file name as text, "" without one.
pub fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Keeps the end of s (a path's file name) within max characters ("…" + its last max-1).
pub fn keep_end(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        s.to_string()
    } else {
        format!("…{}", chars[chars.len() - (max - 1)..].iter().collect::<String>())
    }
}

/// "~/Documents/Videos" -> "Documentos/Videos" (Finder's name for Documents in the current language).
pub fn path(p: &Path) -> String {
    path_from(p, crate::platform::home(), crate::platform::WINDOWS)
}

pub fn path_from(p: &Path, home: &Path, windows: bool) -> String {
    let docs = home.join("Documents");
    if let Ok(rest) = p.strip_prefix(&docs) {
        return format!("{}/{}", t("Documentos"), rest.to_string_lossy());
    }
    if let Ok(rest) = p.strip_prefix(home) {
        return if windows { rest.to_string_lossy().into_owned() } else { format!("~/{}", rest.to_string_lossy()) };
    }
    p.to_string_lossy().into_owned()
}

/// "Generic · hls-1080 · `m3u8_native` · 1920x1080 · 734003200 · https://…" → readable line for "Detalles".
pub fn found(raw: &str) -> String {
    let f: Vec<&str> = raw.splitn(6, " · ").collect();
    if f.len() < 6 {
        return lang::f("Encontrado: %s", &[&raw]);
    }
    let size = if f[4] == "NA" { t("tamaño desconocido") } else { bytes(f[4].parse().unwrap_or(0.0)) };
    let how = if f[2].starts_with("m3u8") {
        t("HLS (fragmentos .ts/.m4s)")
    } else if f[2].starts_with("http_dash") || f[2].contains("dash") {
        t("DASH (fragmentos)")
    } else if f[2].starts_with("http") {
        t("archivo directo por HTTP")
    } else {
        f[2].to_string()
    };
    let res = if f[3] == "NA" { t("resolución desconocida") } else { f[3].to_string() };
    lang::f("Encontrado por %s: formato %s, %s, %s, %s\n  origen: %s", &[&f[0], &f[1], &how, &res, &size, &f[5]])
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
        let home = Path::new("/Users/me");
        assert_eq!(path_from(Path::new("/Users/me/Documents/Videos"), home, false), "Documentos/Videos");
        assert_eq!(path_from(Path::new("/Users/me/Movies"), home, false), "~/Movies");
        assert_eq!(path_from(Path::new("/Volumes/X"), home, false), "/Volumes/X");
        assert!(found("Generic · hls-1080 · m3u8_native · 1920x1080 · NA · https://x").contains("HLS"));
        assert!(found("odd").starts_with("Encontrado"));
        // ported from FormatTest
        assert_eq!(shorten("corto", 10), "corto");
        assert_eq!(shorten("un título larguísimo", 10), "un título…");
        assert_eq!(keep_end("/a/b/video.mp4", 8), "…deo.mp4");
        assert_eq!(keep_end("video.mp4", 9), "video.mp4");
        assert_eq!(file_name(Path::new("a").join("b c.mp4").as_path()), "b c.mp4");
        assert_eq!(file_name(Path::new("")), "");
        assert_eq!(
            found("Generic · hls-1080 · m3u8_native · 1920x1080 · 734003200 · https://cdn.example/v.m3u8"),
            "Encontrado por Generic: formato hls-1080, HLS (fragmentos .ts/.m4s), 1920x1080, 700.0 MB\n  origen: https://cdn.example/v.m3u8"
        );
        assert!(found("Generic · mp4 · https · NA · NA · https://x/v.mp4")
            .contains("archivo directo por HTTP, resolución desconocida, tamaño desconocido"));
        assert_eq!(found("algo raro"), "Encontrado: algo raro");
        let yt = Link::new(Site::YOUTUBE, "yt:abc".into(), "https://www.youtube.com/watch?v=abc".into());
        let other = Link::new(Site::OTHER, "ytdl:Vimeo:123".into(), "https://vimeo.com/123".into());
        assert_eq!(label(&yt), "YouTube");
        assert_eq!(label(&other), "Vimeo");
        assert_eq!(job_name(&yt), "YouTube abc");
        assert_eq!(cookie_source(&yt), "YouTube");
        assert_eq!(cookie_source(&other), "vimeo.com");
        assert_eq!(folder_name(Site::OTHER), "Otros sitios");
        assert_eq!(folder_name(Site::EMBED), "Video embebido");
    }
}
