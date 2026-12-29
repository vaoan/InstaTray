//! The download tools (yt-dlp, gallery-dl, ffmpeg, deno): where they are (`locate`), installing the missing ones
//! (`install`), keeping them up to date (`upgrade`) and the one-time Pixiv login (`pixiv`). macOS: Homebrew
//! (installing Homebrew itself too). Windows: winget, plus the app's own Python environment for yt-dlp and
//! gallery-dl. This file holds what the parts share: the queue gate, running an install command, and which tool
//! comes from where on Windows (winget ids, the venv, the pip line).

mod install;
mod locate;
mod pixiv;
mod upgrade;

pub use instatray_engine::tools::{GALLERY_DL, YT_DLP};
pub use locate::{find_bin, library_python, locate, missing_tools, tool_environment, tool_name, Located};

use crate::lang;
use crate::message::Message;
use crate::platform;
use crate::prefs::Store;
use crate::proc;
use crate::tray::Ui;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The queue, as far as installing cares: it must wait while a tool is replaced.
pub trait Gate: Send + Sync {
    /// true: no download may start (the tray says so); false: the queue goes on.
    fn hold(&self, hold: bool);
    /// A download tool is running right now (not merely a job taken: its worker may be the one installing).
    fn fetching(&self) -> bool;
}

pub const FFMPEG: &str = "ffmpeg";
pub const DENO: &str = "deno";
/// Windows: the Python that creates the tools' venv (a winget package, not a tool the downloads run).
const PYTHON: &str = "python";
/// Every tool the app needs, in install order.
const TOOLS: [&str; 4] = [YT_DLP, GALLERY_DL, FFMPEG, DENO];
/// The two that track sites and are upgraded weekly.
const SITE_TOOLS: [&str; 2] = [YT_DLP, GALLERY_DL];
/// The status line and the Ajustes progress while tools are installed.
const INSTALLING: &str = lang::key("Instalando %s… (la cola espera)");
/// How often `run_install` looks whether the running download has ended.
const DOWNLOAD_POLL: Duration = Duration::from_secs(1);
/// The longest an install command may run.
const INSTALL_TIMEOUT: Duration = Duration::from_mins(20);

pub struct ToolSetup {
    ui: Arc<dyn Ui>,
    gate: Arc<dyn Gate>,
    /// Where the last upgrade's time is kept (`prefs::upgraded_at`).
    store: Box<dyn Store>,
    installing_tools: AtomicBool,
    /// `ensure_tools` runs one at a time.
    ensure_lock: Mutex<()>,
    /// Set once Terminal was opened for the Pixiv login, so repeated failures don't keep opening it.
    pixiv_login_opened: AtomicBool,
}

impl ToolSetup {
    /// The last upgrade's time kept in settings.properties of the app's state folder.
    pub fn new(ui: Arc<dyn Ui>, gate: Arc<dyn Gate>) -> Arc<ToolSetup> {
        ToolSetup::with_store(ui, gate, Box::new(crate::settings::Disk::in_dir(&platform::state_dir())))
    }

    /// The last upgrade's time kept in `store`.
    pub fn with_store(ui: Arc<dyn Ui>, gate: Arc<dyn Gate>, store: Box<dyn Store>) -> Arc<ToolSetup> {
        Arc::new(ToolSetup {
            ui,
            gate,
            store,
            installing_tools: AtomicBool::new(false),
            ensure_lock: Mutex::new(()),
            pixiv_login_opened: AtomicBool::new(false),
        })
    }

    /// A notification titled with the app's name (what went wrong with the tools).
    fn notify(&self, text: &str) {
        self.ui.notify(platform::APP_NAME, text);
    }

    /// Runs an install command (Homebrew, or winget/pip on Windows) with the queue on hold; output to the log. It
    /// waits for the running fetch only: the worker itself may be the caller (a download that found its tool gone).
    pub(crate) fn run_install(&self, cmd: &[String], what: &str) -> bool {
        self.gate.hold(true);
        // let a download that is already running finish first
        while self.gate.fetching() {
            std::thread::sleep(DOWNLOAD_POLL);
        }
        let ok = run_logged(cmd, what, &mut |_| {});
        self.gate.hold(false);
        ok
    }
}

/// The log's prefixes for an install command: its start, each output line, its end, its failure to start.
struct LogTags {
    start: &'static str,
    line: &'static str,
    end: &'static str,
    error: &'static str,
}

const WINDOWS_TAGS: LogTags = LogTags { start: "Install: ", line: "  > ", end: "Install ", error: "ERROR install " };
const BREW_TAGS: LogTags =
    LogTags { start: "Homebrew: ", line: "  brew: ", end: "Homebrew ", error: "ERROR Homebrew " };

