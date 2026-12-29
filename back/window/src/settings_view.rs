//! What Ajustes says (its pure half): the menus' options and texts, the cookie rows' lines, the login entry's help,
//! the leftovers' question and the tools' line. Tested; settings.rs only shows them.

use crate::words::quality_text;
use crate::GlyphKind;
use instatray_engine::{Quality, Site};
use instatray_shared::lang::{self, t};
use instatray_shared::prefs::{self, Appearance, Prefs, Thumbnails};
use instatray_shared::replies::{AutostartState as State, AutostartStatus as Status};
use instatray_shared::replies::{CookieRow, Freed, Residue};
use instatray_shared::{job, names};

/// The most of a cookie file's name its row shows.
const COOKIE_NAME_CHARS: usize = 44;
/// The most of another copy's path the login entry's help shows (its end: the app's name).
const OTHER_COPY_CHARS: usize = 52;

/// "Si falla, reintentar": how many times.
/// Ajustes → Reintentos' menu: 0 up to the most the back allows.
pub fn retries() -> Vec<u32> {
    (0..=prefs::RETRIES_CAP).collect()
}
/// "Espera entre reintentos", in seconds.
pub const DELAYS: [u32; 4] = [10, 30, 60, 300];

/// The sites Calidad has a menu for: yt-dlp's (gallery-dl takes the original file).
pub fn quality_sites() -> Vec<Site> {
    Site::values().iter().copied().filter(|s| !job::keeps_originals(*s)).collect()
}

/// "Documentos/Videos" (+ "/<red social>" with subfolders): the Carpeta line and the downloads window's footer.
pub fn videos_folder_label(prefs: &Prefs) -> String {
    let sub = if prefs.subfolders() { format!("/{}", t("<red social>")) } else { String::new() };
    names::path(&prefs.videos_dir()) + &sub
}

pub fn retries_text(n: u32) -> String {
    if n == 1 {
        t("1 vez")
    } else {
        lang::f("%d veces", &[&n])
    }
}

pub fn delay_text(sec: u32) -> String {
    if sec < 60 {
        format!("{sec} s")
    } else {
        format!("{} min", sec / 60)
    }
}

pub fn appearance_text(a: Appearance) -> String {
    match a {
        Appearance::System => t("Sistema"),
        Appearance::Light => t("Claro"),
        Appearance::Dark => t("Oscuro"),
    }
}

pub fn thumbnails_text(th: Thumbnails) -> String {
    match th {
        Thumbnails::Off => t("Solo el sitio"),
        Thumbnails::On => t("Miniatura"),
        Thumbnails::Both => t("Sitio y miniatura"),
    }
}

/// The two language names stay as their own speakers write them.
pub fn language_text(c: lang::Choice) -> String {
    match c {
        lang::Choice::System => t("Sistema"),
        lang::Choice::Es => "Español".into(),
        lang::Choice::En => "English".into(),
    }
}

/// A site's menu in Calidad: None first ("Predeterminada (…)" naming the general cap), then every cap.
pub fn site_picks() -> Vec<Option<Quality>> {
    std::iter::once(None).chain(Quality::values().iter().copied().map(Some)).collect()
}

pub fn site_pick_text(pick: Option<Quality>, general: Quality) -> String {
    match pick {
        None => lang::f("Predeterminada (%s)", &[&quality_text(general)]),
        Some(q) => quality_text(q),
    }
}

/// What "Limpiar residuos" deleted.
pub fn freed_text(f: Freed) -> String {
    let size = names::bytes(f.bytes as f64);
    if f.count == 1 {
        lang::f("Se borró 1 archivo (%s).", &[&size])
    } else {
        lang::f("Se borraron %d archivos (%s).", &[&f.count, &size])
    }
}

/// General → Cookies: "Cookies: Instagram, YouTube" (the sites with a file, picked or in Downloads).
pub fn cookies_summary(rows: &[CookieRow]) -> String {
    let with: Vec<String> = rows.iter().filter(|r| r.file.is_some()).map(|r| names::display(r.site)).collect();
    if with.is_empty() {
        t("Cookies: ninguna en Descargas")
    } else {
        lang::f("Cookies: %s", &[&with.join(", ")])
    }
}

/// The grey line under a site in Cookies: off, the file picked, the one found in Downloads, or none.
pub fn cookie_file_text(row: &CookieRow) -> String {
    if !row.on {
        return t("Apagada: sus enlaces copiados no se bajan");
    }
    let Some(file) = &row.file else { return t("Sin cookies") };
    let name = names::shorten(&names::file_name(file), COOKIE_NAME_CHARS);
    if row.chosen {
        name
    } else {
        lang::f("En Descargas: %s", &[&name])
    }
}

