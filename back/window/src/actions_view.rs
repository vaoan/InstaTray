//! What Acciones says about a download (its pure half): the file line, the three qualities,
//! why "Volver a bajar" is or isn't offered, and the sound's line. Tested; actions.rs only shows them.

use crate::words::{checking, height_text, quality_text};
use instatray_engine::Site;
use instatray_shared::lang::{self, t};
use instatray_shared::names;
use instatray_shared::replies::{AudioOutcome, AudioResult, Inspection};

/// Downloading again would give another quality.
pub fn differs(i: &Inspection) -> bool {
    if i.original || i.file_height <= 0 {
        return false;
    }
    if let Some(planned) = i.planned() {
        return planned != i.file_height;
    }
    i.setting.height() > 0 && i.file_height > i.setting.height() as i32
}

/// "Borrar y volver a bajar" is offered: the file is there and another download would differ.
pub fn can_redownload(i: &Inspection) -> bool {
    i.exists && differs(i)
}

/// The path line keeps its end (the file name) within the window's width.
const PATH_CHARS: usize = 64;
/// The most of the sound file's name its line shows.
const SOUND_NAME_CHARS: usize = 40;

/// The Archivo card: its title, the path under it (its tooltip is the whole path), and whether it reads as gone.
pub struct FileView {
    pub state: String,
    pub path: String,
    pub tip: String,
    pub gone: bool,
}

/// i None: nothing known yet.
pub fn file_view(i: Option<&Inspection>, finished: bool) -> FileView {
    let mut v = FileView { state: String::new(), path: String::new(), tip: String::new(), gone: false };
    match i {
        None => v.state = checking(),
        Some(Inspection { file: None, .. }) => {
            v.state = if finished { t("No dejó ningún archivo") } else { t("Todavía no se ha bajado") };
        }
        Some(Inspection { file: Some(f), exists, .. }) => {
            v.state = if *exists { t("Está en la carpeta donde se bajó") } else { t("Ya no está en esa ruta") };
            v.tip = f.to_string_lossy().into_owned();
            v.path = names::keep_end(&v.tip, PATH_CHARS);
            v.gone = !exists;
        }
    }
    v
}

/// The Calidad card: of the file, in Ajustes (+ its help) and if downloaded today.
pub struct QualityView {
    pub file: String,
    pub setting: String,
    pub setting_help: String,
    pub planned: String,
}

pub fn quality_view(i: Option<&Inspection>, site: Site) -> QualityView {
    let Some(i) = i else {
        return QualityView {
            file: "…".into(), setting: "…".into(), setting_help: String::new(), planned: "…".into()
        };
    };
    let file = if i.exists { height_text(i.file_height) } else { "—".into() };
    if i.original {
        return QualityView {
            file,
            setting: t("Original"),
            setting_help: t("Esta red siempre baja el archivo original."),
            planned: t("Original"),
        };
    }
    QualityView {
        file,
        setting: quality_text(i.setting),
        setting_help: if i.own_setting {
            lang::f("La propia de %s.", &[&names::display(site)])
        } else {
            t("La general (esta red no tiene una propia).")
        },
        planned: if i.asking() { checking() } else { height_text(i.planned_height) },
    }
}

/// Why "Volver a bajar" is or isn't offered.
pub fn redownload_reason(i: Option<&Inspection>, finished: bool) -> String {
    if !finished {
        return t("Todavía no ha terminado de bajar.");
    }
    let Some(i) = i else { return checking() };
    if i.original {
        return t("Esta red siempre baja el archivo original.");
    }
    if !i.exists {
        return t("El archivo ya no está: usa Reintentar en su fila.");
    }
    if i.file_height <= 0 {
        return t("No se pudo leer la calidad del archivo.");
    }
    if differs(i) {
        let target = i.planned().map_or_else(|| quality_text(i.setting), height_text);
        return lang::f("Borra el archivo (%s) y lo baja en %s.", &[&height_text(i.file_height), &target]);
    }
    if i.asking() {
        return t("Revisando qué ofrece el sitio…");
    }
    t("El archivo ya tiene la calidad de Ajustes.")
}

