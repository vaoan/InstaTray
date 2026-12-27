//! Opening things outside the app: a video in its player, a folder, a web page, a file shown in its folder.
//! (Port of Opener.java.)

use crate::platform::{self, shell_open};
use crate::proc;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Hidden folder of hard links for "Ver" (see `playable_path`); emptied on every use.
pub fn play_dir() -> PathBuf {
    platform::home().join("Movies").join(".InstaTray-play")
}

/// Removes the "Ver" link of a video about to be deleted (a link alone keeps the data on disk).
pub fn forget_playable(video: &Path) {
    if let Some(name) = video.file_name() {
        let _ = std::fs::remove_file(play_dir().join(name));
    }
}

/// Shows the file selected in Finder / Explorer.
pub fn reveal(file: &Path) {
    proc::start(&platform::reveal_command(platform::WINDOWS, &file.to_string_lossy()), &[]);
}

/// A file path or a web address. On macOS a file goes through `playable_path`, off the calling thread.
pub fn open(target: &str) {
    if platform::WINDOWS {
        shell_open(target);
        return;
    }
    if instatray_engine::fetch::is_absolute_path(target) {
        let file = PathBuf::from(target);
        std::thread::spawn(move || shell_open(&playable_path(&file).to_string_lossy()));
        return;
    }
    shell_open(target);
}

/// A folder or a file, where it is.
pub fn open_path(p: &Path) {
    shell_open(&p.to_string_lossy());
}

/// The path to hand the player. QuickTime is sandboxed: it may read ~/Movies on its own, but a file in
/// ~/Documents only with a permission its opener passes on, and this app can't (TCC), so QuickTime said the video
/// "isn't compatible". A hard link in ~/Movies is the same file under a second name — no copy, no extra space —
/// that QuickTime may read. Files elsewhere, or when no link can be made (another disk), open where they are.
/// (An app bundle inside ~/Documents is refused such links: build.sh installs to ~/Applications.)
pub fn playable_path(file: &Path) -> PathBuf {
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap();
    let home = platform::home();
    let inside = |d: &str| file.starts_with(home.join(d));
    if platform::WINDOWS || !(inside("Documents") || inside("Desktop") || inside("Downloads")) {
        return file.to_path_buf();
    }
    let dir = play_dir();
    let result = (|| -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(&dir)?;
        for old in std::fs::read_dir(&dir)?.flatten() {
            let _ = std::fs::remove_file(old.path()); // the videos themselves stay: these are links
        }
        let link = dir.join(file.file_name().unwrap_or_default());
        std::fs::hard_link(file, &link)?;
        Ok(link)
    })();
    result.unwrap_or_else(|e| {
        crate::log::write(format!("No link in {} for {}: {e}", dir.display(), file.display()));
        file.to_path_buf()
    })
}
