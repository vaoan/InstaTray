//! InstaTray's back as a library: the binary (main.rs) wires these parts; `examples/fake_back.rs` serves the
//! channel with fake parts, to try the window without the real back. What the front reads too lives in the
//! `instatray-shared` crate: re-exported below, or extended by the back's own module of the same name (`channel`,
//! `job`, `lang`, `names`, `prefs`, `time`), so the back names them as its own modules.

pub use instatray_shared::{b64, message, ops, query, replies, wire};

pub mod audio;
pub mod autostart;
pub mod backlink;
pub mod channel;
pub mod cookiefiles;
pub mod files;
pub mod frontlink;
pub mod hosts;
pub mod intake;
pub mod job;
pub mod jobfiles;
pub mod jobline;
pub mod lang;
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
#[cfg(test)]
pub(crate) mod testkit;
pub mod thumbs;
pub mod time;
pub mod toolsetup;
pub mod tray;
