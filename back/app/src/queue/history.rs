//! downloaded.txt: the key of every link downloaded so far, one per line, so the clipboard watcher leaves them
//! alone. Read at start, appended to after each download.

use std::collections::HashSet;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

pub(super) struct History {
    file: PathBuf,
    keys: Mutex<HashSet<String>>,
}

impl History {
    pub(super) fn new(file: PathBuf) -> History {
        History { file, keys: Mutex::new(HashSet::new()) }
    }

    /// Reads the file (none yet: nothing downloaded).
    pub(super) fn load(&self) {
        if let Ok(text) = std::fs::read_to_string(&self.file) {
            self.keys.lock().unwrap().extend(text.lines().map(String::from));
        }
    }

    pub(super) fn contains(&self, key: &str) -> bool {
        self.keys.lock().unwrap().contains(key)
    }

    /// Records a finished download, in memory and at the end of the file.
    pub(super) fn add(&self, key: &str) -> std::io::Result<()> {
        self.keys.lock().unwrap().insert(key.to_string());
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file)
            .and_then(|mut h| h.write_all(format!("{key}\n").as_bytes()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_across_loads() {
        let dir = crate::testkit::temp_dir("history");
        let file = dir.join("downloaded.txt");
        let h = History::new(file.clone());
        h.load();
        assert!(!h.contains("yt:a"));
        h.add("yt:a").unwrap();
        assert!(h.contains("yt:a"));
        let again = History::new(file);
        again.load();
        assert!(again.contains("yt:a") && !again.contains("yt:b"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
