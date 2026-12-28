//! Where the tools are: the app's tool folders (`platform::bin_dirs`), never the caller's PATH (a Finder launch
//! has a minimal one).

use super::{FFMPEG, GALLERY_DL, TOOLS, YT_DLP};
use crate::platform;
use instatray_engine::{probe, Engine, Tools};
use std::path::{Path, PathBuf};

/// Where the tools are right now (for fetch), with the app's tool environment.
#[derive(Clone, Debug, Default)]
pub struct Located {
    pub yt_dlp: Option<String>,
    pub gallery_dl: Option<String>,
    pub ffmpeg: Option<String>,
}

impl Tools for Located {
    fn yt_dlp(&self) -> Option<String> {
        self.yt_dlp.clone()
    }
    fn gallery_dl(&self) -> Option<String> {
        self.gallery_dl.clone()
    }
    fn ffmpeg(&self) -> Option<String> {
        self.ffmpeg.clone()
    }
    fn environment(&self) -> Vec<(String, String)> {
        tool_environment()
    }
}

impl Located {
    /// The tool that runs this engine's downloads; None when it is missing.
    pub fn for_engine(&self, engine: Engine) -> Option<&str> {
        match engine {
            Engine::YT_DLP => self.yt_dlp.as_deref(),
            Engine::GALLERY_DL => self.gallery_dl.as_deref(),
        }
    }
}

/// The command name of the tool that runs this engine's downloads.
pub fn tool_name(engine: Engine) -> &'static str {
    match engine {
        Engine::YT_DLP => YT_DLP,
        Engine::GALLERY_DL => GALLERY_DL,
    }
}

pub fn locate() -> Located {
    Located { yt_dlp: find_bin(YT_DLP), gallery_dl: find_bin(GALLERY_DL), ffmpeg: find_bin(FFMPEG) }
}

/// Download tools not found, empty when all are there.
pub fn missing_tools() -> Vec<String> {
    TOOLS.iter().filter(|t| find_bin(t).is_none()).map(ToString::to_string).collect()
}

pub fn find_bin(name: &str) -> Option<String> {
    for dir in platform::bin_dirs() {
        for file in platform::exe_names(platform::WINDOWS, name) {
            let p = dir.join(file);
            if is_program(&p) {
                return Some(p.to_string_lossy().into_owned());
            }
        }
    }
    None
}

/// An executable file (not a folder).
fn is_program(p: &Path) -> bool {
    p.is_file() && instatray_engine::is_executable(p)
}

pub(super) fn find_brew() -> Option<String> {
    platform::BREW_BIN_DIRS
        .iter()
        .map(|d| Path::new(d).join("brew"))
        .find(|b| is_program(b))
        .map(|b| b.to_string_lossy().into_owned())
}

/// winget.exe is an app-execution alias under WindowsApps: a link that ordinary file checks may not see.
pub(super) fn find_winget() -> Option<String> {
    if let Some(b) = find_bin("winget") {
        return Some(b);
    }
    let local = std::env::var_os("LOCALAPPDATA")?;
    let alias = PathBuf::from(local).join("Microsoft").join("WindowsApps").join("winget.exe");
    std::fs::symlink_metadata(&alias).is_ok().then(|| alias.to_string_lossy().into_owned())
}

/// A real Python 3 to create the venv (never the Microsoft Store shortcut in WindowsApps).
pub(super) fn find_python() -> Option<String> {
    platform::python_candidates(platform::home(), &platform::env_map())
        .into_iter()
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
}

/// The interpreter in the Homebrew formula's shebang (its private venv), or the app's venv on Windows.
pub fn library_python(tool: &str) -> Option<String> {
    if platform::WINDOWS {
        let python = platform::venv_python(&platform::venv()?);
        return python.is_file().then(|| python.to_string_lossy().into_owned());
    }
    probe::shebang_python(find_bin(tool).as_deref())
}

/// PATH with the tool folders (yt-dlp finds ffmpeg and deno through it); UTF-8 output from Python on Windows.
pub fn tool_environment() -> Vec<(String, String)> {
    let mut env = vec![("PATH".to_string(), platform::path_env(&platform::bin_dirs(), platform::WINDOWS))];
    if platform::WINDOWS {
        // the console code page cannot print "✔" or non-Latin titles
        env.push(("PYTHONUTF8".into(), "1".into()));
        env.push(("PYTHONIOENCODING".into(), "utf-8".into()));
    }
    env
}
