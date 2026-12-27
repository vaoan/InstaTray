//! What the back's tests share: a `Ui` that keeps what it was told, and a fresh temporary folder.

use crate::tray::Ui;
use std::path::PathBuf;
use std::sync::Mutex;

/// Keeps the status lines ("status <Spanish key> <args>") and notifications ("notify <title>: <text>").
#[derive(Default)]
pub struct Said(pub Mutex<Vec<String>>);

impl Said {
    /// Whether any line kept starts so.
    pub fn any(&self, start: &str) -> bool {
        self.0.lock().unwrap().iter().any(|l| l.starts_with(start))
    }
}

impl Ui for Said {
    fn status(&self, es: &str, args: &[String]) {
        self.0.lock().unwrap().push(format!("status {es} {}", args.join(" ")));
    }
    fn status_idle(&self) {}
    fn notify(&self, title: &str, text: &str) {
        self.0.lock().unwrap().push(format!("notify {title}: {text}"));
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
