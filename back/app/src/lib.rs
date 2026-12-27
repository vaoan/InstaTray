//! InstaTray's back as a library: the binary (main.rs) wires these parts; `examples/fake_back.rs` serves the
//! channel with fake parts, to try the window without the real back. What the front reads too lives in the
//! `instatray-shared` crate: re-exported below, or extended by the back's own module of the same name (`job`,
//! `names`, `prefs`, `time`), so the back names them as its own modules.

pub use instatray_shared::{lang, message, ops, query, wire};

pub mod audio;
pub mod autostart;
pub mod b64;
pub mod backlink;
pub mod channel;
pub mod cookiefiles;
pub mod frontlink;
pub mod hosts;
pub mod intake;
pub mod job;
pub mod jobfiles;
pub mod jobline;
pub mod log;
pub mod names;
pub mod opener;
pub mod platform;
pub mod prefs;
pub mod proc;
pub mod queue;
pub mod residues;
pub mod settings;
pub mod setup;
pub mod time;
pub mod toolsetup;
pub mod tray;
