//! The download tools (yt-dlp, gallery-dl, ffmpeg, deno): where they are, installing the missing ones and keeping
//! them up to date. macOS: Homebrew (installing Homebrew itself too). Windows: winget, plus the app's own Python
//! environment for yt-dlp and gallery-dl. (Port of ToolSetup.java.)

use crate::lang::{self, t};
use crate::platform;
use crate::proc;
use crate::settings;
use crate::time::now_ms;
use crate::tray::Ui;
use instatray_engine::{probe, Tools};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The queue, as far as installing cares: it must wait while a tool is replaced.
pub trait Gate: Send + Sync {
    /// true: no download may start (the tray says so); false: the queue goes on.
    fn hold(&self, hold: bool);
    /// A download is running right now.
    fn downloading(&self) -> bool;
}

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

pub fn locate() -> Located {
    Located { yt_dlp: find_bin("yt-dlp"), gallery_dl: find_bin("gallery-dl"), ffmpeg: find_bin("ffmpeg") }
}

const TOOLS: [&str; 4] = ["yt-dlp", "gallery-dl", "ffmpeg", "deno"];
const UPGRADE_EVERY_MS: i64 = 7 * 24 * 3600 * 1000;
const UPGRADED_AT: &str = "ytdlpUpgradedAt";

pub struct ToolSetup {
    ui: Arc<dyn Ui>,
    gate: Arc<dyn Gate>,
    installing_tools: AtomicBool,
    /// `ensure_tools` runs one at a time (Java: synchronized).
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

    /// Download tools not found, empty when all are there.
    pub fn missing_tools(&self) -> Vec<String> {
        missing_tools()
    }

    /// Installs missing download tools (Homebrew, or winget/pip on Windows). The launcher already does this
    /// before the app starts; this covers tools removed while the app is running. True when yt-dlp is there.
    pub fn ensure_tools(&self) -> bool {
        let _one = self.ensure_lock.lock().unwrap();
        let missing = missing_tools();
        if missing.is_empty() {
            return true;
        }
        let names = missing.join(", ");
        let brew = if platform::WINDOWS { None } else { find_brew() };
        if !platform::WINDOWS && brew.is_none() {
            crate::log::write(format!("Missing {missing:?} and Homebrew is not installed"));
            self.ui.notify("InstaTray", &lang::f("Falta %s. Abre InstaTray de nuevo para instalarlo", &[&names]));
            return false;
        }
        self.ui.status("Instalando %s…", std::slice::from_ref(&names));
        let ok = if platform::WINDOWS {
            self.windows_tools(&missing, false, &|_| {})
        } else {
            self.brew_install(brew.as_deref().unwrap(), &missing)
        };
        if ok {
            self.ui.status_idle();
        } else {
            self.ui.notify("InstaTray", &lang::f("No se pudo instalar %s (mira el registro)", &[&names]));
            self.ui.status("Faltan herramientas — mira el registro", &[]);
        }
        find_bin("yt-dlp").is_some()
    }

    fn brew_install(&self, brew: &str, missing: &[String]) -> bool {
        let mut cmd = brew_command(brew, &["install"]);
        cmd.extend(missing.iter().cloned());
        self.run_install(&cmd, &format!("install {missing:?}"))
    }

    /// The Ajustes button: install what is missing, then upgrade everything (the weekly upgrade only does yt-dlp).
    pub fn install_tools(
        self: &Arc<Self>,
        progress: Box<dyn Fn(String) + Send + Sync>,
        done: Box<dyn FnOnce(()) + Send>,
    ) {
        if self.installing_tools.swap(true, Ordering::SeqCst) {
            done(());
            return;
        }
        // no lock here: run_install waits for the running download, which may itself call ensure_tools()
        let me = self.clone();
        std::thread::Builder::new()
            .name("install-tools".into())
            .spawn(move || {
                let say = |s: String| progress(s);
                let ok = if platform::WINDOWS {
                    Some(me.windows_tools(&TOOLS.map(String::from), true, &say))
                } else {
                    me.brew_tools(&say)
                };
                if let Some(ok) = ok {
                    // None: no Homebrew, brew_tools said why
                    if ok {
                        upgraded_now();
                    }
                    say(if ok && missing_tools().is_empty() {
                        t("Listo: todo instalado y al día ✓")
                    } else {
                        t("No se pudo completar. Mira el registro (menú del ícono → Ver registro).")
                    });
                }
                me.installing_tools.store(false, Ordering::SeqCst);
                done(());
            })
            .ok();
    }