/// "Delete the file and download it again?" naming it (`file_name`); asked with No by default.
pub fn redownload_question(file_name: &str) -> crate::Question {
    crate::view::question(
        t("¿Borrar el archivo y volver a bajarlo?"),
        file_name,
        t("Se borra para siempre (no va a la Papelera) y se baja otra vez con la calidad de Ajustes."),
    )
}

/// The grey line under "Extraer sonido": what it does, then what it did.
pub fn sound_text(r: Option<&AudioResult>) -> String {
    let Some(r) = r else { return t("Guarda solo el sonido junto al video, con la calidad con que se bajó.") };
    let name = names::keep_end(&r.file.as_deref().map_or_else(String::new, names::file_name), SOUND_NAME_CHARS);
    match r.outcome {
        AudioOutcome::SAVED if r.encoder == "copy" => {
            lang::f("Guardado %s: %s tal como se bajó, sin recomprimir.", &[&name, &r.codec.to_uppercase()])
        }
        AudioOutcome::SAVED => {
            lang::f("Guardado %s: sin pérdida con %s, el más pequeño de %d.", &[&name, &r.encoder, &r.tried])
        }
        AudioOutcome::ALREADY_THERE => lang::f("Ya estaba en la carpeta: %s", &[&name]),
        AudioOutcome::NO_AUDIO => t("Este video no tiene sonido."),
        AudioOutcome::NO_FFMPEG => t("Falta ffmpeg: pulsa «Instalar o actualizar» en Ajustes."),
        AudioOutcome::NO_FILE => t("El archivo ya no está."),
        AudioOutcome::FAILED => t("No se pudo extraer el sonido."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use instatray_engine::Quality;
    use std::path::{Path, PathBuf};

    fn ins(exists: bool, file_height: i32, setting: Quality, planned: i32, original: bool) -> Inspection {
        Inspection {
            file: Some(PathBuf::from("/Users/me/Documents/Videos/a.mp4")),
            exists,
            file_height,
            setting,
            own_setting: true,
            planned_height: planned,
            original,
        }
    }

    /// `JobViewTest`'s "inspect…" cases: when "Borrar y volver a bajar" is offered.
    #[test]
    fn can_redownload_rule() {
        let (q720, best) = (Quality::P720, Quality::BEST);
        assert!(can_redownload(&ins(true, 1080, q720, 720, false)), "inspectPlannedDiffers");
        assert!(!differs(&ins(true, 720, q720, 720, false)), "inspectSame");
        assert!(!can_redownload(&ins(false, 1080, q720, 720, false)), "inspectGone");
        assert!(!differs(&ins(true, 1080, q720, 720, true)), "inspectOriginal");
        assert!(!differs(&ins(true, 0, q720, 720, false)), "inspectUnknownFile");
        assert!(differs(&ins(true, 1080, q720, -1, false)), "inspectAboveCapWhileAsking");
        assert!(!differs(&ins(true, 720, best, -1, false)), "inspectBestWhileAsking");
        assert!(differs(&ins(true, 480, best, 1080, false)), "inspectBestPlannedHigher");
    }

    #[test]
    fn file_and_reasons() {
        let _l = crate::LANG.lock().unwrap();
        crate::look::set_english(false);
        assert_eq!(file_view(None, true).state, "Revisando…");
        let none = Inspection { file: None, ..ins(false, 0, Quality::P720, 0, false) };
        assert_eq!(file_view(Some(&none), true).state, "No dejó ningún archivo");
        assert_eq!(file_view(Some(&none), false).state, "Todavía no se ha bajado");
        let gone = file_view(Some(&ins(false, 1080, Quality::P720, 720, false)), true);
        assert!(gone.gone && gone.state == "Ya no está en esa ruta" && gone.path == gone.tip);
        let long = Inspection {
            file: Some(PathBuf::from(format!("/x/{}.mp4", "a".repeat(80)))),
            ..ins(true, 1080, Quality::P720, 720, false)
        };
        let v = file_view(Some(&long), true);
        assert!(
            !v.gone
                && v.path.chars().count() == PATH_CHARS
                && v.path.starts_with('…')
                && Path::new(&v.path).extension().is_some_and(|e| e == "mp4")
        );

        assert_eq!(redownload_reason(None, false), "Todavía no ha terminado de bajar.");
        assert_eq!(redownload_reason(None, true), "Revisando…");
        assert_eq!(
            redownload_reason(Some(&ins(true, 1080, Quality::P720, 720, true)), true),
            "Esta red siempre baja el archivo original."
        );
        assert_eq!(
            redownload_reason(Some(&ins(false, 1080, Quality::P720, 720, false)), true),
            "El archivo ya no está: usa Reintentar en su fila."
        );
        assert_eq!(
            redownload_reason(Some(&ins(true, 0, Quality::P720, 720, false)), true),
            "No se pudo leer la calidad del archivo."
        );
        assert_eq!(
            redownload_reason(Some(&ins(true, 1080, Quality::P720, 720, false)), true),
            "Borra el archivo (1080p) y lo baja en 720p."
        );
        assert_eq!(
            redownload_reason(Some(&ins(true, 1080, Quality::P720, -1, false)), true),
            "Borra el archivo (1080p) y lo baja en 720p."
        );
        assert_eq!(
            redownload_reason(Some(&ins(true, 720, Quality::P1080, -1, false)), true),
            "Revisando qué ofrece el sitio…"
        );
        assert_eq!(
            redownload_reason(Some(&ins(true, 720, Quality::P1080, 720, false)), true),
            "El archivo ya tiene la calidad de Ajustes."
        );
    }

    #[test]
    fn qualities() {
        let _l = crate::LANG.lock().unwrap();
        crate::look::set_english(false);
        let q = quality_view(None, Site::TWITCH);
        assert_eq!((q.file.as_str(), q.setting.as_str(), q.planned.as_str()), ("…", "…", "…"));
        let q = quality_view(Some(&ins(true, 1080, Quality::P720, 720, false)), Site::TWITCH);
        assert_eq!((q.file.as_str(), q.setting.as_str(), q.planned.as_str()), ("1080p", "720p", "720p"));
        assert_eq!(q.setting_help, "La propia de Twitch.");
        let general = Inspection { own_setting: false, ..ins(false, 0, Quality::BEST, -1, false) };
        let q = quality_view(Some(&general), Site::TWITCH);
        assert_eq!((q.file.as_str(), q.setting.as_str(), q.planned.as_str()), ("—", "Máxima", "Revisando…"));
        assert_eq!(q.setting_help, "La general (esta red no tiene una propia).");
        let q = quality_view(Some(&ins(true, 0, Quality::P720, 0, true)), Site::PIXIV);
        assert_eq!(
            (q.file.as_str(), q.setting.as_str(), q.planned.as_str()),
            ("No se pudo leer", "Original", "Original")
        );
    }

    #[test]
    fn sound() {
        let _l = crate::LANG.lock().unwrap();
        crate::look::set_english(false);
        assert!(sound_text(None).starts_with("Guarda solo el sonido"));
        let saved = |encoder: &str, tried| AudioResult {
            outcome: AudioOutcome::SAVED,
            file: Some(PathBuf::from("/v/clip.m4a")),
            codec: "aac".into(),
            encoder: encoder.into(),
            tried,
        };
        assert_eq!(sound_text(Some(&saved("copy", 1))), "Guardado clip.m4a: AAC tal como se bajó, sin recomprimir.");
        assert_eq!(
            sound_text(Some(&saved("FLAC", 4))),
            "Guardado clip.m4a: sin pérdida con FLAC, el más pequeño de 4."
        );
        let there = AudioResult { outcome: AudioOutcome::ALREADY_THERE, ..saved("copy", 1) };
        assert_eq!(sound_text(Some(&there)), "Ya estaba en la carpeta: clip.m4a");
        assert_eq!(sound_text(Some(&AudioResult::of(AudioOutcome::NO_AUDIO))), "Este video no tiene sonido.");
        assert_eq!(sound_text(Some(&AudioResult::of(AudioOutcome::FAILED))), "No se pudo extraer el sonido.");
        assert_eq!(names::keep_end(&format!("{}.opus", "b".repeat(50)), 40).chars().count(), 40);
    }
}