/// Runs an install or upgrade command with its output in the log; out also receives each line. True = exit 0.
fn run_logged(cmd: &[String], what: &str, out: &mut dyn FnMut(&str)) -> bool {
    let tag = if platform::WINDOWS { &WINDOWS_TAGS } else { &BREW_TAGS };
    crate::log::write(format!("{}{what}", tag.start));
    let mut env = tool_environment();
    // brew's implicit refresh would be slow on top of the explicit "brew update" of upgrade_steps
    if !platform::WINDOWS {
        env.push(("HOMEBREW_NO_AUTO_UPDATE".into(), "1".into()));
    }
    let ran = proc::run_lines(cmd, &env, Some(INSTALL_TIMEOUT), &mut |line| {
        crate::log::write(format!("{}{line}", tag.line));
        out(line);
    });
    match ran {
        Ok(exit) => {
            crate::log::write(format!("{}{what} -> exit {exit}", tag.end));
            exit == 0
        }
        Err(e) => {
            crate::log::write(format!("{}{what}: {e}", tag.error));
            false
        }
    }
}

/// A brew command line. Homebrew on /opt/homebrew refuses installs from a process running under Rosetta.
fn brew_command(brew: &str, args: &[&str]) -> Vec<String> {
    let mut cmd = Vec::new();
    if Path::new(brew).starts_with(platform::ARM_BREW_BIN) && platform::running_under_rosetta() {
        cmd.push("arch".into());
        cmd.push("-arm64".into());
    }
    cmd.push(brew.to_string());
    cmd.extend(args.iter().map(ToString::to_string));
    cmd
}

/// ffmpeg's command line up to its input: quiet, never asking, overwriting its own output (a temporary name).
pub fn ffmpeg_reading(ffmpeg: &str, input: &Path) -> Vec<String> {
    let mut cmd = proc::strings(&[ffmpeg, "-hide_banner", "-nostdin", "-y", "-v", "error", "-i"]);
    cmd.push(input.to_string_lossy().into_owned());
    cmd
}

/// "Installing X…" or "Updating X…", both while the queue waits.
fn installing(upgrade: bool, names: &str) -> Message {
    if upgrade { Message::new("Actualizando %s… (la cola espera)") } else { Message::new(INSTALLING) }.arg(names)
}

/// A thread of its own for slow work; a failure to start it is logged (it is the only trace).
fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(work) {
        crate::log::write(format!("ERROR starting the {name} thread: {e}"));
    }
}

// ---------------------------------------------------------------- Windows: which tool comes from where
// (keep in sync with windows/install.ps1, which installs the same at first)

/// The winget package of each tool winget installs (yt-dlp and gallery-dl go in the venv with pip), and of the
/// Python that makes the venv.
fn winget_id(tool: &str) -> Option<&'static str> {
    match tool {
        FFMPEG => Some("Gyan.FFmpeg"),
        DENO => Some("DenoLand.Deno"),
        PYTHON => Some("Python.Python.3.12"),
        _ => None,
    }
}

/// Tools that live in the venv on Windows.
fn in_venv(tool: &str) -> bool {
    tool == YT_DLP || tool == GALLERY_DL
}

/// pip into the venv. yt-dlp is installed as "yt-dlp[default]": the extra brings yt-dlp-ejs, the scripts that
/// solve YouTube's JS challenges with deno. Without it YouTube offers only storyboards.
fn pip_install(venv: &Path, upgrade: bool, packages: &[&str]) -> Vec<String> {
    let mut cmd = vec![platform::venv_python(venv).to_string_lossy().into_owned()];
    cmd.extend(proc::strings(&["-m", "pip", "install", "--disable-pip-version-check", "--quiet"]));
    if upgrade {
        cmd.push("--upgrade".into());
    }
    for p in packages {
        cmd.push(if *p == YT_DLP { format!("{YT_DLP}[default]") } else { (*p).to_string() });
    }
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_sources() {
        let pip = pip_install(Path::new("v"), true, &[YT_DLP, GALLERY_DL]);
        assert!(pip.contains(&"yt-dlp[default]".to_string()) && pip.contains(&"--upgrade".to_string()));
        assert!(pip.contains(&GALLERY_DL.to_string()) && !pip.contains(&YT_DLP.to_string()));
        assert!(in_venv(YT_DLP) && in_venv(GALLERY_DL) && winget_id(YT_DLP).is_none());
        assert!(winget_id(FFMPEG).is_some() && winget_id(DENO).is_some() && winget_id(PYTHON).is_some());
        assert!(TOOLS.iter().all(|t| in_venv(t) != winget_id(t).is_some()), "every tool has one source");
    }
}