    /// macOS half of `install_tools`: Homebrew itself when it is not there, then the missing tools, then the
    /// upgrades. None when there is no Homebrew and it could not be installed (the user was told).
    fn brew_tools(&self, say: &dyn Fn(String)) -> Option<bool> {
        let mut brew = find_brew();
        if brew.is_none() {
            let (found, cancelled) = install_homebrew(say);
            brew = found;
            if brew.is_none() && cancelled {
                say(t("No se instaló nada: hace falta tu contraseña para instalar Homebrew."));
            } else if brew.is_none() {
                // last resort: the official script in Terminal
                open_setup_command();
                say(t("No se pudo instalar Homebrew desde aquí: se abrió el instalador en Terminal."));
            }
        }
        let brew = brew?;
        let mut ok = true;
        let missing = missing_tools();
        if !missing.is_empty() {
            say(lang::f("Instalando %s… (la cola espera)", &[&missing.join(", ")]));
            ok = self.brew_install(&brew, &missing);
        }
        Some(self.upgrade_tools(&brew, &TOOLS.map(String::from), say) & ok)
    }

    /// Windows: yt-dlp and gallery-dl go into the app's venv with pip (Python from winget if there is none);
    /// ffmpeg and deno come from winget. With upgrade, everything already there is updated too.
    fn windows_tools(&self, tools: &[String], upgrade: bool, say: &dyn Fn(String)) -> bool {
        let Some(venv) = platform::venv() else { return false };
        let mut ok = true;
        let venv_tools: Vec<String> = tools.iter().filter(|t| platform::in_venv(t)).cloned().collect();
        if !venv_tools.is_empty() {
            if !platform::venv_python(&venv).is_file() {
                let Some(python) = self.python_or_install_it(say) else { return false };
                say(t("Preparando yt-dlp y gallery-dl…"));
                let cmd = vec![python, "-m".into(), "venv".into(), venv.to_string_lossy().into_owned()];
                ok = self.run_install(&cmd, &format!("python -m venv {}", venv.display()));
            }
            if ok {
                ok = self.pip(&venv, &venv_tools, upgrade, say);
            }
        }
        let winget_tools: Vec<String> = tools.iter().filter(|t| platform::winget_id(t).is_some()).cloned().collect();
        ok &= self.winget(&winget_tools, upgrade, say);
        ok && tools.iter().all(|t| find_bin(t).is_some())
    }

    /// A Python to create the tools' venv with, installed through winget when there is none.
    fn python_or_install_it(&self, say: &dyn Fn(String)) -> Option<String> {
        if let Some(p) = find_python() {
            return Some(p);
        }
        say(t("Instalando Python… (la cola espera)"));
        let winget = find_winget();
        if let Some(w) = &winget {
            self.run_install(
                &platform::winget_install(w, platform::winget_id("python").unwrap()),
                "winget install python",
            );
        }
        let python = find_python();
        if python.is_none() {
            crate::log::write(format!(
                "No Python to create the tools venv (winget {})",
                if winget.is_none() { "missing" } else { "failed" }
            ));
        }
        python
    }

