//! InstaTray's back as a library: the binary (main.rs) wires these parts; `examples/fake_back.rs` serves the
//! channel with fake parts for the Java front's end-to-end test (test/RemoteTest.java).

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
pub mod lang;
pub mod log;
pub mod names;
pub mod opener;
pub mod platform;
pub mod prefs;
pub mod proc;
pub mod query;
pub mod queue;
pub mod residues;
pub mod settings;
pub mod setup;
pub mod time;
pub mod toolsetup;
pub mod tray;
pub mod wire;
