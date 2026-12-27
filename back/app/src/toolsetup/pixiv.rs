//! Pixiv's one-time OAuth login: gallery-dl walks the user through it in a terminal and caches the token.

use super::{find_bin, tool_environment, ToolSetup};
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
        let Some(gallery_dl) = find_bin("gallery-dl") else {
            self.notify(&t("gallery-dl todavía no está instalado; vuelve a intentarlo en un minuto"));
            let me = self.clone();
            std::thread::spawn(move || me.ensure_tools());
            return;
        };
        let opened = if platform::WINDOWS {
            let title = t("InstaTray - conectar Pixiv");
            proc::start(&platform::console_command(&title, &[&gallery_dl, "oauth:pixiv"]), &tool_environment())
        } else {
            // the title goes inside '…' in a shell line inside an AppleScript string: no quotes in its translations
            let script = format!(
                "tell application \"Terminal\"\n activate\n do script \"clear; echo '{}'; {gallery_dl} oauth:pixiv\"\nend tell",
                t("InstaTray: conectar Pixiv (solo una vez)")
            );
            proc::start(&platform::strings(&["osascript", "-e", &script]), &[])
        };
        crate::log::write(format!(
            "{} a terminal for gallery-dl oauth:pixiv",
            if opened { "Opened" } else { "ERROR opening" }
        ));
    }
}
