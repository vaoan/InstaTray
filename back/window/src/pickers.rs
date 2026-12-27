//! The file pickers of Ajustes: native dialogs, shown by the front, which has the windows. They block the UI
//! thread while open, like a modal dialog. They never look at the disk themselves (a first look into Downloads or
//! Documents can stop the UI thread on a macOS permission prompt): the system panel starts where it is told (a place
//! the back named), else where it was last.

use instatray_engine::Site;
use instatray_shared::lang;
use instatray_shared::names;
use instatray_shared::prefs::Prefs;
use std::path::{Path, PathBuf};

/// Ajustes → Carpeta → "Cambiar…": the videos folder, set as a choice the back gets.
pub fn choose_videos_dir(prefs: &Prefs) {
    if let Some(dir) = folder(&lang::t("Elige la carpeta para los videos"), &prefs.videos_dir()) {
        prefs.set_videos_dir(&dir);
    }
}

/// Ajustes → Cookies → "Elegir…": a cookie file for the site, starting in the folder of `current` (the file the
/// site uses now, as the back's last `cookieRows` said: picked or found), else where the panel was last.
pub fn choose_cookie_file(prefs: &Prefs, site: Site, current: Option<&Path>) {
    let title = lang::f("Elige el archivo de cookies de %s", &[&names::display(site)]);
    if let Some(file) = cookie_file(&title, current.and_then(Path::parent)) {
        prefs.set_chosen_cookies(site, Some(&file));
    }
}

/// A folder, starting at `start`.
fn folder(title: &str, start: &Path) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(title).set_directory(start).set_can_create_directories(true).pick_folder()
}

/// A cookies .txt file (Netscape format), starting in `start` if given.
fn cookie_file(title: &str, start: Option<&Path>) -> Option<PathBuf> {
    let dialog = rfd::FileDialog::new().set_title(title).add_filter("cookies (*.txt)", &["txt"]);
    match start {
        Some(dir) => dialog.set_directory(dir),
        None => dialog,
    }
    .pick_file()
}
