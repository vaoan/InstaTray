//! Keeping the tools up to date: the weekly silent upgrade of yt-dlp and gallery-dl, and the upgrade half of the
//! Ajustes button, without stopping the queue for the slow part.

use super::locate::find_brew;
use super::{brew_command, find_bin, installing, owned, run_logged, ToolSetup, GALLERY_DL, SITE_TOOLS, YT_DLP};
use crate::message::Message;
use crate::platform;
use crate::prefs;
use crate::time::now_ms;
use std::sync::Arc;
use std::time::Duration;

/// How often the site tools are upgraded.
const UPGRADE_EVERY: Duration = Duration::from_hours(24 * 7);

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
        let since = now_ms() - prefs::upgraded_at();
        if since < i64::try_from(UPGRADE_EVERY.as_millis()).unwrap_or(i64::MAX) {
            return;
        }
        if platform::WINDOWS {
            let Some(venv) = platform::venv() else { return };
            if !platform::venv_python(&venv).is_file() {
                return;
            }
            if self.pip(&venv, &owned(&SITE_TOOLS), true, &|_| {}) {
                upgraded_now();
            }
            return;
        }
        let Some(brew) = find_brew() else { return };
        if find_bin(YT_DLP).is_none() {
            return;
        }
        if find_bin(GALLERY_DL).is_none() {
            self.ensure_tools();
        }
        if self.upgrade_tools(&brew, &owned(&SITE_TOOLS), &|_| {}) {
            upgraded_now();
        }
    }

    /// `upgrade_steps` with real brew commands: the slow steps logged with the queue going, the upgrade held.
    pub(super) fn upgrade_tools(&self, brew: &str, tools: &[String], say: &dyn Fn(Message)) -> bool {
        let names = tools.join(", ");
        say(Message::new("Buscando actualizaciones… (la cola sigue)"));
        let base = brew_command(brew, &[]);
        upgrade_steps(&base, tools, &mut |step: Step, cmd: &[String], out: &mut dyn FnMut(&str)| {
            let at = cmd.iter().position(|c| c == brew).map_or(0, |i| i + 1);
            let what = cmd[at..].join(" ");
            if step == Step::Fetch {
                say(Message::new("Bajando actualizaciones de %s… (la cola sigue)").arg(&names));
            }
            if step.holds() {
                say(installing(true, &names));
                return self.run_install(cmd, &what);
            }
            run_logged(cmd, &what, out)
        })
    }
}

pub(super) fn upgraded_now() {
    prefs::set_upgraded_at(now_ms());
}

/// The brew commands of an upgrade, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Update,
    Outdated,
    Deps,
    Fetch,
    Upgrade,
}

impl Step {
    fn verb(self) -> &'static str {
        match self {
            Step::Update => "update",
            Step::Outdated => "outdated",
            Step::Deps => "deps",
            Step::Fetch => "fetch",
            Step::Upgrade => "upgrade",
        }
    }

    /// Only "brew upgrade" (which just swaps the files) holds the queue.
    pub(super) fn holds(self) -> bool {
        self == Step::Upgrade
    }
}

/// How `upgrade_steps` runs each brew command; out receives its output lines.
pub(super) type BrewRunner<'a> = dyn FnMut(Step, &[String], &mut dyn FnMut(&str)) -> bool + 'a;

/// Upgrades without stopping the queue for the slow part (a bottle can take many minutes): the index refresh and
/// the downloads run with the queue going, and it only waits for "brew upgrade", which then just swaps the files.
/// Nothing outdated: it never waits. Failing to download leaves the tools as they are.
pub(super) fn upgrade_steps(brew: &[String], tools: &[String], run: &mut BrewRunner) -> bool {
    let with = |step: Step, args: &[&str], more: &[String]| {
        let mut c = brew.to_vec();
        c.push(step.verb().to_string());
        c.extend(args.iter().map(ToString::to_string));
        c.extend(more.iter().cloned());
        c
    };
    run(Step::Update, &with(Step::Update, &[], &[]), &mut |_| {}); // a failed refresh can still work from the last index
    let mut outdated = Vec::new();
    let listed = with(Step::Outdated, &["--quiet", "--formula"], &[]);
    if !run(Step::Outdated, &listed, &mut |l| outdated.push(l.trim().to_string())) {
        return false;
    }
    let stale: Vec<String> = tools.iter().filter(|t| outdated.contains(t)).cloned().collect();
    if stale.is_empty() {
        return true;
    }
    // not "fetch --deps": it also brings build dependencies (llvm, rust… hundreds of MB that upgrade never uses)
    let mut fetch = stale.clone();
    run(Step::Deps, &with(Step::Deps, &[], &stale), &mut |l| {
        let l = l.trim().to_string();
        if outdated.contains(&l) {
            fetch.push(l); // upgrade replaces these too
        }
    });
    run(Step::Fetch, &with(Step::Fetch, &[], &fetch), &mut |_| {})
        && run(Step::Upgrade, &with(Step::Upgrade, &[], &stale), &mut |_| {})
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
        let ok = upgrade_steps(&brew, &tools, &mut |step: Step, cmd: &[String], out: &mut dyn FnMut(&str)| {
            let hold = step.holds();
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
        assert!(upgrade_steps(&brew, &tools, &mut |step: Step, _: &[String], _: &mut dyn FnMut(&str)| {
            held |= step.holds();
            true
        }));
        assert!(!held);
    }
}
