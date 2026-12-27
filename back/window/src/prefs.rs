//! The back's choices, as the front sees them (the front half of Prefs.java): the values come with every "state"
//! (PROTOCOL.md "prefs": settings.properties keys and values, absent = default) and a change is sent as "set"; the
//! back saves and applies it. A change shows at once here, before the back's next state confirms it.

use instatray::lang;
use instatray::prefs::{self, Appearance, Values};
use instatray::query::Sort;
use instatray::settings::Props;
use instatray_engine::{Quality, Site};
use std::path::PathBuf;
use std::sync::RwLock;

/// How a change reaches the back: key, value (None = back to the default).
pub type Sender = Box<dyn Fn(&str, Option<&str>) + Send + Sync>;

pub struct Prefs {
    shown: RwLock<Shown>,
    send: Sender,
}

/// The back's choices as they came (settings.properties form) and as read with the back's own defaults.
struct Shown {
    props: Props,
    v: Values,
}

impl Shown {
    fn new(props: Props) -> Shown {
        let mut v = prefs::read(&props);
        // never in the back's file (every start watches), but in every state
        v.watching = props.get("watching").is_none_or(|w| w.eq_ignore_ascii_case("true"));
        Shown { props, v }
    }
}

impl Prefs {
    pub fn new(start: Props, send: Sender) -> Prefs {
        Prefs { shown: RwLock::new(Shown::new(start)), send }
    }

    /// The values of a newer state.
    pub fn refresh(&self, props: Props) {
        *self.shown.write().unwrap() = Shown::new(props);
    }

    pub fn get(&self, key: &str) -> Option<String> {
        self.shown.read().unwrap().props.get(key).cloned()
    }

    fn value<T>(&self, f: impl FnOnce(&Values) -> T) -> T {
        f(&self.shown.read().unwrap().v)
    }

    /// Any choice in settings.properties form (PROTOCOL.md "Settings"); None removes it (back to the default).
    pub fn set(&self, key: &str, value: Option<&str>) {
        {
            let mut shown = self.shown.write().unwrap();
            let mut props = std::mem::take(&mut shown.props);
            match value {
                Some(v) => props.insert(key.to_string(), v.to_string()),
                None => props.remove(key),
            };
            *shown = Shown::new(props);
        }
        (self.send)(key, value);
    }

    fn set_flag(&self, key: &str, on: bool) {
        self.set(key, Some(if on { "true" } else { "false" }));
    }

    // ------------------------------------------------------------ read with the back's defaults (prefs.rs read())

    pub fn is_watching(&self) -> bool {
        self.value(|v| v.watching)
    }

    pub fn set_watching(&self, on: bool) {
        self.set_flag("watching", on);
    }

    pub fn notifications(&self) -> bool {
        self.value(|v| v.notifications)
    }

    pub fn subfolders(&self) -> bool {
        self.value(|v| v.subfolders)
    }

    pub fn embeds(&self) -> bool {
        self.value(|v| v.embeds)
    }

    pub fn fast(&self) -> bool {
        self.value(|v| v.fast)
    }

    pub fn details_open(&self) -> bool {
        self.value(|v| v.details_open)
    }

    pub fn set_details_open(&self, open: bool) {
        self.set_flag("details", open);
    }

    pub fn front_at_start(&self) -> bool {
        self.value(|v| v.front_at_start)
    }

    pub fn max_retries(&self) -> u32 {
        self.value(|v| v.max_retries)
    }

    pub fn retry_delay_sec(&self) -> u32 {
        self.value(|v| v.retry_delay_sec)
    }

    pub fn quality(&self) -> Quality {
        self.value(|v| v.quality)
    }

    /// The site's own cap, None when it follows the general one.
    pub fn site_quality(&self, site: Site) -> Option<Quality> {
        self.value(|v| v.site_qualities.get(site.name()).copied())
    }

    pub fn site_on(&self, site: Site) -> bool {
        self.value(|v| !v.sites_off.contains(site.name()))
    }

    pub fn chosen_cookies(&self, site: Site) -> Option<PathBuf> {
        self.value(|v| v.chosen_cookies.get(site.name()).cloned())
    }

    pub fn set_chosen_cookies(&self, site: Site, file: Option<&std::path::Path>) {
        let value = file.map(|f| f.to_string_lossy().into_owned());
        self.set(&format!("cookies.{}", site.name()), value.as_deref());
    }

    /// The videos folder (the back always sends it; its default when it didn't).
    pub fn videos_dir(&self) -> PathBuf {
        self.value(|v| v.videos_dir.clone())
    }

