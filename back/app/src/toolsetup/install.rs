//! Installing what is missing: Homebrew formulas (and Homebrew itself) on macOS; winget and the app's venv (pip)
//! on Windows.

use super::locate::{find_brew, find_python, find_winget};
use super::{brew_command, find_bin, installing, missing_tools, names, ToolSetup, TOOLS};
use crate::hosts::{Many, Once};
use crate::lang;
use crate::message::Message;
use crate::platform;
use crate::proc;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// The only place the Homebrew installer may come from.
const HOMEBREW_RELEASE: &str = "https://api.github.com/repos/Homebrew/brew/releases/latest";

impl ToolSetup {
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
            self.notify(&lang::f("Falta %s. Abre InstaTray de nuevo para instalarlo", &[&names]));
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
            self.notify(&lang::f("No se pudo instalar %s (mira el registro)", &[&names]));
            self.ui.status("Faltan herramientas — mira el registro", &[]);
        }
        find_bin("yt-dlp").is_some()
    }

    fn brew_install(&self, brew: &str, missing: &[String]) -> bool {
        let mut cmd = brew_command(brew, &["install"]);
        cmd.extend(missing.iter().cloned());
        self.run_install(&cmd, &format!("install {missing:?}"))
    }

    /// The Ajustes button: install what is missing, then upgrade everything (the weekly upgrade only does yt-dlp
    /// and gallery-dl).
    pub fn install_tools(self: &Arc<Self>, progress: Many<Message>, done: Once<()>) {
        if self.installing_tools.swap(true, Ordering::SeqCst) {
            done(());
            return;
        }
        // no lock here: run_install waits for the running download, which may itself call ensure_tools()
        let me = self.clone();
        std::thread::Builder::new()
            .name("install-tools".into())
            .spawn(move || {
                let say = |m: Message| progress(m);
                let ok = if platform::WINDOWS {
                    Some(me.windows_tools(&names(&TOOLS), true, &say))
                } else {
                    me.brew_tools(&say)
                };
                if let Some(ok) = ok {
                    // None: no Homebrew, brew_tools said why
                    if ok {
                        super::upgrade::upgraded_now();
                    }
                    say(if ok && missing_tools().is_empty() {
                        Message::new("Listo: todo instalado y al día ✓")
                    } else {
                        Message::new("No se pudo completar. Mira el registro (menú del ícono → Ver registro).")
                    });
                }
                me.installing_tools.store(false, Ordering::SeqCst);
                done(());
            })
            .ok();
    }

    /// macOS half of `install_tools`: Homebrew itself when it is not there, then the missing tools, then the
    /// upgrades. None when there is no Homebrew and it could not be installed (the user was told).
    fn brew_tools(&self, say: &dyn Fn(Message)) -> Option<bool> {
        let mut brew = find_brew();
        if brew.is_none() {
            let (found, cancelled) = install_homebrew(say);
            brew = found;
            if brew.is_none() && cancelled {
                say(Message::new("No se instaló nada: hace falta tu contraseña para instalar Homebrew."));
            } else if brew.is_none() {
                // last resort: the official script in Terminal
                open_setup_command();
                say(Message::new("No se pudo instalar Homebrew desde aquí: se abrió el instalador en Terminal."));
            }
        }
        let brew = brew?;
        let mut ok = true;
        let missing = missing_tools();
        if !missing.is_empty() {
            say(installing(false, &missing.join(", ")));
            ok = self.brew_install(&brew, &missing);
        }
        Some(self.upgrade_tools(&brew, &names(&TOOLS), say) & ok)
    }

    /// Windows: yt-dlp and gallery-dl go into the app's venv with pip (Python from winget if there is none);
    /// ffmpeg and deno come from winget. With upgrade, everything already there is updated too.
    fn windows_tools(&self, tools: &[String], upgrade: bool, say: &dyn Fn(Message)) -> bool {
        let Some(venv) = platform::venv() else { return false };
        let mut ok = true;
        let venv_tools: Vec<String> = tools.iter().filter(|t| platform::in_venv(t)).cloned().collect();
        if !venv_tools.is_empty() {
            if !platform::venv_python(&venv).is_file() {
                let Some(python) = self.python_or_install_it(say) else { return false };
                say(Message::new("Preparando yt-dlp y gallery-dl…"));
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
    fn python_or_install_it(&self, say: &dyn Fn(Message)) -> Option<String> {
        if let Some(p) = find_python() {
            return Some(p);
        }
        say(Message::new("Instalando Python… (la cola espera)"));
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
    fn pip(&self, venv: &Path, tools: &[String], upgrade: bool, say: &dyn Fn(Message)) -> bool {
        let need: Vec<&str> = tools.iter().filter(|t| upgrade || find_bin(t).is_none()).map(String::as_str).collect();
        if need.is_empty() {
            return true;
        }
        say(installing(upgrade, &need.join(", ")));
        let what = format!("pip {}{need:?}", if upgrade { "upgrade " } else { "install " });
        self.run_install(&platform::pip_install(venv, upgrade, &need), &what)
    }

    /// The tools winget brings: installs the missing ones and, when upgrading, upgrades the rest. True = all there.
    fn winget(&self, tools: &[String], upgrade: bool, say: &dyn Fn(Message)) -> bool {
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
            say(installing(!is_missing, tool));
            let id = platform::winget_id(tool).unwrap();
            // "no newer version" is a non-zero exit too, so an upgrade only fails if the tool is gone
            let cmd =
                if is_missing { platform::winget_install(&winget, id) } else { platform::winget_upgrade(&winget, id) };
            self.run_install(&cmd, &format!("winget {}{id}", if is_missing { "install " } else { "upgrade " }));
            ok &= find_bin(tool).is_some();
        }
        ok
    }
}

/// Installs Homebrew from its official .pkg (latest GitHub release). macOS asks for the administrator password
/// in its own dialog, so no Terminal is needed. Returns the brew path, and whether the user cancelled.
fn install_homebrew(say: &dyn Fn(Message)) -> (Option<String>, bool) {
    say(Message::new("Descargando Homebrew…"));
    let Some(pkg) = download_homebrew_pkg() else { return (None, false) };
    say(Message::new("Instalando Homebrew… macOS te pedirá tu contraseña."));
    let pkg_s = pkg.to_string_lossy().into_owned();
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

/// The latest release's Homebrew.pkg in the temp folder; None (logged) when it could not be downloaded.
fn download_homebrew_pkg() -> Option<std::path::PathBuf> {
    let curl = |args: &[&str]| {
        let mut cmd = platform::strings(&["/usr/bin/curl", "-fsSL", "--connect-timeout", "20"]);
        cmd.extend(args.iter().map(ToString::to_string));
        proc::run(&cmd, &[])
    };
    let json = match curl(&["-H", "Accept: application/vnd.github+json", HOMEBREW_RELEASE]) {
        Ok(o) if o.ok() => o.text,
        other => {
            crate::log::write(format!("ERROR installing Homebrew: release list -> {:?}", other.map(|o| o.exit)));
            return None;
        }
    };
    let Some(url) = homebrew_pkg_url(&json) else {
        crate::log::write("Homebrew .pkg not found in the latest release");
        return None;
    };
    let pkg = std::env::temp_dir().join(format!("Homebrew-{}.pkg", std::process::id()));
    let got = curl(&["-o", &pkg.to_string_lossy(), &url]);
    if !got.as_ref().is_ok_and(proc::Output::ok) {
        crate::log::write(format!("Homebrew .pkg download -> {:?}", got.map(|o| o.exit)));
        let _ = std::fs::remove_file(&pkg);
        return None;
    }
    Some(pkg)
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
    let Some(setup) = platform::bundle_resource("setup.command") else { return };
    let ok = proc::start(&platform::strings(&["open", "-a", "Terminal", &setup.to_string_lossy()]), &[]);
    crate::log::write(format!("{}{}", if ok { "Opened " } else { "ERROR opening " }, setup.display()));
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

    #[test]
    fn installing_or_updating() {
        assert_eq!(installing(false, "deno").template, "Instalando %s… (la cola espera)");
        assert_eq!(installing(true, "deno").template, "Actualizando %s… (la cola espera)");
    }
}
