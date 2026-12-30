//! What the back's tests share: a `Ui` that keeps what it was told, a store that keeps what it is given, and a
//! fresh temporary folder.

use crate::message::Message;
use crate::prefs::{Props, Store};
use crate::tray::Ui;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Keeps the status lines ("status <the Spanish text>") and notifications ("notify <title>: <text>", "done <title>: <text> [file]").
#[derive(Default)]
pub struct Said(pub Mutex<Vec<String>>);

impl Said {
    /// Whether any line kept starts so.
    pub fn any(&self, start: &str) -> bool {
        self.0.lock().unwrap().iter().any(|l| l.starts_with(start))
    }
}

impl Ui for Said {
    fn status(&self, m: &Message) {
        self.0.lock().unwrap().push(format!("status {}", m.text_in(false)));
    }
    fn status_idle(&self) {}
    fn notify(&self, title: &str, text: &str) {
        self.0.lock().unwrap().push(format!("notify {title}: {text}"));
    }
    fn notify_done(&self, title: &str, text: &str, file: &Path) {
        self.0.lock().unwrap().push(format!("done {title}: {text} [{}]", file.display()));
    }
    fn refresh(&self) {}
    fn refresh_tooltip(&self) {}
}

/// An empty folder of the system's temporary one, unique to this name and test run (the caller removes it).
pub fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("instatray-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A settings store in memory that keeps what is saved (unlike `Prefs::memory`'s, which forgets).
#[derive(Default)]
pub struct Kept(pub Mutex<Props>);

impl Store for Kept {
    fn load(&self) -> Props {
        self.0.lock().unwrap().clone()
    }

    fn save(&self, key: &str, value: Option<&str>) {
        let mut p = self.0.lock().unwrap();
        match value {
            Some(v) => p.insert(key.to_string(), v.to_string()),
            None => p.remove(key),
        };
    }
}
