//! A failure's reason (the library's constant, or the tool's own words) in the user's words, as a `Message` worded
//! where shown.

use crate::job;
use crate::message::Message;
use crate::names;
use instatray_engine::fetch;
use instatray_engine::Link;

/// The library's reason for a failure, in the user's words; a reason of the tool's own (a passing failure: the
/// network, a server error…) as it said it.
pub fn reason_message(reason: &str, link: &Link) -> Message {
    if let Some(tool) = reason.strip_suffix(fetch::NOT_INSTALLED) {
        return Message::new(job::TOOL_MISSING).arg(tool);
    }
    match reason {
        fetch::NO_VIDEO_IN_POST => Message::new("Ese post no tiene video ni animación (solo imágenes)"),
        fetch::PIXIV_LOGIN => Message::new(job::PIXIV_CONNECT),
        fetch::LOGIN_NEEDED => {
            // the site's own name as a message: worded in the language shown
            let site = || Message::new(names::folder_name(link.site));
            let m = Message::new(job::COOKIES_NEEDED);
            let m = match link.library_name() {
                Some(extractor) => m.arg(extractor),
                None => m.nested(site()),
            };
            if link.site.is_catch_all() {
                m.arg(names::cookie_source(link))
            } else {
                m.nested(site())
            }
        }
        fetch::ANTI_BOT => Message::new("El sitio bloquea las descargas automáticas (Cloudflare)"),
        fetch::JS_SOLVER => Message::new(job::YOUTUBE_PART_MISSING),
        // the server refuses anything but its own player: no workaround, the user can still open the page
        fetch::PAGE_ONLY => {
            Message::new("El sitio no deja bajar este video fuera de su página (403): usa «Abrir página»")
        }
        fetch::NO_VIDEO_ON_PAGE => Message::new("No se encontró ningún video en la página"),
        fetch::NOT_FOUND => Message::new("No existe, se borró o es privado"),
        fetch::LIVE => Message::new("Es una transmisión en vivo: no se graba"),
        fetch::NO_VIDEO => Message::new("Ese post no tiene video"),
        fetch::DISK_FULL => Message::new(job::DISK_FULL),
        fetch::TIMED_OUT => Message::new("Tardó más de lo permitido y se detuvo"),
        other => Message::new(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use instatray_engine::Site;

    fn link(id: &str) -> Link {
        Link::new(Site::YOUTUBE, format!("yt:{id}"), format!("https://www.youtube.com/watch?v={id}"))
    }

    #[test]
    fn reasons_in_the_users_words() {
        let l = link("x");
        let said = |r: &str, l: &Link| reason_message(r, l).text_in(false);
        assert_eq!(said(fetch::NOT_FOUND, &l), "No existe, se borró o es privado");
        assert_eq!(said(fetch::LIVE, &l), "Es una transmisión en vivo: no se graba");
        assert_eq!(said(fetch::LOGIN_NEEDED, &l), "YouTube pide sesión: exporta cookies nuevas de YouTube a Descargas");
        assert_eq!(said("something else", &l), "something else");
        assert_eq!(
            said(&format!("gallery-dl{}", fetch::NOT_INSTALLED), &l),
            "Falta gallery-dl: pulsa «Instalar o actualizar» en Ajustes y reintenta"
        );
        assert_eq!(reason_message(fetch::TIMED_OUT, &l).text_in(true), "It took longer than allowed and was stopped");
        let vimeo = Link::new(Site::OTHER, "ytdl:Vimeo:1".into(), "https://vimeo.com/1".into());
        assert_eq!(
            said(fetch::LOGIN_NEEDED, &vimeo),
            "Vimeo pide sesión: exporta cookies nuevas de vimeo.com a Descargas"
        );
        for r in [
            fetch::NO_VIDEO_IN_POST,
            fetch::PIXIV_LOGIN,
            fetch::ANTI_BOT,
            fetch::JS_SOLVER,
            fetch::PAGE_ONLY,
            fetch::NO_VIDEO_ON_PAGE,
            fetch::NO_VIDEO,
            fetch::DISK_FULL,
            fetch::TIMED_OUT,
        ] {
            assert_ne!(reason_message(r, &l).text_in(false), r, "{r} has words of its own");
        }
    }
}
