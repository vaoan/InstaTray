//! InstaTray's interface ("front"), in Rust + Slint: the downloads window, Ajustes and Acciones, talking
//! to the back over the loopback channel (PROTOCOL.md). The binary (main.rs) only reads its arguments.
//!
//! - remote.rs: the channel (requests, replies by id, the mirror of the back's state); wire.rs: the JSON shapes;
//!   prefs.rs: the choices (read from each state, changed with "set").
//! - view.rs: what a row / chip / footer says and offers (pure, tested); selection.rs: which rows are selected.
//! - downloads.rs: the window's behaviour; ui/*.slint: its look (theme.slint = Liquid Glass, widgets.slint).
//! - settings.rs / `settings_view.rs`: Ajustes (behaviour / what it says, tested); actions.rs / `actions_view.rs`: the
//!   Acciones of a row; form.slint: their cards and rows; placement.rs: where they open, how tall.
//! - front.rs: the process (connect, show/hide, quit); look.rs: the language; theme.rs: the palettes.
//! - preview.rs: `--preview DIR`, pictures drawn headless.

// the code Slint generates from ui/*.slint (its paths are fully qualified on purpose)
#[allow(unused_qualifications)]
mod generated {
    slint::include_modules!();
}
pub use generated::*;

pub mod actions;
pub mod actions_view;
pub mod downloads;
pub mod front;
pub mod glass;
pub mod look;
pub mod pickers;
pub mod placement;
pub mod prefs;
pub mod preview;
pub mod remote;
pub mod selection;
pub mod settings;
pub mod settings_view;
pub mod theme;
pub mod tiles;
pub mod view;
pub mod wire;

#[cfg(test)]
mod lang_check;
#[cfg(test)]
mod ui_tests;

/// The language is process-wide: tests that switch it take turns.
#[cfg(test)]
pub static LANG: std::sync::Mutex<()> = std::sync::Mutex::new(());
