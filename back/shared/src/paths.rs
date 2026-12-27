//! The folders both sides need to name: the user's home and the default videos folder (the back's other
//! system folders are in the app's platform.rs).

use std::env;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const WINDOWS: bool = cfg!(windows);

pub fn home() -> &'static Path {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        let var = if WINDOWS { "USERPROFILE" } else { "HOME" };
        env::var_os(var).map_or_else(|| PathBuf::from("."), PathBuf::from)
    })
}

/// macOS: ~/Documents/Videos. Windows: the user's Videos folder, in its own InstaTray subfolder.
pub fn default_videos_dir_for(windows: bool, home: &Path) -> PathBuf {
    if windows {
        home.join("Videos").join("InstaTray")
    } else {
        home.join("Documents").join("Videos")
    }
}

pub fn default_videos_dir() -> PathBuf {
    default_videos_dir_for(WINDOWS, home())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn videos_dir() {
        let home = Path::new("/Users/me");
        assert_eq!(default_videos_dir_for(false, home), PathBuf::from("/Users/me/Documents/Videos"));
        assert_eq!(default_videos_dir_for(true, home), home.join("Videos").join("InstaTray"));
    }
}