    /// yt-dlp and gallery-dl into the venv: the missing ones, or all of them when upgrading.
    fn pip(&self, venv: &Path, tools: &[String], upgrade: bool, say: &dyn Fn(String)) -> bool {
        let need: Vec<&str> = tools.iter().filter(|t| upgrade || find_bin(t).is_none()).map(String::as_str).collect();
        if need.is_empty() {
            return true;
        }
        let names = need.join(", ");
        say(if upgrade {
            lang::f("Actualizando %s… (la cola espera)", &[&names])
        } else {
            lang::f("Instalando %s… (la cola espera)", &[&names])
        });
        let what = format!("pip {}{need:?}", if upgrade { "upgrade " } else { "install " });
        self.run_install(&platform::pip_install(venv, upgrade, &need), &what)
    }

    /// The tools winget brings: installs the missing ones and, when upgrading, upgrades the rest. True = all there.
    fn winget(&self, tools: &[String], upgrade: bool, say: &dyn Fn(String)) -> bool {
        if tools.is_empty() {
            return true;
        }
        let missing: Vec<&String> = tools.iter().filter(|t| find_bin(t).is_none()).collect();
        let Some(winget) = find_winget() else {
            if !missing.is_empty() {
                crate::log::write(format!("winget is missing: cannot install {missing:?}"));
            }
            return missing.is_empty();
        };
        let mut ok = true;
        for tool in tools {
            let is_missing = missing.contains(&tool);
            if !is_missing && !upgrade {
                continue;
            }
            say(if is_missing {
                lang::f("Instalando %s… (la cola espera)", &[tool])
            } else {
                lang::f("Actualizando %s… (la cola espera)", &[tool])
            });
            let id = platform::winget_id(tool).unwrap();
            // "no newer version" is a non-zero exit too, so an upgrade only fails if the tool is gone
            let cmd =
                if is_missing { platform::winget_install(&winget, id) } else { platform::winget_upgrade(&winget, id) };
            self.run_install(&cmd, &format!("winget {}{id}", if is_missing { "install " } else { "upgrade " }));
            ok &= find_bin(tool).is_some();
        }
        ok
    }

    /// Sites change often and old yt-dlp versions stop working: upgrade it silently once a week.
    pub fn upgrade_yt_dlp_if_stale(&self) {
        let last: i64 = settings::load().get(UPGRADED_AT).and_then(|v| v.parse().ok()).unwrap_or(0);
        if now_ms() - last < UPGRADE_EVERY_MS {
            return;
        }
        if platform::WINDOWS {
            let Some(venv) = platform::venv() else { return };
            if !platform::venv_python(&venv).is_file() {
                return;
            }
            if self.run_install(
                &platform::pip_install(&venv, true, &["yt-dlp", "gallery-dl"]),
                "pip upgrade yt-dlp gallery-dl",
            ) {
                upgraded_now();
            }
            return;
        }
        let Some(brew) = find_brew() else { return };
        if find_bin("yt-dlp").is_none() {
            return;
        }
        if find_bin("gallery-dl").is_none() {
            self.ensure_tools();
        }
        // both track sites that change often
        if self.upgrade_tools(&brew, &["yt-dlp".into(), "gallery-dl".into()], &|_| {}) {
            upgraded_now();
        }
    }