    pub fn set_videos_dir(&self, dir: &std::path::Path) {
        self.set("videosDir", Some(&dir.to_string_lossy()));
    }

    pub fn language(&self) -> lang::Choice {
        self.value(|v| v.language)
    }

    pub fn appearance(&self) -> Appearance {
        self.value(|v| v.appearance)
    }

    pub fn sort(&self) -> Sort {
        self.value(|v| v.sort)
    }

    pub fn set_sort(&self, s: Sort) {
        self.set("sort", Some(s.name()));
    }

    // ------------------------------------------------------------ Ajustes

    pub fn set_notifications(&self, on: bool) {
        self.set_flag("notifications", on);
    }

    pub fn set_subfolders(&self, on: bool) {
        self.set_flag("subfolders", on);
    }

    pub fn set_embeds(&self, on: bool) {
        self.set_flag("embeds", on);
    }

    pub fn set_fast(&self, on: bool) {
        self.set_flag("fast", on);
    }

    pub fn set_front_at_start(&self, on: bool) {
        self.set_flag("frontAtStart", on);
    }

    pub fn set_max_retries(&self, n: u32) {
        self.set("maxRetries", Some(&n.to_string()));
    }

    pub fn set_retry_delay_sec(&self, sec: u32) {
        self.set("retryDelaySec", Some(&sec.to_string()));
    }

    pub fn set_quality(&self, q: Quality) {
        self.set("quality", Some(q.name()));
    }

    /// None: back to the general one.
    pub fn set_site_quality(&self, site: Site, q: Option<Quality>) {
        self.set(&format!("quality.{}", site.name()), q.map(|q| q.name()));
    }

    /// The sites a quality applies to (yt-dlp's; gallery-dl takes the original file), as the back lists them.
    pub fn quality_sites(&self) -> Vec<Site> {
        prefs::quality_sites()
    }

    /// Off: its copied links are not downloaded (saved as "off"; on = the key removed, like the back).
    pub fn set_site_on(&self, site: Site, on: bool) {
        self.set(&format!("site.{}", site.name()), if on { None } else { Some("off") });
    }

    pub fn set_language(&self, c: lang::Choice) {
        self.set("language", Some(c.name()));
    }

    pub fn set_appearance(&self, a: Appearance) {
        self.set("appearance", Some(a.name()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn defaults_changes_and_refresh() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let s = sent.clone();
        let mut start = Props::new();
        start.insert("quality".into(), "P1080".into());
        start.insert("site.KICK".into(), "off".into());
        let p = Prefs::new(start, Box::new(move |k, v| s.lock().unwrap().push(format!("{k}={}", v.unwrap_or("null")))));
        assert!(p.is_watching() && p.notifications() && p.fast() && !p.front_at_start() && !p.details_open());
        assert_eq!((p.max_retries(), p.retry_delay_sec()), (2, 30));
        assert_eq!(p.quality(), Quality::P1080);
        assert_eq!(p.site_quality(Site::YOUTUBE), None);
        assert!(!p.site_on(Site::KICK) && p.site_on(Site::YOUTUBE));
        assert_eq!(p.sort(), Sort::NEWEST);
        p.set_watching(false);
        p.set_sort(Sort::TITLE);
        p.set_chosen_cookies(Site::X, None);
        assert!(!p.is_watching());
        assert_eq!(p.sort(), Sort::TITLE);
        assert_eq!(*sent.lock().unwrap(), ["watching=false", "sort=TITLE", "cookies.X=null"]);
        let mut newer = Props::new();
        newer.insert("details".into(), "true".into());
        p.refresh(newer);
        assert!(p.details_open() && p.is_watching() && p.site_on(Site::KICK));
        sent.lock().unwrap().clear();
        p.set_site_on(Site::KICK, false);
        p.set_site_quality(Site::YOUTUBE, Some(Quality::P720));
        p.set_max_retries(4);
        p.set_appearance(Appearance::Dark);
        p.set_language(lang::Choice::En);
        p.set_site_on(Site::KICK, true);
        p.set_site_quality(Site::YOUTUBE, None);
        assert!(p.site_on(Site::KICK) && p.site_quality(Site::YOUTUBE).is_none() && p.max_retries() == 4);
        assert_eq!(p.appearance(), Appearance::Dark);
        assert_eq!(
            *sent.lock().unwrap(),
            [
                "site.KICK=off",
                "quality.YOUTUBE=P720",
                "maxRetries=4",
                "appearance=dark",
                "language=en",
                "site.KICK=null",
                "quality.YOUTUBE=null"
            ]
        );
        assert!(p.quality_sites().contains(&Site::YOUTUBE) && !p.quality_sites().contains(&Site::PIXIV));
    }
}
