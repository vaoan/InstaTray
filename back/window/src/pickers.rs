//! The file pickers of Ajustes: native dialogs, shown by the front, which has the windows. They block the UI
//! thread while open, like a modal dialog. They never look at the disk themselves (a first look into Downloads or
//! Documents can stop the UI thread on a macOS permission prompt): the system panel starts where it is told, or
//! where it was last if that folder is gone.

use instatray_engine::Site;
use instatray_shared::prefs::Prefs;
use instatray_shared::{lang, names, paths};
use std::path::{Path, PathBuf};

/// Ajustes → Carpeta → "Cambiar…": the videos folder, set as a choice the back gets.
pub fn choose_videos_dir(prefs: &Prefs) {
    if let Some(dir) = folder(&lang::t("Elige la carpeta para los videos"), &prefs.videos_dir()) {
        prefs.set_videos_dir(&dir);
    }
}

/// Ajustes → Cookies → "Elegir…": a cookie file for the site, starting where the chosen one is, else in Downloads.
pub fn choose_cookie_file(prefs: &Prefs, site: Site) {
    let start = prefs.chosen_cookies(site).and_then(|f| f.parent().map(Path::to_path_buf));
    let title = lang::f("Elige el archivo de cookies de %s", &[&names::display(site)]);
    if let Some(file) = cookie_file(&title, &start.unwrap_or_else(|| paths::home().join("Downloads"))) {
        prefs.set_chosen_cookies(site, Some(&file));
    }
}

/// A folder, starting at `start`.
pub fn folder(title: &str, start: &Path) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(title).set_directory(start).set_can_create_directories(true).pick_folder()
}

/// A cookies .txt file (Netscape format), starting in `start`.
pub fn cookie_file(title: &str, start: &Path) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(title).set_directory(start).add_filter("cookies (*.txt)", &["txt"]).pick_file()
}
