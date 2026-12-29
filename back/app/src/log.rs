//! The back's log file (tray menu → "Ver registro"): one timestamped line per call; writes nowhere until told
//! where (only the back writes one: the window's errors go to stderr, front.log).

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

/// How much of a stranger's line (a bad request, a JSON line that isn't a hello) the log keeps.
const EXCERPT_CHARS: usize = 120;

/// The start of a line that came from outside, short enough for the log.
pub fn excerpt(line: &str) -> String {
    crate::names::shorten(line, EXCERPT_CHARS)
}

pub fn write(line: impl AsRef<str>) {
    let guard = FILE.lock().unwrap();
    if let Some(target) = guard.as_ref() {
        append(target, line.as_ref());
    }
}

/// One timestamped line at the end of the file.
fn append(target: &Path, line: &str) {
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(target) {
        let _ = writeln!(f, "{} {line}", crate::time::local_stamp());
    }
}

#[cfg(test)]
mod tests {
    /// Through `append`, not `to`: the target is process-wide, and the other tests' lines would land in it too.
    #[test]
    fn appends_stamped_lines() {
        let dir = crate::testkit::temp_dir("log");
        let f = dir.join("t.log");
        super::append(&f, "hello");
        super::append(&f, "again");
        let text = std::fs::read_to_string(&f).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines.len() == 2 && lines[0].ends_with(" hello") && lines[1].ends_with(" again"), "{text}");
        assert_eq!(lines[0].len(), "2026-12-26 03:54:00 hello".len());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
