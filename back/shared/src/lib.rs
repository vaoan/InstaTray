//! What InstaTray's two processes share, and nothing else: the back (`instatray`, the app crate) and the front
//! (`instatray-window`) both depend on this crate, never on each other.
//! - the channel (PROTOCOL.md): `channel` (loopback socket), `ops` (the names of requests and events), `wire` (the
//!   shapes, each writer next to its reader), `replies` (answers' data);
//! - the model the rows and choices are made of: `job`, `query` (search and order), `prefs` (the choices);
//! - what both show: `lang` (Spanish + English), `message` (a text as data, worded where it is shown), `names`
//!   (site names, paths, sizes), `time`, `paths`.

pub mod channel;
pub mod job;
pub mod lang;
pub mod message;
pub mod names;
pub mod ops;
pub mod paths;
pub mod prefs;
pub mod query;
pub mod replies;
pub mod time;
pub mod wire;