/// "Abrir al iniciar sesión": the switch, its help line and the help's tooltip. The switch is on whenever the
/// system opens InstaTray at login, also another copy: the help then names that copy, and a click makes it this one.
pub fn autostart_view(s: &Status) -> (bool, String, String) {
    let on = matches!(s.state, State::ON | State::OTHER);
    let other = names::keep_end(&s.other, OTHER_COPY_CHARS);
    let help = match s.state {
        State::OTHER => lang::f("Ahora abre otra copia: %s. Pulsa para que abra esta.", &[&other]),
        State::UNAVAILABLE => t("Solo con la app instalada."),
        _ => t("InstaTray se abre sola cuando inicias sesión."),
    };
    let tip = if s.state == State::OTHER { s.other.clone() } else { String::new() };
    (on, help, tip)
}

/// What a click on the switch asks for: OFF → on; OTHER → on, for this copy; ON → off. None: nothing to do.
pub fn autostart_click(s: &Status) -> Option<bool> {
    match s.state {
        State::UNAVAILABLE => None,
        st => Some(st != State::ON),
    }
}

/// What "Limpiar residuos" does, until it is used.
pub fn clean_help() -> String {
    t("Descargas a medias, pedazos sueltos y copias temporales de cookies.")
}

/// Appended to every answer when the videos folder could not be searched.
pub fn unreadable_note(r: &Residue) -> String {
    if r.folder_unreadable {
        format!(" {}", t("(La carpeta de videos no se revisó: es una carpeta general o macOS no dejó.)"))
    } else {
        String::new()
    }
}

/// None when there is nothing to delete; else the question (asked with No by default).
pub fn residue_question(r: &Residue) -> Option<crate::Question> {
    let size = names::bytes(r.bytes as f64);
    let (headline, detail) = match r.files.len() {
        0 => return None,
        1 => (
            t("¿Borrar 1 archivo de residuos?"),
            lang::f("Ocupa %s. Se borra para siempre (no va a la Papelera).", &[&size]),
        ),
        n => (
            lang::f("¿Borrar %d archivos de residuos?", &[&n]),
            lang::f("Ocupan %s. Se borran para siempre (no van a la Papelera).", &[&size]),
        ),
    };
    Some(crate::view::question(headline, "", detail))
}

/// Requisitos' grey line: what "Instalar o actualizar" does on this system.
pub fn tools_help(windows: bool) -> String {
    if windows {
        t("Instala lo que falte con winget y actualiza yt-dlp, gallery-dl, ffmpeg y deno.")
    } else {
        t("Instala lo que falte con Homebrew y actualiza yt-dlp, gallery-dl, ffmpeg y deno.")
    }
}

