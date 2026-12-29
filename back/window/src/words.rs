//! Texts only the window says that are built from the back's data: ordinals ("1.º" / "1st", the queue position),
//! the quality names Ajustes and Acciones share, and the tool output of Detalles, whose `FOUND` lines and InstaTray's own notes (`wire::note`) are worded here, in
//! the language of the moment.

use instatray_engine::Quality;
use instatray_shared::lang::{self, t};
use instatray_shared::names;
use instatray_shared::wire;

/// "1.º" / "1st".
pub fn ordinal(n: i64) -> String {
    ordinal_in(n, lang::is_english())
}

/// `ordinal()` in a given language.
fn ordinal_in(n: i64, english: bool) -> String {
    if !english {
        return format!("{n}.º");
    }
    let (m100, m10) = (n % 100, n % 10);
    let suffix = if (11..=13).contains(&m100) {
        "th"
    } else {
        match m10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        }
    };
    format!("{n}{suffix}")
}

/// "Máxima", "1080p", "2160p (4K)": a quality cap as Ajustes and Acciones name it.
pub fn quality_text(q: Quality) -> String {
    match q {
        Quality::BEST => t("Máxima"),
        Quality::P2160 => "2160p (4K)".into(),
        _ => q.label(),
    }
}

/// A video's height ("1080p"), or that it could not be read.
pub fn height_text(h: i32) -> String {
    if h > 0 {
        format!("{h}p")
    } else {
        t("No se pudo leer")
    }
}

/// "Revisando…": what Ajustes and Acciones say while the back is still asked.
pub fn checking() -> String {
    t("Revisando…")
}

/// A row's tool output as Detalles shows it: the tool's lines as they are, `FOUND` lines and InstaTray's notes
/// worded.
pub fn output_text(raw: &str) -> String {
    raw.split('\n')
        .map(|line| {
            if let Some(m) = wire::read_note(line) {
                format!("{}{}", wire::NOTE_PREFIX, m.text())
            } else if let Some(f) = line.strip_prefix(wire::FOUND_PREFIX) {
                found(f)
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// "Generic · hls-1080 · `m3u8_native` · 1920x1080 · 734003200 · https://…" (the engine's FOUND line) → a readable
/// line.
pub fn found(raw: &str) -> String {
    let f: Vec<&str> = raw.splitn(6, " · ").collect();
    if f.len() < 6 {
        return lang::f("Encontrado: %s", &[&raw]);
    }
    let size = if f[4] == "NA" { t("tamaño desconocido") } else { names::bytes(f[4].parse().unwrap_or(0.0)) };
    let how = if f[2].starts_with("m3u8") {
        t("HLS (fragmentos .ts/.m4s)")
    } else if f[2].contains("dash") {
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
    use instatray_shared::message::Message;

    #[test]
    fn quality_names() {
        let _l = crate::LANG.lock().unwrap();
        crate::look::set_english(false);
        assert_eq!(quality_text(Quality::BEST), "Máxima");
        assert_eq!(quality_text(Quality::P2160), "2160p (4K)");
        assert_eq!(quality_text(Quality::P720), "720p");
        assert_eq!((height_text(1080), height_text(0)), ("1080p".to_string(), "No se pudo leer".to_string()));
    }

    #[test]
    fn ordinals_in_both_languages() {
        assert_eq!(ordinal_in(1, false), "1.º");
        let en: Vec<String> =
            [1, 2, 3, 4, 11, 12, 13, 21, 22, 23, 101, 111].iter().map(|&n| ordinal_in(n, true)).collect();
        assert_eq!(en, ["1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "23rd", "101st", "111th"]);
    }

    #[test]
    fn found_lines() {
        let _l = crate::LANG.lock().unwrap();
        crate::look::set_english(false);
        assert!(found("Generic · hls-1080 · m3u8_native · 1920x1080 · NA · https://x").contains("HLS"));
        assert_eq!(
            found("Generic · hls-1080 · m3u8_native · 1920x1080 · 734003200 · https://cdn.example/v.m3u8"),
            "Encontrado por Generic: formato hls-1080, HLS (fragmentos .ts/.m4s), 1920x1080, 700.0 MB\n  origen: https://cdn.example/v.m3u8"
        );
        assert!(found("Generic · mp4 · https · NA · NA · https://x/v.mp4")
            .contains("archivo directo por HTTP, resolución desconocida, tamaño desconocido"));
        assert_eq!(found("algo raro"), "Encontrado: algo raro");
    }

    #[test]
    fn output_is_worded_in_the_language_of_the_moment() {
        let _l = crate::LANG.lock().unwrap();
        let raw = [
            "[download] 45%".to_string(),
            wire::note(&Message::new("reintento automático %d/%d en %d s").arg(1).arg(2).arg(30)),
            format!("{}odd", wire::FOUND_PREFIX),
        ]
        .join("\n");
        crate::look::set_english(false);
        assert_eq!(output_text(&raw), "[download] 45%\n[InstaTray] reintento automático 1/2 en 30 s\nEncontrado: odd");
        crate::look::set_english(true);
        assert_eq!(output_text(&raw), "[download] 45%\n[InstaTray] automatic retry 1/2 in 30 s\nFound: odd");
        crate::look::set_english(false);
    }
}
