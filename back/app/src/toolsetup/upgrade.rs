//! Keeping the tools up to date: the weekly silent upgrade of yt-dlp and gallery-dl, and the upgrade half of the
//! Ajustes button, without stopping the queue for the slow part.

use super::locate::find_brew;
use super::{brew_command, find_bin, installing, names, run_logged, ToolSetup, SITE_TOOLS};
use crate::message::Message;
use crate::platform;
use crate::settings;
use crate::time::now_ms;
use std::sync::Arc;

const UPGRADE_EVERY_MS: i64 = 7 * 24 * 3600 * 1000;
/// settings.properties key of the last successful upgrade (its old name stays: it covers both tools now).
const UPGRADED_AT: &str = "ytdlpUpgradedAt";

impl ToolSetup {
    /// At start, off the caller's thread: installs what is missing, then the weekly upgrade.
    pub fn start_maintenance(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::Builder::new()
            .name("maintenance".into())
            .spawn(move || {
                me.ensure_tools();
                me.upgrade_tools_if_stale();
            })
            .ok();
    }

    /// Sites change often and old yt-dlp / gallery-dl versions stop working: upgrades both silently once a week
    /// (installing gallery-dl first if it went missing).
    pub fn upgrade_tools_if_stale(&self) {
        let last: i64 = settings::load().get(UPGRADED_AT).and_then(|v| v.parse().ok()).unwrap_or(0);
        if now_ms() - last < UPGRADE_EVERY_MS {
            return;
        }
        if platform::WINDOWS {
            let Some(venv) = platform::venv() else { return };
            if !platform::venv_python(&venv).is_file() {
                return;
            }
            if self.run_install(&platform::pip_install(&venv, true, &SITE_TOOLS), "pip upgrade yt-dlp gallery-dl") {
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
        if self.upgrade_tools(&brew, &names(&SITE_TOOLS), &|_| {}) {
            upgraded_now();
        }
    }

    /// `upgrade_steps` with real brew commands: the slow steps logged with the queue going, the upgrade held.
    pub(super) fn upgrade_tools(&self, brew: &str, tools: &[String], say: &dyn Fn(Message)) -> bool {
        let names = tools.join(", ");
        say(Message::new("Buscando actualizaciones… (la cola sigue)"));
        let base = brew_command(brew, &[]);
        upgrade_steps(&base, tools, &mut |cmd: &[String], hold: bool, out: &mut dyn FnMut(&str)| {
            let at = cmd.iter().position(|c| c == brew).map_or(0, |i| i + 1);
            let what = cmd[at..].join(" ");
            if cmd.iter().any(|c| c == "fetch") {
                say(Message::new("Bajando actualizaciones de %s… (la cola sigue)").arg(&names));
            }
            if hold {
                say(installing(true, &names));
                return self.run_install(cmd, &what);
            }
            run_logged(cmd, &what, out)
        })
    }
}

pub(super) fn upgraded_now() {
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

#[cfg(test)]
mod tests {
    use super::*;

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