    fn upgrade_tools(&self, brew: &str, tools: &[String], say: &dyn Fn(String)) -> bool {
        let names = tools.join(", ");
        say(t("Buscando actualizaciones… (la cola sigue)"));
        let base = brew_command(brew, &[]);
        upgrade_steps(&base, tools, &mut |cmd: &[String], hold: bool, out: &mut dyn FnMut(&str)| {
            let at = cmd.iter().position(|c| c == brew).map_or(0, |i| i + 1);
            let what = cmd[at..].join(" ");
            if cmd.iter().any(|c| c == "fetch") {
                say(lang::f("Bajando actualizaciones de %s… (la cola sigue)", &[&names]));
            }
            if hold {
                say(lang::f("Actualizando %s… (la cola espera)", &[&names]));
                return self.run_install(cmd, &what);
            }
            run_logged(cmd, &what, out)
        })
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

    /// Pixiv needs a one-time OAuth login: gallery-dl walks the user through it in a terminal and caches the
    /// token. Opened by the first Pixiv download that fails for lack of a token (once per session).
    pub fn connect_pixiv(self: &Arc<Self>) {
        if self.pixiv_login_opened.swap(true, Ordering::SeqCst) {
            return;
        }
        let Some(gallery_dl) = find_bin("gallery-dl") else {
            self.ui.notify("InstaTray", &t("gallery-dl todavía no está instalado; vuelve a intentarlo en un minuto"));
            let me = self.clone();
            std::thread::spawn(move || me.ensure_tools());
            return;
        };
        let opened = if platform::WINDOWS {
            let title = t("InstaTray - conectar Pixiv");
            proc::start(&platform::console_command(&title, &[&gallery_dl, "oauth:pixiv"]), &tool_environment())
        } else {
            // the title goes inside '…' in a shell line inside an AppleScript string: no quotes in its translations
            let script = format!(
                "tell application \"Terminal\"\n activate\n do script \"clear; echo '{}'; {gallery_dl} oauth:pixiv\"\nend tell",
                t("InstaTray: conectar Pixiv (solo una vez)")
            );
            proc::start(&platform::strings(&["osascript", "-e", &script]), &[])
        };
        crate::log::write(format!(
            "{} a terminal for gallery-dl oauth:pixiv",
            if opened { "Opened" } else { "ERROR opening" }
        ));
    }
}

/// Download tools not found, empty when all are there.
pub fn missing_tools() -> Vec<String> {
    TOOLS.iter().filter(|t| find_bin(t).is_none()).map(ToString::to_string).collect()
}

fn upgraded_now() {
    settings::save(UPGRADED_AT, Some(&now_ms().to_string()));
}

/// How `upgrade_steps` runs each brew command; out receives its output lines.
pub type BrewRunner<'a> = dyn FnMut(&[String], bool, &mut dyn FnMut(&str)) -> bool + 'a;

/// Upgrades without stopping the queue for the slow part (a bottle can take many minutes): the index refresh and
/// the downloads run with the queue going, and it only waits for "brew upgrade", which then just swaps the files.
/// Nothing outdated: it never waits. Failing to download leaves the tools as they are.
pub fn upgrade_steps(brew: &[String], tools: &[String], run: &mut BrewRunner) -> bool {
    let with = |args: &[&str], more: &[String]| {
        let mut c = brew.to_vec();
        c.extend(args.iter().map(ToString::to_string));
        c.extend(more.iter().cloned());
        c
    };
    run(&with(&["update"], &[]), false, &mut |_| {}); // a failed refresh can still work from the last index
    let mut outdated = Vec::new();
    if !run(&with(&["outdated", "--quiet", "--formula"], &[]), false, &mut |l| outdated.push(l.trim().to_string())) {
        return false;
    }
    let stale: Vec<String> = tools.iter().filter(|t| outdated.contains(t)).cloned().collect();
    if stale.is_empty() {
        return true;
    }
    // not "fetch --deps": it also brings build dependencies (llvm, rust… hundreds of MB that upgrade never uses)
    let mut fetch = stale.clone();
    run(&with(&["deps"], &stale), false, &mut |l| {
        let l = l.trim().to_string();
        if outdated.contains(&l) {
            fetch.push(l); // upgrade replaces these too
        }
    });
    run(&with(&["fetch"], &fetch), false, &mut |_| {}) && run(&with(&["upgrade"], &stale), true, &mut |_| {})
}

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
    let mut c = proc::command(cmd, &env);
    c.stdin(Stdio::null());
    let (reader, writer) = match std::io::pipe() {
        Ok(p) => p,
        Err(e) => {
            crate::log::write(format!("{}{what}: {e}", tag.3));
            return false;
        }
    };
    let Ok(w2) = writer.try_clone() else { return false };
    c.stdout(writer).stderr(w2);
    let mut child = match c.spawn() {
        Ok(ch) => ch,
        Err(e) => {
            crate::log::write(format!("{}{what}: {e}", tag.3));
            return false;
        }
    };
    drop(c); // closes our copies of the pipe's writing end
    let started = Instant::now();
    for line in BufReader::new(reader).lines() {
        let Ok(line) = line else { break };
        crate::log::write(format!("{}{line}", tag.1));
        out(&line);
        if started.elapsed() > Duration::from_mins(20) {
            let _ = child.kill();
            break;
        }
    }
    let exit = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
    crate::log::write(format!("{}{what} -> exit {exit}", tag.2));
    exit == 0
}

