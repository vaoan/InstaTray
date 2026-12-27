//! The back's log file (tray menu → "Ver registro"): one timestamped line per call; writes nowhere until told
//! where (the window never is: its errors go to stderr, front.log). (Port of Log.java.)

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn file() -> Option<PathBuf> {
    FILE.lock().unwrap().clone()
}

/// Where the lines go from now on; None = nowhere (the default: tests never write into the user's log).
pub fn to(target: Option<&Path>) {
    *FILE.lock().unwrap() = target.map(Path::to_path_buf);
}

pub fn write(line: impl AsRef<str>) {
    let guard = FILE.lock().unwrap();
    let Some(target) = guard.as_ref() else { return };
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(target) {
        let _ = writeln!(f, "{} {}", crate::time::local_stamp(), line.as_ref());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn writes_only_when_told() {
        let dir = std::env::temp_dir().join(format!("instatray-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("t.log");
        super::write("nowhere");
        super::to(Some(&f));
        super::write("hello");
        super::to(None);
        let text = std::fs::read_to_string(&f).unwrap();
        assert!(text.ends_with(" hello\n") && text.len() == "2026-12-26 03:54:00 hello\n".len(), "{text}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
