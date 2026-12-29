//! What InstaTray's two processes share, and nothing else: the back (`instatray`, the app crate) and the front
//! (`instatray-window`) both depend on this crate, never on each other.
//! - the channel (PROTOCOL.md): `channel` (loopback socket), `ops` (the names of requests and events), `wire` (the
//!   shapes, each writer next to its reader), `replies` (answers' data);
//! - the model the rows and choices are made of: `job`, `query` (search and order), `prefs` (the choices);
//! - what both show: `lang` (Spanish + English), `message` (a text as data, worded where it is shown), `names`
//!   (site names, paths, sizes), `time`, `paths`, `b64` (the thumbnails' PNGs on the channel).

/// An enum whose values cross the channel (or a file) by name: the variants, each optionally with its wire name
/// (`State = "state"`; else the variant's own name), and `VALUES` (declaration order), `name()`, `parse()` (exact
/// name, None for any other). Kept apart from the engine's `named_enum!` and the icon crate's `palettes!` on purpose:
/// those names are Java's / a palette's, these the channel's, and the crates don't depend on each other.
macro_rules! channel_enum {
    ($(#[$attr:meta])* pub enum $name:ident { $($(#[$vattr:meta])* $variant:ident $(= $wire:literal)?,)+ }) => {
        $(#[$attr])*
        pub enum $name {
            $($(#[$vattr])* $variant,)+
        }

        impl $name {
            /// Every value, in declaration order.
            pub const VALUES: [$name; [$(stringify!($variant)),+].len()] = [$($name::$variant),+];

            /// What crosses the channel.
            pub fn name(self) -> &'static str {
                match self {
                    $($name::$variant => channel_enum!(@name $variant $($wire)?),)+
                }
            }

            /// The value a name stands for; None for any other text (a newer side's, a typo).
            pub fn parse(name: &str) -> Option<$name> {
                Self::VALUES.into_iter().find(|v| v.name() == name)
            }
        }
    };
    (@name $variant:ident $wire:literal) => { $wire };
    (@name $variant:ident) => { stringify!($variant) };
}

pub mod b64;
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
