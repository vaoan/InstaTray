//! The choices as the back uses them: the shared crate's prefs.rs (re-exported: the values, their keys and
//! defaults, the setters, `Prefs::apply` for the front's "set") plus what only the back does with them: where a
//! site's videos go and at what quality (`BackPrefs`), and `follow`: the language and the log line of each change.

pub use instatray_shared::prefs::*;

use crate::lang;
use crate::names;
use instatray_engine::{Quality, Site};
use std::path::PathBuf;
use std::sync::Arc;

pub trait BackPrefs {
    /// Folder for a site's videos.
    fn out_dir(&self, site: Site) -> PathBuf;

    /// The cap a download of this site uses: its own, else the general one.
    fn quality_for(&self, site: Site) -> Quality;
}

impl BackPrefs for Prefs {
    fn out_dir(&self, site: Site) -> PathBuf {
        let dir = self.videos_dir();
        if self.subfolders() {
            dir.join(names::folder_name(site))
        } else {
            dir
        }
    }

    fn quality_for(&self, site: Site) -> Quality {
        self.site_quality(site).unwrap_or_else(|| self.quality())
    }
}

/// From now on (at the back's start): the saved language takes effect, and so does every later choice of one
/// (the tray menu relabels itself), and each change worth it gets its line in the log.
pub fn follow(prefs: &Arc<Prefs>) {
    follow_with(prefs, lang::set);
}

/// `follow`, the language applied by `set_language`: `lang::set` in the app, a recorder in the tests (the language
/// is process-wide: a test setting it would change other tests' texts).
fn follow_with(prefs: &Arc<Prefs>, set_language: impl Fn(lang::Choice) + Send + Sync + 'static) {
    set_language(prefs.language());
    let weak = Arc::downgrade(prefs);
    prefs.on_change(move |k| {
        let Some(p) = weak.upgrade() else { return };
        if k == key::LANGUAGE {
            set_language(p.language());
        }
        if let Some(line) = log_line(&p, k) {
            crate::log::write(line);
        }
    });
}

/// What the log says of a change, None for the choices it doesn't mention.
fn log_line(p: &Prefs, k: &str) -> Option<String> {
    Some(match k {
        key::NOTIFICATIONS => format!("Notifications {}", on_off(p.notifications())),
        key::NOTIFY_DONE => format!("Finished-download notifications {}", on_off(p.notify_done())),
        key::SUBFOLDERS => format!("Subfolders {}", on_off(p.subfolders())),
        key::EMBEDS => format!("Embedded-video pages {}", on_off(p.embeds())),
        key::VIDEOS_DIR => format!("Videos folder -> {}", p.videos_dir().display()),
        _ => match key::split(k)? {
            (key::SITE, site) => format!("Site {} {}", site.name(), on_off(p.site_on(site))),
            (key::COOKIES, site) => format!(
                "Cookies of {} -> {}",
                site.name(),
                p.chosen_cookies(site).map_or_else(|| "Downloads".into(), |f| f.display().to_string())
            ),
            _ => return None,
        },
    })
}

/// settings.properties keys only the back keeps (not choices: the front never sees them).
pub mod back_key {
    /// When the site tools were last upgraded, ms since the epoch (its old name stays: it covers both tools now).
    pub const UPGRADED_AT: &str = "ytdlpUpgradedAt";
}

/// When the site tools were last upgraded (ms since the epoch), 0 = never; kept in the back's store.
pub fn upgraded_at(store: &dyn Store) -> i64 {
    store.load().get(back_key::UPGRADED_AT).and_then(|v| v.parse().ok()).unwrap_or(0)
}

pub fn set_upgraded_at(store: &dyn Store, ms: i64) {
    store.save(back_key::UPGRADED_AT, Some(&ms.to_string()));
}

/// "on" / "off", as the log says a switch went.
pub fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::Mutex;

    #[test]
    fn the_last_upgrade_is_kept_in_the_store() {
        let store = crate::testkit::Kept::default();
        assert_eq!(upgraded_at(&store), 0, "never");
        set_upgraded_at(&store, 42);
        assert_eq!(upgraded_at(&store), 42);
    }

    #[test]
    fn qualities_by_site() {
        let mut start = Props::new();
        start.insert(key::QUALITY.into(), Quality::P1080.name().into());
        start.insert(key::of(key::QUALITY, Site::YOUTUBE), Quality::P720.name().into());
        let p = Prefs::memory(start);
        assert_eq!(p.quality_for(Site::YOUTUBE), Quality::P720);
        assert_eq!(p.quality_for(Site::TIKTOK), Quality::P1080);
    }

    #[test]
    fn follow_applies_the_language() {
        let mut start = Props::new();
        start.insert(key::LANGUAGE.into(), "en".into());
        let p = Arc::new(Prefs::memory(start));
        let applied = Arc::new(Mutex::new(Vec::new()));
        let a = applied.clone();
        follow_with(&p, move |c| a.lock().unwrap().push(c));
        assert_eq!(*applied.lock().unwrap(), [lang::Choice::En], "the saved one at once");
        // only language changes (these two write no log line: the log is process-wide too)
        p.set_sort(crate::query::Sort::TITLE);
        p.set_language(lang::Choice::Es);
        p.apply(key::LANGUAGE, Some("system"));
        assert_eq!(*applied.lock().unwrap(), [lang::Choice::En, lang::Choice::Es, lang::Choice::System]);
    }

    #[test]
    fn folders_and_log_lines() {
        let p = Prefs::memory(Props::new());
        p.set_videos_dir(Path::new("/v"));
        assert_eq!(p.out_dir(Site::X), PathBuf::from("/v"));
        p.set_subfolders(true);
        assert_eq!(p.out_dir(Site::OTHER), Path::new("/v").join("Otros sitios"));
        assert_eq!(log_line(&p, key::SUBFOLDERS).as_deref(), Some("Subfolders on"));
        assert_eq!(log_line(&p, key::VIDEOS_DIR).as_deref(), Some("Videos folder -> /v"));
        assert_eq!(log_line(&p, &key::of(key::SITE, Site::KICK)).as_deref(), Some("Site KICK on"));
        assert_eq!(log_line(&p, &key::of(key::COOKIES, Site::X)).as_deref(), Some("Cookies of X -> Downloads"));
        assert_eq!((log_line(&p, key::FAST), log_line(&p, &key::of(key::QUALITY, Site::X))), (None, None));
    }
}
