//! InstaTray's download engine: the Rust twin of the Java library in `core/` (package `instatray.core`), the same
//! behaviour module for module. Finds video links in text (`links`), picks cookie files (`cookies`), asks the tools'
//! libraries about other URLs (`probe`) and downloads with yt-dlp or gallery-dl (`fetch`).
//!
//! The public surface mirrors the Java library's public API (Unichat's contract): an item is `pub` because its Java
//! twin is public, even where InstaTray itself uses only part of it. Keep it so (add, don't narrow or rename).
//!
//! One path per item: the types that are a module of their own (`Cancel`, `Engine`, `Link`, `Quality`, `Site`) and
//! the two process helpers (`is_executable`, `no_window`) are reached from the crate root; the modules of functions
//! and constants (`cookies`, `fetch`, `links`, `probe`, `progress`, `tools`) by their path, their types too
//! (`fetch::Request`, `probe::Probe`). One exception: `Tools` is also at the root, where the app imports it from.

/// An enum of Java-style constants: the variants, `values()` (every one, in declaration order: Java's `values()`),
/// `name()` (the constant's name, as saved in jobs and settings) and `from_name` (Java's `valueOf`, None for an
/// unknown name), all from one list.
///
/// Its two cousins stay apart on purpose: the icon crate's `palettes!` carries each variant's colours, and the shared
/// crate's `channel_enum!` gives variants wire names other than their own. Each crate is independent of the others
/// (the engine depends on nothing of ours), so a common macro would need a crate of its own for a dozen lines.
macro_rules! named_enum {
    ($(#[$attr:meta])* pub enum $name:ident { $($(#[$vattr:meta])* $variant:ident,)+ }) => {
        $(#[$attr])*
        pub enum $name {
            $($(#[$vattr])* $variant,)+
        }

        impl $name {
            /// Every value, in declaration order (Java's `values()`).
            pub fn values() -> &'static [$name] {
                &[$($name::$variant),+]
            }

            /// The constant's name ("`OTHER_GALLERY`"), as saved in jobs and settings.
            pub fn name(&self) -> &'static str {
                match self {
                    $($name::$variant => stringify!($variant),)+
                }
            }

            /// The value with this exact name (Java's `valueOf`), or None.
            pub fn from_name(name: &str) -> Option<$name> {
                Self::values().iter().copied().find(|v| v.name() == name)
            }
        }
    };
}

mod cancel;
mod commands;
mod cookie_copy;
pub mod cookies;
mod engine;
mod failure;
pub mod fetch;
mod fetch_output;
#[cfg(test)]
mod fetch_test;
#[cfg(test)]
mod java_parity;
mod jre;
mod leftovers;
mod link;
pub mod links;
mod media;
mod page_scan;
pub mod probe;
mod processes;
pub mod progress;
mod quality;
mod site;
pub mod tools;
mod util;

pub use cancel::{Cancel, Cancelled};
pub use engine::Engine;
pub use link::Link;
pub use processes::{is_executable, no_window};
pub use quality::Quality;
pub use site::Site;
pub use tools::Tools;

#[cfg(test)]
pub(crate) mod test_support {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A temporary folder deleted with everything in it when dropped (tests never touch the user's folders).
    pub(crate) struct TempDir(PathBuf);

    impl TempDir {
        pub(crate) fn new(prefix: &str) -> TempDir {
            static N: AtomicU32 = AtomicU32::new(0);
            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "{prefix}-{}-{nanos}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        pub(crate) fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// An executable shell script standing in for a tool.
    #[cfg(unix)]
    pub(crate) fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o700)).unwrap();
        p
    }
}