/// winget.exe is an app-execution alias under WindowsApps: a link that ordinary file checks may not see.
fn find_winget() -> Option<String> {
    if let Some(b) = find_bin("winget") {
        return Some(b);
    }
    let local = std::env::var_os("LOCALAPPDATA")?;
    let alias = PathBuf::from(local).join("Microsoft").join("WindowsApps").join("winget.exe");
    std::fs::symlink_metadata(&alias).is_ok().then(|| alias.to_string_lossy().into_owned())
}

/// A real Python 3 to create the venv (never the Microsoft Store shortcut in WindowsApps).
fn find_python() -> Option<String> {
    platform::python_candidates(platform::home(), &platform::env_map())
        .into_iter()
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
}

fn find_brew() -> Option<String> {
    ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
        .iter()
        .find(|b| is_executable(Path::new(b)))
        .map(ToString::to_string)
}

/// Homebrew on /opt/homebrew refuses installs from a process running under Rosetta.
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

/// Installs Homebrew from its official .pkg (latest GitHub release). macOS asks for the administrator password
/// in its own dialog, so no Terminal is needed. Returns the brew path, and whether the user cancelled.
fn install_homebrew(say: &dyn Fn(String)) -> (Option<String>, bool) {
    say(t("Descargando Homebrew…"));
    let curl = |args: &[&str]| {
        let mut cmd = platform::strings(&["/usr/bin/curl", "-fsSL", "--connect-timeout", "20"]);
        cmd.extend(args.iter().map(ToString::to_string));
        proc::run(&cmd, &[])
    };
    let json = match curl(&[
        "-H",
        "Accept: application/vnd.github+json",
        "https://api.github.com/repos/Homebrew/brew/releases/latest",
    ]) {
        Ok(o) if o.ok() => o.text,
        other => {
            crate::log::write(format!("ERROR installing Homebrew: release list -> {:?}", other.map(|o| o.exit)));
            return (None, false);
        }
    };
    let Some(url) = homebrew_pkg_url(&json) else {
        crate::log::write("Homebrew .pkg not found in the latest release");
        return (None, false);
    };
    let pkg = std::env::temp_dir().join(format!("Homebrew-{}.pkg", std::process::id()));
    let pkg_s = pkg.to_string_lossy().into_owned();
    let got = curl(&["-o", &pkg_s, &url]);
    if !got.as_ref().is_ok_and(proc::Output::ok) {
        crate::log::write(format!("Homebrew .pkg download -> {:?}", got.map(|o| o.exit)));
        let _ = std::fs::remove_file(&pkg);
        return (None, false);
    }
    say(t("Instalando Homebrew… macOS te pedirá tu contraseña."));
    let script = format!(
        "do shell script \"/usr/sbin/installer -pkg \" & quoted form of \"{}\" & \" -target /\" with administrator privileges",
        platform::apple_script_text(&pkg_s)
    );
    let r = proc::run(&platform::strings(&["osascript", "-e", &script]), &[]);
    let _ = std::fs::remove_file(&pkg);
    let (exit, out) = match r {
        Ok(o) => (o.exit, o.text.trim().to_string()),
        Err(e) => (-1, e.to_string()),
    };
    crate::log::write(format!(
        "Homebrew .pkg install -> exit {exit}{}",
        if out.is_empty() { String::new() } else { format!(": {out}") }
    ));
    let cancelled = exit != 0 && (out.contains("-128") || out.to_lowercase().contains("cancel"));
    (find_brew(), cancelled)
}

