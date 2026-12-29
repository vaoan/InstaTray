//! Keeping the tools up to date: the weekly silent upgrade of yt-dlp and gallery-dl, and the upgrade half of the
//! Ajustes button, without stopping the queue for the slow part.

use super::locate::find_brew;
use super::{brew_command, find_bin, installing, run_logged, spawn, ToolSetup, SITE_TOOLS, YT_DLP};
use crate::message::Message;
use crate::platform;
use crate::prefs;
use crate::proc;
use crate::time::now_ms;
use std::sync::Arc;
use std::time::Duration;

/// How often the site tools are upgraded.
const UPGRADE_EVERY: Duration = Duration::from_hours(24 * 7);

impl ToolSetup {
    /// At start, off the caller's thread: installs what is missing, then the weekly upgrade.
    pub fn start_maintenance(self: &Arc<Self>) {
        let me = self.clone();
        spawn("maintenance", move || {
            me.ensure_tools();
            me.upgrade_tools_if_stale();
        });
    }

    /// Sites change often and old yt-dlp / gallery-dl versions stop working: upgrades both silently once a week
    /// (what was missing was installed just before, by `start_maintenance`).
    fn upgrade_tools_if_stale(&self) {
        let since = now_ms() - prefs::upgraded_at(self.store.as_ref());
        if since < i64::try_from(UPGRADE_EVERY.as_millis()).unwrap_or(i64::MAX) {
            return;
        }
        if platform::WINDOWS {
            let Some(venv) = platform::venv() else { return };
            if !platform::venv_python(&venv).is_file() {
                return;
            }
            if self.pip(&venv, &proc::strings(&SITE_TOOLS), true, &|_| {}) {
                self.upgraded_now();
            }
            return;
        }
        let Some(brew) = find_brew() else { return };
        if find_bin(YT_DLP).is_none() {
            return;
        }
        if self.upgrade_tools(&brew, &proc::strings(&SITE_TOOLS), &|_| {}) {
            self.upgraded_now();
        }
    }

    /// `upgrade_steps` with real brew commands: the slow steps logged with the queue going, the upgrade held. The
    /// progress names only the tools that are out of date.
    pub(super) fn upgrade_tools(&self, brew: &str, tools: &[String], say: &dyn Fn(Message)) -> bool {
        say(Message::new("Buscando actualizaciones… (la cola sigue)"));
        // of a step's formulas, the user's tools (fetch also names the dependencies that come along)
        let named = |args: &[String]| args.iter().filter(|a| tools.contains(a)).cloned().collect::<Vec<_>>().join(", ");
        upgrade_steps(tools, &mut |step: Step, args: &[String], out: &mut dyn FnMut(&str)| {
            let mut cmd = brew_command(brew, &[step.verb()]);
            cmd.extend(args.iter().cloned());
            let what = step.with(args);
            if step == Step::Fetch {
                say(Message::new("Bajando actualizaciones de %s… (la cola sigue)").arg(named(args)));
            }
            if step.holds() {
                say(installing(true, &named(args)));
                return self.run_install(&cmd, &what);
            }
            run_logged(&cmd, &what, out)
        })
    }

    /// The tools were upgraded now: the weekly upgrade counts from here.
    pub(super) fn upgraded_now(&self) {
        prefs::set_upgraded_at(self.store.as_ref(), now_ms());
    }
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

    /// "verb args…": the command after "brew", for the log.
    fn with(self, args: &[String]) -> String {
        std::iter::once(self.verb()).chain(args.iter().map(String::as_str)).collect::<Vec<_>>().join(" ")
    }

    /// Only "brew upgrade" (which just swaps the files) holds the queue.
    pub(super) fn holds(self) -> bool {
        self == Step::Upgrade
    }
}

/// How `upgrade_steps` runs each brew command (`brew <step's verb> <args>`); out receives its output lines.
pub(super) type BrewRunner<'a> = dyn FnMut(Step, &[String], &mut dyn FnMut(&str)) -> bool + 'a;

/// Upgrades without stopping the queue for the slow part (a bottle can take many minutes): the index refresh and
/// the downloads run with the queue going, and it only waits for "brew upgrade", which then just swaps the files.
/// Nothing outdated: it never waits. Failing to download leaves the tools as they are.
pub(super) fn upgrade_steps(tools: &[String], run: &mut BrewRunner) -> bool {
    run(Step::Update, &[], &mut |_| {}); // a failed refresh can still work from the last index
    let mut outdated = Vec::new();
    if !run(Step::Outdated, &proc::strings(&["--quiet", "--formula"]), &mut |l| outdated.push(l.trim().to_string())) {
        return false;
    }
    let stale: Vec<String> = tools.iter().filter(|t| outdated.contains(t)).cloned().collect();
    if stale.is_empty() {
        return true;
    }
    // not "fetch --deps": it also brings build dependencies (llvm, rust… hundreds of MB that upgrade never uses)
    let mut fetch = stale.clone();
    run(Step::Deps, &stale, &mut |l| {
        let l = l.trim().to_string();
        if outdated.contains(&l) {
            fetch.push(l); // upgrade replaces these too
        }
    });
    run(Step::Fetch, &fetch, &mut |_| {}) && run(Step::Upgrade, &stale, &mut |_| {})
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ported from `ToolSetupTest`: nothing outdated never holds the queue; fetch brings outdated deps, never --deps.
    #[test]
    fn upgrade_steps_hold_only_for_upgrade() {
        let tools = proc::strings(&["yt-dlp", "ffmpeg"]);
        let mut ran: Vec<(String, bool)> = Vec::new();
        let ok = upgrade_steps(&tools, &mut |step: Step, args: &[String], out: &mut dyn FnMut(&str)| {
            let hold = step.holds();
            let line = step.with(args);
            if step == Step::Outdated {
                out("yt-dlp");
                out("python@3.13");
            }
            if step == Step::Deps {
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
            ["update", "outdated --quiet --formula", "deps yt-dlp", "fetch yt-dlp python@3.13", "upgrade yt-dlp"]
        );
        assert_eq!(ran.iter().filter(|(_, h)| *h).count(), 1);
        assert!(ran.last().unwrap().1);

        let mut held = false;
        assert!(upgrade_steps(&tools, &mut |step: Step, _: &[String], _: &mut dyn FnMut(&str)| {
            held |= step.holds();
            true
        }));
        assert!(!held);
    }
}
