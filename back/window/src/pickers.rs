//! The file pickers of Ajustes (port of Pickers.java): native dialogs, shown by the front, which has the windows.
//! They block the UI thread while open, like a modal dialog.

use std::path::{Path, PathBuf};

/// A folder, starting at `start` (or its nearest existing parent).
pub fn folder(title: &str, start: &Path) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .set_directory(existing(start))
        .set_can_create_directories(true)
        .pick_folder()
}

/// A cookies .txt file (Netscape format), starting in `start`.
pub fn cookie_file(title: &str, start: &Path) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .set_directory(existing(start))
        .add_filter("cookies (*.txt)", &["txt"])
        .pick_file()
}

fn existing(p: &Path) -> PathBuf {
    p.ancestors().find(|a| a.is_dir()).map_or_else(|| instatray::platform::home().to_path_buf(), Path::to_path_buf)
}
