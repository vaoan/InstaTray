//! The choices as the back uses them: the shared crate's prefs.rs (re-exported: the values, their keys and
//! defaults, the setters) plus what only the back does with them: apply the front's "set" (`BackPrefs::apply`),
//! where a site's videos go and at what quality, and `follow`: the language and the log line of each change.

pub use instatray_shared::prefs::*;

use crate::lang;
use crate::names;
use crate::query::Sort;
use instatray_engine::{Quality, Site};
use std::path::PathBuf;
use std::sync::Arc;

pub trait BackPrefs {
    /// A choice the front made (its "set"), in settings.properties form; value None = removed. Goes through the
    /// setter, so it is saved and told to the listeners (the tray menu, the log) as if made here. Unknown keys are
    /// ignored (a newer front).
    fn apply(&self, key: &str, value: Option<&str>);

    /// Folder for a site's videos.
    fn out_dir(&self, site: Site) -> PathBuf;

    /// The cap a download of this site uses: its own, else the general one.
    fn quality_for(&self, site: Site) -> Quality;
}

impl BackPrefs for Prefs {
    fn apply(&self, k: &str, v: Option<&str>) {
        let on = value::flag(v).unwrap_or(false);
        let text = v.unwrap_or("");
        match k {
            key::WATCHING => self.set_watching(on),
            key::NOTIFICATIONS => self.set_notifications(on),
            key::SUBFOLDERS => self.set_subfolders(on),
            key::EMBEDS => self.set_embeds(on),
            key::FAST => self.set_fast(on),
            key::DETAILS => self.set_details_open(on),
            key::MAX_RETRIES => value::number(v).into_iter().for_each(|n| self.set_max_retries(n)),
            key::RETRY_DELAY_SEC => value::number(v).into_iter().for_each(|n| self.set_retry_delay_sec(n)),
            key::VIDEOS_DIR => value::path(v).into_iter().for_each(|d| self.set_videos_dir(&d)),
            key::QUALITY => self.set_quality(Quality::parse(text)),
            key::LANGUAGE => self.set_language(lang::Choice::parse(text)),
            key::APPEARANCE => self.set_appearance(Appearance::parse(text)),
            key::FRONT_AT_START => self.set_front_at_start(on),
            key::SORT => self.set_sort(Sort::parse(text)),
            _ => match key::split(k) {
                Some((key::QUALITY, site)) => self.set_site_quality(site, v.map(Quality::parse)),
                Some((key::SITE, site)) => self.set_site_on(site, value::site_on(v)),
                Some((key::COOKIES, site)) => self.set_chosen_cookies(site, value::path(v).as_deref()),
                _ => {}
            },
        }
    }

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

/// When the site tools were last upgraded (ms since the epoch), 0 = never.
pub fn upgraded_at() -> i64 {
    crate::settings::load().get(back_key::UPGRADED_AT).and_then(|v| v.parse().ok()).unwrap_or(0)
}

pub fn set_upgraded_at(ms: i64) {
    crate::settings::save(back_key::UPGRADED_AT, Some(&ms.to_string()));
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
    fn applies_what_the_front_sets() {
        let mut start = Props::new();
        start.insert("quality".into(), "P1080".into());
        start.insert("quality.YOUTUBE".into(), "P720".into());
        start.insert("site.KICK".into(), "off".into());
        let p = Prefs::memory(start);
        assert_eq!(p.quality_for(Site::YOUTUBE), Quality::P720);
        assert_eq!(p.quality_for(Site::TIKTOK), Quality::P1080);

        let heard = Arc::new(Mutex::new(Vec::new()));
        let h = heard.clone();
        p.on_change(move |k| h.lock().unwrap().push(k.to_string()));
        p.apply("watching", Some("false"));
        p.apply("maxRetries", Some("4"));
        p.apply("maxRetries", Some("x"));
        p.apply("videosDir", Some(" "));
        p.apply("quality.YOUTUBE", None);
        p.apply("site.KICK", None);
        p.apply("cookies.X", Some("/tmp/x.txt"));
        p.apply("sort", Some("TITLE"));
        p.apply("language", Some("en"));
        p.apply("nonsense", Some("1"));
        p.apply("quality.NOPE", Some("P480"));
        assert!(!p.is_watching());
        assert_eq!(p.max_retries(), 4);
        assert_eq!(p.quality_for(Site::YOUTUBE), Quality::P1080);
        assert!(p.site_on(Site::KICK));
        assert_eq!(p.chosen_cookies(Site::X), Some(PathBuf::from("/tmp/x.txt")));
        assert_eq!(p.sort(), Sort::TITLE);
        assert_eq!(p.language(), lang::Choice::En);
        assert_eq!(
            *heard.lock().unwrap(),
            ["watching", "maxRetries", "quality.YOUTUBE", "site.KICK", "cookies.X", "sort", "language"]
        );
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
        p.set_sort(Sort::TITLE);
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
        assert_eq!(log_line(&p, "site.KICK").as_deref(), Some("Site KICK on"));
        assert_eq!(log_line(&p, "cookies.X").as_deref(), Some("Cookies of X -> Downloads"));
        assert_eq!((log_line(&p, key::FAST), log_line(&p, "quality.X")), (None, None));
    }
}