/// Requisitos' title and its mark (✓ drawn: not every system font has it).
pub fn tools_text(missing: &[String]) -> (GlyphKind, String) {
    if missing.is_empty() {
        (GlyphKind::Check, t("Todo instalado"))
    } else {
        (GlyphKind::None, lang::f("Falta: %s", &[&missing.join(", ")]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use instatray_shared::prefs::Props;
    use std::path::{Path, PathBuf};

    #[test]
    fn folder_label_and_quality_sites() {
        let _l = crate::LANG.lock().unwrap();
        crate::look::set_english(false);
        let p = Prefs::memory(Props::new());
        p.set_videos_dir(Path::new("/Volumes/X/Videos"));
        assert_eq!(videos_folder_label(&p), "/Volumes/X/Videos");
        p.set_subfolders(true);
        assert_eq!(videos_folder_label(&p), "/Volumes/X/Videos/<red social>");
        let sites = quality_sites();
        assert!(sites.contains(&Site::YOUTUBE) && !sites.contains(&Site::PIXIV));
    }

    fn row(file: Option<&str>, chosen: bool, on: bool) -> CookieRow {
        CookieRow { site: Site::YOUTUBE, file: file.map(PathBuf::from), chosen, on }
    }

    #[test]
    fn texts() {
        let _l = crate::LANG.lock().unwrap();
        crate::look::set_english(false);
        assert_eq!(retries().into_iter().map(retries_text).collect::<Vec<_>>()[..3], ["0 veces", "1 vez", "2 veces"]);
        assert_eq!(DELAYS.map(delay_text), ["10 s", "30 s", "1 min", "5 min"]);
        assert_eq!(site_picks().len(), Quality::values().len() + 1);
        assert_eq!(site_pick_text(None, Quality::P1080), "Predeterminada (1080p)");
        assert_eq!(site_pick_text(Some(Quality::P720), Quality::P1080), "720p");
        assert_eq!(appearance_text(Appearance::Dark), "Oscuro");
        assert_eq!(thumbnails_text(Thumbnails::Both), "Sitio y miniatura");
        assert_eq!(lang::Choice::VALUES.map(language_text), ["Sistema", "Español", "English"]);
        assert_eq!(tools_text(&[]), (GlyphKind::Check, "Todo instalado".to_string()));
        assert_eq!(tools_text(&["ffmpeg".into(), "deno".into()]), (GlyphKind::None, "Falta: ffmpeg, deno".to_string()));
        assert!(tools_help(true).contains("winget") && tools_help(false).contains("Homebrew"));
        crate::look::set_english(true);
        assert_eq!(retries_text(3), "3 times");
        assert_eq!(site_pick_text(None, Quality::BEST), "Default (Best)");
        assert_eq!(lang::Choice::VALUES.map(language_text), ["System", "Español", "English"]);
        crate::look::set_english(false);
    }

    #[test]
    fn cookie_lines() {
        let _l = crate::LANG.lock().unwrap();
        crate::look::set_english(false);
        assert_eq!(
            cookie_file_text(&row(Some("/tmp/www.instagram.com_cookies.txt"), false, true)),
            "En Descargas: www.instagram.com_cookies.txt"
        );
        assert_eq!(cookie_file_text(&row(Some("/tmp/youtube.txt"), true, true)), "youtube.txt");
        assert_eq!(cookie_file_text(&row(None, false, true)), "Sin cookies");
        assert_eq!(
            cookie_file_text(&row(Some("/tmp/youtube.txt"), true, false)),
            "Apagada: sus enlaces copiados no se bajan"
        );
        let long = format!("/tmp/{}.txt", "a".repeat(60));
        let text = cookie_file_text(&row(Some(&long), true, true));
        assert_eq!(text.chars().count(), 44);
        assert!(text.ends_with('…'));
    }

    #[test]
    fn login_entry() {
        let _l = crate::LANG.lock().unwrap();
        crate::look::set_english(false);
        let st = |state, other: &str| Status { state, other: other.into() };
        let (on, help, tip) = autostart_view(&st(State::ON, ""));
        assert!(on && help == "InstaTray se abre sola cuando inicias sesión." && tip.is_empty());
        assert!(!autostart_view(&st(State::OFF, "")).0);
        let other = format!("/Applications/{}/InstaTray.app", "x".repeat(60));
        let (on, help, tip) = autostart_view(&st(State::OTHER, &other));
        assert!(on && tip == other);
        assert!(help.starts_with("Ahora abre otra copia: …") && help.contains("x/InstaTray.app. Pulsa"), "{help}");
        let (on, help, _) = autostart_view(&st(State::UNAVAILABLE, ""));
        assert!(!on && help == "Solo con la app instalada.");
        assert_eq!(autostart_click(&st(State::OFF, "")), Some(true));
        assert_eq!(autostart_click(&st(State::OTHER, "x")), Some(true));
        assert_eq!(autostart_click(&st(State::ON, "")), Some(false));
        assert_eq!(autostart_click(&st(State::UNAVAILABLE, "")), None);
    }

    #[test]
    fn leftovers() {
        let _l = crate::LANG.lock().unwrap();
        crate::look::set_english(false);
        let none = Residue::default();
        assert_eq!(residue_question(&none), None);
        assert_eq!(unreadable_note(&none), "");
        let one = Residue { files: vec!["/tmp/a.part".into()], bytes: 2 * 1024 * 1024, folder_unreadable: true };
        let q = residue_question(&one).unwrap();
        assert_eq!(
            (q.headline.as_str(), q.detail.as_str()),
            ("¿Borrar 1 archivo de residuos?", "Ocupa 2.0 MB. Se borra para siempre (no va a la Papelera).")
        );
        assert!(unreadable_note(&one).starts_with(" (La carpeta de videos no se revisó"));
        let two =
            Residue { files: vec!["/tmp/a.part".into(), "/tmp/b.ytdl".into()], bytes: 3 * 1024, ..Residue::default() };
        let q = residue_question(&two).unwrap();
        assert_eq!(
            (q.headline.as_str(), q.detail.as_str()),
            ("¿Borrar 2 archivos de residuos?", "Ocupan 3 KB. Se borran para siempre (no van a la Papelera).")
        );
    }
}
