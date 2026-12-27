//! What InstaTray's two processes share, and nothing else: the back (`instatray`, the app crate) and the front
//! (`instatray-window`) both depend on this crate, never on each other.
//! - the channel (PROTOCOL.md): `channel` (loopback socket), `wire` (the shapes), `replies` (answers' data);
//! - the model the rows and choices are made of: `job`, `query` (search and order), `prefs` (the choices);
//! - what both show: `lang` (Spanish + English), `names` (site names, paths, sizes), `time`, `paths`;
//! - `log` (the back's log file; writes nowhere until told where).

pub mod channel;
pub mod job;
pub mod lang;
pub mod log;
pub mod names;
pub mod paths;
pub mod prefs;
pub mod query;
pub mod replies;
pub mod time;
pub mod wire;
