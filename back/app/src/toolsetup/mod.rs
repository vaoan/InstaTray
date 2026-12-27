//! The download tools (yt-dlp, gallery-dl, ffmpeg, deno): where they are (`locate`), installing the missing ones
//! (`install`), keeping them up to date (`upgrade`) and the one-time Pixiv login (`pixiv`). macOS: Homebrew
//! (installing Homebrew itself too). Windows: winget, plus the app's own Python environment for yt-dlp and
//! gallery-dl. (Port of ToolSetup.java.) This file holds what the parts share: the queue gate and running an
//! install command.

mod install;
mod locate;
mod pixiv;
mod upgrade;

pub use install::homebrew_pkg_url;
pub use locate::{find_bin, library_python, locate, missing_tools, tool_environment, Located};
pub use upgrade::{upgrade_steps, BrewRunner};

use crate::message::Message;
use crate::platform;
use crate::proc;
use crate::tray::Ui;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The queue, as far as installing cares: it must wait while a tool is replaced.
pub trait Gate: Send + Sync {
    /// true: no download may start (the tray says so); false: the queue goes on.
    fn hold(&self, hold: bool);
    /// A download is running right now.
    fn downloading(&self) -> bool;
}

/// Every tool the app needs, in install order.
const TOOLS: [&str; 4] = ["yt-dlp", "gallery-dl", "ffmpeg", "deno"];
/// The two that track sites and are upgraded weekly.
const SITE_TOOLS: [&str; 2] = ["yt-dlp", "gallery-dl"];
/// The longest an install command may run.
const INSTALL_TIMEOUT: Duration = Duration::from_mins(20);

pub struct ToolSetup {
    ui: Arc<dyn Ui>,
    gate: Arc<dyn Gate>,
    installing_tools: AtomicBool,
    /// `ensure_tools` runs one at a time.
    ensure_lock: Mutex<()>,
    /// Set once Terminal was opened for the Pixiv login, so repeated failures don't keep opening it.
    pixiv_login_opened: AtomicBool,
}

impl ToolSetup {
    pub fn new(ui: Arc<dyn Ui>, gate: Arc<dyn Gate>) -> Arc<ToolSetup> {
        Arc::new(ToolSetup {
            ui,
            gate,
            installing_tools: AtomicBool::new(false),
            ensure_lock: Mutex::new(()),
            pixiv_login_opened: AtomicBool::new(false),
        })
    }

    /// A notification titled with the app's name (what went wrong with the tools).
    fn notify(&self, text: &str) {
        self.ui.notify("InstaTray", text);
    }

    /// Runs an install command (Homebrew, or winget/pip on Windows) with the queue on hold; output to the log.
    fn run_install(&self, cmd: &[String], what: &str) -> bool {
        self.gate.hold(true);
        // let a download that is already running finish first
        while self.gate.downloading() {
            std::thread::sleep(Duration::from_secs(1));
        }
        let ok = run_logged(cmd, what, &mut |_| {});
        self.gate.hold(false);
        ok
    }
}

/// Runs an install or upgrade command with its output in the log; out also receives each line. True = exit 0.
fn run_logged(cmd: &[String], what: &str, out: &mut dyn FnMut(&str)) -> bool {
    let tag = if platform::WINDOWS {
        ("Install: ", "  > ", "Install ", "ERROR install ")
    } else {
        ("Homebrew: ", "  brew: ", "Homebrew ", "ERROR Homebrew ")
    };
    crate::log::write(format!("{}{what}", tag.0));
    let mut env = tool_environment();
    // brew's implicit refresh would be slow on top of the explicit "brew update" of upgrade_steps
    if !platform::WINDOWS {
        env.push(("HOMEBREW_NO_AUTO_UPDATE".into(), "1".into()));
    }
    let ran = proc::run_lines(cmd, &env, Some(INSTALL_TIMEOUT), &mut |line| {
        crate::log::write(format!("{}{line}", tag.1));
        out(line);
    });
    match ran {
        Ok(exit) => {
            crate::log::write(format!("{}{what} -> exit {exit}", tag.2));
            exit == 0
        }
        Err(e) => {
            crate::log::write(format!("{}{what}: {e}", tag.3));
            false
        }
    }
}

/// A brew command line. Homebrew on /opt/homebrew refuses installs from a process running under Rosetta.
fn brew_command(brew: &str, args: &[&str]) -> Vec<String> {
    let mut cmd = Vec::new();
    if brew.starts_with("/opt/homebrew/") && running_under_rosetta() {
        cmd.push("arch".into());
        cmd.push("-arm64".into());
    }
    cmd.push(brew.to_string());
    cmd.extend(args.iter().map(ToString::to_string));
    cmd
}

/// An `x86_64` build on an Apple Silicon Mac (the native build never is).
fn running_under_rosetta() -> bool {
    cfg!(all(target_os = "macos", target_arch = "x86_64"))
        && proc::run(&platform::strings(&["/usr/sbin/sysctl", "-n", "sysctl.proc_translated"]), &[])
            .is_ok_and(|o| o.text.trim() == "1")
}

/// The tool names as owned strings (the install functions take `&[String]`).
fn names(tools: &[&str]) -> Vec<String> {
    tools.iter().map(ToString::to_string).collect()
}

/// "Installing X…" or "Updating X…", both while the queue waits.
fn installing(upgrade: bool, names: &str) -> Message {
    if upgrade {
        Message::new("Actualizando %s… (la cola espera)")
    } else {
        Message::new("Instalando %s… (la cola espera)")
    }
    .arg(names)
}