/// The Homebrew.pkg asset of a GitHub release JSON; only github.com downloads are accepted.
pub fn homebrew_pkg_url(release_json: &str) -> Option<String> {
    let re = regex::Regex::new(
        r#""browser_download_url"\s*:\s*"(https://github\.com/Homebrew/brew/releases/download/[^"]+\.pkg)""#,
    )
    .unwrap();
    re.captures(release_json).map(|c| c[1].to_string())
}

/// setup.command sits in the bundle's Resources; it installs Homebrew (asks for the password) in Terminal.
fn open_setup_command() {
    let Some(setup) =
        std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("../Resources/setup.command")))
    else {
        return;
    };
    let ok = proc::start(&platform::strings(&["open", "-a", "Terminal", &setup.to_string_lossy()]), &[]);
    crate::log::write(format!("{}{}", if ok { "Opened " } else { "ERROR opening " }, setup.display()));
}

/// The interpreter in the Homebrew formula's shebang (its private venv), or the app's venv on Windows.
pub fn library_python(tool: &str) -> Option<String> {
    if platform::WINDOWS {
        let python = platform::venv_python(&platform::venv()?);
        return python.is_file().then(|| python.to_string_lossy().into_owned());
    }
    probe::shebang_python(find_bin(tool).as_deref())
}

fn is_executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

pub fn find_bin(name: &str) -> Option<String> {
    for dir in platform::bin_dirs() {
        for file in platform::exe_names(platform::WINDOWS, name) {
            let p = dir.join(file);
            if is_executable(&p) {
                return Some(p.to_string_lossy().into_owned());
            }
        }
    }
    None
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkg_url_only_from_github() {
        let json = r#"{"assets":[{"browser_download_url": "https://github.com/Homebrew/brew/releases/download/4.6.0/Homebrew-4.6.0.pkg"}]}"#;
        assert_eq!(
            homebrew_pkg_url(json).as_deref(),
            Some("https://github.com/Homebrew/brew/releases/download/4.6.0/Homebrew-4.6.0.pkg")
        );
        assert_eq!(homebrew_pkg_url(r#"{"browser_download_url":"https://evil.example/Homebrew.pkg"}"#), None);
    }

    /// Ported from `ToolSetupTest`: nothing outdated never holds the queue; fetch brings outdated deps, never --deps.
    #[test]
    fn upgrade_steps_hold_only_for_upgrade() {
        let brew = vec!["brew".to_string()];
        let tools: Vec<String> = ["yt-dlp", "ffmpeg"].map(String::from).to_vec();
        let mut ran: Vec<(String, bool)> = Vec::new();
        let ok = upgrade_steps(&brew, &tools, &mut |cmd: &[String], hold: bool, out: &mut dyn FnMut(&str)| {
            let line = cmd.join(" ");
            if line.contains("outdated") {
                out("yt-dlp");
                out("python@3.13");
            }
            if line.contains("deps") {
                out("python@3.13");
                out("deno");
            }
            ran.push((line, hold));
            true
        });
        assert!(ok);
        let lines: Vec<&str> = ran.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(
            lines,
            [
                "brew update",
                "brew outdated --quiet --formula",
                "brew deps yt-dlp",
                "brew fetch yt-dlp python@3.13",
                "brew upgrade yt-dlp"
            ]
        );
        assert_eq!(ran.iter().filter(|(_, h)| *h).count(), 1);
        assert!(ran.last().unwrap().1);

        let mut held = false;
        assert!(upgrade_steps(&brew, &tools, &mut |_: &[String], hold: bool, _: &mut dyn FnMut(&str)| {
            held |= hold;
            true
        }));
        assert!(!held);
    }
}
