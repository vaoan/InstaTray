//! Pixiv's one-time OAuth login: gallery-dl walks the user through it in a terminal and caches the token.

use super::{find_bin, tool_environment, ToolSetup, GALLERY_DL};
use crate::lang::t;
use crate::platform;
use crate::proc;
use std::sync::atomic::Ordering;
use std::sync::Arc;

impl ToolSetup {
    /// Opened by the first Pixiv download that fails for lack of a token (once per session).
    pub fn connect_pixiv(self: &Arc<Self>) {
        if self.pixiv_login_opened.swap(true, Ordering::SeqCst) {
            return;
        }
        let Some(gallery_dl) = find_bin(GALLERY_DL) else {
            self.notify(&t("gallery-dl todavía no está instalado; vuelve a intentarlo en un minuto"));
            let me = self.clone();
            std::thread::spawn(move || me.ensure_tools());
            return;
        };
        let login = [gallery_dl.as_str(), "oauth:pixiv"];
        let opened = if platform::WINDOWS {
            let title = t("InstaTray - conectar Pixiv");
            proc::start(&platform::console_command(&title, &login), &tool_environment())
        } else {
            // no quotes in this title's translations (see terminal_command)
            proc::start(&platform::terminal_command(&t("InstaTray: conectar Pixiv (solo una vez)"), &login), &[])
        };
        crate::log::write(format!(
            "{} a terminal for gallery-dl oauth:pixiv",
            if opened { "Opened" } else { "ERROR opening" }
        ));
    }
}
