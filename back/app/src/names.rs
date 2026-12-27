//! How the back words a download in its status lines, notifications and "Detalles": the shared crate's names.rs
//! (site names, paths, sizes; re-exported) plus what only the back says.

pub use instatray_shared::names::*;

use crate::lang::{self, t};
use instatray_engine::{links, Link};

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
    use instatray_engine::Site;

    #[test]
    fn back_texts() {
        assert!(found("Generic · hls-1080 · m3u8_native · 1920x1080 · NA · https://x").contains("HLS"));
        assert!(found("odd").starts_with("Encontrado"));
        assert_eq!(
            found("Generic · hls-1080 · m3u8_native · 1920x1080 · 734003200 · https://cdn.example/v.m3u8"),
            "Encontrado por Generic: formato hls-1080, HLS (fragmentos .ts/.m4s), 1920x1080, 700.0 MB\n  origen: https://cdn.example/v.m3u8"
        );
        assert!(found("Generic · mp4 · https · NA · NA · https://x/v.mp4")
            .contains("archivo directo por HTTP, resolución desconocida, tamaño desconocido"));
        assert_eq!(found("algo raro"), "Encontrado: algo raro");
        let yt = Link::new(Site::YOUTUBE, "yt:abc".into(), "https://www.youtube.com/watch?v=abc".into());
        let other = Link::new(Site::OTHER, "ytdl:Vimeo:123".into(), "https://vimeo.com/123".into());
        assert_eq!(job_name(&yt), "YouTube abc");
        assert_eq!(cookie_source(&yt), "YouTube");
        assert_eq!(cookie_source(&other), "vimeo.com");
    }
}
