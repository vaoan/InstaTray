//! The back's language: the shared crate's lang.rs (re-exported: the tables, `t`, `f`, the choice) plus what only
//! the back does with it: tell its listeners (the tray relabels its menu) when the language changes.

pub use instatray_shared::lang::*;

use std::sync::Mutex;

type Listener = Box<dyn Fn() + Send + Sync>;
static LISTENERS: Mutex<Vec<Listener>> = Mutex::new(Vec::new());

/// Applies the Ajustes choice; the listeners run if the language changed.
pub fn set(c: Choice) {
    let before = is_english();
    instatray_shared::lang::set(c);
    if is_english() != before {
        for l in LISTENERS.lock().unwrap().iter() {
            l();
        }
    }
}

/// Runs after every change of language (on the changing thread).
pub fn add_listener(l: impl Fn() + Send + Sync + 'static) {
    LISTENERS.lock().unwrap().push(Box::new(l));
}
