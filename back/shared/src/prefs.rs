//! What the user chose in Ajustes (and the tray's switches): read once from the store, kept in memory, each
//! change saved at once under its key and told to the listeners. The back keeps them in settings.properties (its
//! `settings::Disk` store); the front holds a copy in memory, `reload`ed from each state, and its changes go to the
//! back as "set", which calls `apply()`.

use crate::lang;
use crate::names;
use crate::query::Sort;
use instatray_engine::{Engine, Quality, Site};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

/// The choices by settings.properties key (also how they cross the channel: a state's "prefs", "set").
pub type Props = BTreeMap<String, String>;

/// Where the choices are kept: settings.properties for the back, memory for the front and tests.
pub trait Store: Send + Sync {
    fn load(&self) -> Props;
    /// value None: the key is removed.
    fn save(&self, key: &str, value: Option<&str>);
}

/// A store that forgets: starts from the given choices and saves nothing.
pub struct Memory(pub Props);

impl Store for Memory {
    fn load(&self) -> Props {
        self.0.clone()
    }

    fn save(&self, _key: &str, _value: Option<&str>) {}
}

/// Ajustes → Apariencia → Tema (painted by the front; kept here because the back owns the choices).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    System,
    Light,
    Dark,
}

impl Appearance {
    pub fn name(self) -> &'static str {
        match self {
            Appearance::System => "system",
            Appearance::Light => "light",
            Appearance::Dark => "dark",
        }
    }

    pub fn parse(s: &str) -> Appearance {
        match s.to_ascii_lowercase().as_str() {
            "light" => Appearance::Light,
            "dark" => Appearance::Dark,
            _ => Appearance::System,
        }
    }
}

/// Every choice, read from settings.properties form (the back's file, or the "prefs" of a state in the window).
#[derive(Clone)]
#[expect(clippy::struct_excessive_bools, reason = "independent switches of Ajustes, one field each")]
pub struct Values {
    /// The clipboard is watched. Not saved: every start watches.
    pub watching: bool,
    pub notifications: bool,
    /// One subfolder per site (Videos/Instagram, Videos/YouTube…) instead of everything together.
    pub subfolders: bool,
    /// Opt-in: pages no extractor knows go to yt-dlp's Generic extractor.
    pub embeds: bool,
    /// Descarga rápida: fragments in parallel (`fetch::FAST_FRAGMENTS`).
    pub fast: bool,
    pub max_retries: u32,
    pub retry_delay_sec: u32,
    /// Downloads window: the "Detalles" panel is open.
    pub details_open: bool,
    pub videos_dir: PathBuf,
    pub quality: Quality,
    pub site_qualities: BTreeMap<&'static str, Quality>,
    /// Sites turned off in Ajustes → Cookies ("site.<SITE>=off"): the watcher ignores their links.
    pub sites_off: BTreeSet<&'static str>,
    /// Cookie files picked in Ajustes → Cookies ("cookies.<SITE>"); they win over the ones in Downloads.
    pub chosen_cookies: BTreeMap<&'static str, PathBuf>,
    pub language: lang::Choice,
    pub appearance: Appearance,
    /// Ajustes → Inicio → "Cargar también la ventana": the back starts the front (hidden) with itself.
    pub front_at_start: bool,
    /// The window's list order.
    pub sort: Sort,
}

type Listener = Box<dyn Fn(&str) + Send + Sync>;

pub struct Prefs {
    store: Box<dyn Store>,
    v: RwLock<Values>,
    listeners: Mutex<Vec<Arc<Listener>>>,
}

fn flag(p: &Props, key: &str, default: bool) -> bool {
    p.get(key).map_or(default, |v| v.eq_ignore_ascii_case("true"))
}

fn number(p: &Props, key: &str, default: u32) -> u32 {
    p.get(key).and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

/// The sites a quality applies to (yt-dlp's; gallery-dl takes the original file).
pub fn quality_sites() -> Vec<Site> {
    Site::values().iter().copied().filter(|s| s.engine() == Engine::YT_DLP).collect()
}

/// The choices in `p`, the defaults for what it lacks (the one place the defaults are written; the window reads its
/// copy of the back's choices with it too).
pub fn read(p: &Props) -> Values {
    let mut site_qualities = BTreeMap::new();
    for site in Site::values() {
        if let Some(q) = p.get(&format!("quality.{}", site.name())) {
            site_qualities.insert(site.name(), Quality::parse(q));
        }
    }
    let mut sites_off = BTreeSet::new();
    let mut chosen_cookies = BTreeMap::new();
    for site in Site::named() {
        if p.get(&format!("site.{}", site.name())).is_some_and(|v| v == "off") {
            sites_off.insert(site.name());
        }
        if let Some(file) = p.get(&format!("cookies.{}", site.name())).filter(|f| !f.trim().is_empty()) {
            chosen_cookies.insert(site.name(), PathBuf::from(file));
        }
    }
    Values {
        watching: true,
        notifications: flag(p, "notifications", true),
        subfolders: flag(p, "subfolders", false),
        embeds: flag(p, "embeds", false),
        fast: flag(p, "fast", true),
        details_open: flag(p, "details", false),
        max_retries: number(p, "maxRetries", 2),
        retry_delay_sec: number(p, "retryDelaySec", 30),
        videos_dir: p.get("videosDir").map_or_else(crate::paths::default_videos_dir, PathBuf::from),
        quality: Quality::parse(p.get("quality").map_or("", String::as_str)),
        site_qualities,
        sites_off,
        chosen_cookies,
        language: lang::Choice::parse(p.get("language").map_or("system", String::as_str)),
        appearance: Appearance::parse(p.get("appearance").map_or("system", String::as_str)),
        // off by default (2026-12-26): the hidden front cost ~45 MB at rest; the user chose memory
        front_at_start: flag(p, "frontAtStart", false),
        sort: Sort::parse(p.get("sort").map_or("", String::as_str)),
    }
}

impl Prefs {
    pub fn new(store: Box<dyn Store>) -> Prefs {
        let v = read(&store.load());
        Prefs { store, v: RwLock::new(v), listeners: Mutex::new(Vec::new()) }
    }

    pub fn memory(start: Props) -> Prefs {
        Prefs::new(Box::new(Memory(start)))
    }

    /// Every value from a newer copy of the choices (the window's, read from each state), not saved and not told.
    pub fn reload(&self, p: &Props) {
        let mut v = read(p);
        // never in the back's file (every start watches), but in every state the window gets
        v.watching = flag(p, "watching", true);
        *self.v.write().unwrap() = v;
    }

    /// Called after a change with the key that changed ("watching", "notifications", …), on the changing thread.
    pub fn on_change(&self, l: impl Fn(&str) + Send + Sync + 'static) {
        self.listeners.lock().unwrap().push(Arc::new(Box::new(l)));
    }

    fn get<T>(&self, f: impl FnOnce(&Values) -> T) -> T {
        f(&self.v.read().unwrap())
    }

    /// Changes the value, saves the key (None: removes it) and tells the listeners.
    fn change(&self, key: &str, saved: Option<&str>, f: impl FnOnce(&mut Values)) {
        f(&mut self.v.write().unwrap());
        self.store.save(key, saved);
        self.tell(key);
    }

    /// Changes a session-only value (not saved) and tells the listeners.
    fn change_unsaved(&self, key: &str, f: impl FnOnce(&mut Values)) {
        f(&mut self.v.write().unwrap());
        self.tell(key);
    }

    fn tell(&self, key: &str) {
        let ls: Vec<Arc<Listener>> = self.listeners.lock().unwrap().clone();
        for l in ls {
            l(key);
        }
    }

    // ------------------------------------------------------------ switches

    pub fn is_watching(&self) -> bool {
        self.get(|v| v.watching)
    }

    pub fn set_watching(&self, on: bool) {
        self.change_unsaved("watching", |v| v.watching = on);
    }

    pub fn notifications(&self) -> bool {
        self.get(|v| v.notifications)
    }

    pub fn set_notifications(&self, on: bool) {
        self.change("notifications", Some(&on.to_string()), |v| v.notifications = on);
        crate::log::write(format!("Notifications {}", on_off(on)));
    }

    pub fn subfolders(&self) -> bool {
        self.get(|v| v.subfolders)
    }

    pub fn set_subfolders(&self, on: bool) {
        self.change("subfolders", Some(&on.to_string()), |v| v.subfolders = on);
        crate::log::write(format!("Subfolders {}", on_off(on)));
    }

    pub fn embeds(&self) -> bool {
        self.get(|v| v.embeds)
    }

    pub fn set_embeds(&self, on: bool) {
        self.change("embeds", Some(&on.to_string()), |v| v.embeds = on);
        crate::log::write(format!("Embedded-video pages {}", on_off(on)));
    }

    pub fn fast(&self) -> bool {
        self.get(|v| v.fast)
    }

    pub fn set_fast(&self, on: bool) {
        self.change("fast", Some(&on.to_string()), |v| v.fast = on);
    }

    pub fn details_open(&self) -> bool {
        self.get(|v| v.details_open)
    }

    pub fn set_details_open(&self, open: bool) {
        self.change("details", Some(&open.to_string()), |v| v.details_open = open);
    }

    // ------------------------------------------------------------ retries

    pub fn max_retries(&self) -> u32 {
        self.get(|v| v.max_retries)
    }

    pub fn set_max_retries(&self, n: u32) {
        self.change("maxRetries", Some(&n.to_string()), |v| v.max_retries = n);
    }

    pub fn retry_delay_sec(&self) -> u32 {
        self.get(|v| v.retry_delay_sec)
    }

    pub fn set_retry_delay_sec(&self, sec: u32) {
        self.change("retryDelaySec", Some(&sec.to_string()), |v| v.retry_delay_sec = sec);
    }

    // ------------------------------------------------------------ quality

    pub fn quality(&self) -> Quality {
        self.get(|v| v.quality)
    }

    pub fn set_quality(&self, q: Quality) {
        self.change("quality", Some(q.name()), |v| v.quality = q);
    }

    /// The sites a quality applies to (yt-dlp's; gallery-dl takes the original file).
    pub fn quality_sites(&self) -> Vec<Site> {
        quality_sites()
    }

    /// The site's own cap, None when it follows the general one.
    pub fn site_quality(&self, site: Site) -> Option<Quality> {
        self.get(|v| v.site_qualities.get(site.name()).copied())
    }

    /// q None: back to the general one.
    pub fn set_site_quality(&self, site: Site, q: Option<Quality>) {
        self.change(&format!("quality.{}", site.name()), q.map(|q| q.name()), |v| match q {
            Some(q) => {
                v.site_qualities.insert(site.name(), q);
            }
            None => {
                v.site_qualities.remove(site.name());
            }
        });
    }

    /// The cap a download of this site uses: its own, else the general one.
    pub fn quality_for(&self, site: Site) -> Quality {
        self.get(|v| v.site_qualities.get(site.name()).copied().unwrap_or(v.quality))
    }

    // ------------------------------------------------------------ folder

    pub fn videos_dir(&self) -> PathBuf {
        self.get(|v| v.videos_dir.clone())
    }

    pub fn set_videos_dir(&self, chosen: &Path) {
        let s = chosen.to_string_lossy().into_owned();
        self.change("videosDir", Some(&s), |v| v.videos_dir = chosen.to_path_buf());
        crate::log::write(format!("Videos folder -> {}", chosen.display()));
    }

    /// Folder for a site's videos.
    pub fn out_dir(&self, site: Site) -> PathBuf {
        self.get(|v| if v.subfolders { v.videos_dir.join(names::folder_name(site)) } else { v.videos_dir.clone() })
    }

    /// "Documentos/Videos" (+ "/<red social>" with subfolders).
    pub fn videos_folder_label(&self) -> String {
        let (dir, sub) = self.get(|v| (v.videos_dir.clone(), v.subfolders));
        names::path(&dir) + &if sub { format!("/{}", lang::t("<red social>")) } else { String::new() }
    }

    // ------------------------------------------------------------ sites and their cookies

    pub fn site_on(&self, site: Site) -> bool {
        self.get(|v| !v.sites_off.contains(site.name()))
    }

    /// Off: the clipboard watcher ignores the site's links (with or without cookies); the window field still works.
    pub fn set_site_on(&self, site: Site, on: bool) {
        let saved = if on { None } else { Some("off") };
        self.change(&format!("site.{}", site.name()), saved, |v| {
            if on {
                v.sites_off.remove(site.name());
            } else {
                v.sites_off.insert(site.name());
            }
        });
        crate::log::write(format!("Site {} {}", site.name(), on_off(on)));
    }

    /// The cookie file picked for the site, or None: then the one in Downloads is used.
    pub fn chosen_cookies(&self, site: Site) -> Option<PathBuf> {
        self.get(|v| v.chosen_cookies.get(site.name()).cloned())
    }

    /// file None: forgets the choice.
    pub fn set_chosen_cookies(&self, site: Site, file: Option<&Path>) {
        let saved = file.map(|f| f.to_string_lossy().into_owned());
        self.change(&format!("cookies.{}", site.name()), saved.as_deref(), |v| match file {
            Some(f) => {
                v.chosen_cookies.insert(site.name(), f.to_path_buf());
            }
            None => {
                v.chosen_cookies.remove(site.name());
            }
        });
        crate::log::write(format!(
            "Cookies of {} -> {}",
            site.name(),
            file.map_or_else(|| "Downloads".into(), |f| f.display().to_string())
        ));
    }

    // ------------------------------------------------------------ look

    pub fn language(&self) -> lang::Choice {
        self.get(|v| v.language)
    }

    /// Saves the choice and applies it (`lang::set)`: the tray menu relabels itself; the front reads it from state.
    pub fn set_language(&self, choice: lang::Choice) {
        lang::set(choice);
        self.change("language", Some(choice.name()), |v| v.language = choice);
    }

    pub fn appearance(&self) -> Appearance {
        self.get(|v| v.appearance)
    }

    pub fn set_appearance(&self, mode: Appearance) {
        self.change("appearance", Some(mode.name()), |v| v.appearance = mode);
    }

    // ------------------------------------------------------------ the front (PROTOCOL.md: "prefs" and "set")

    pub fn front_at_start(&self) -> bool {
        self.get(|v| v.front_at_start)
    }

    pub fn set_front_at_start(&self, on: bool) {
        self.change("frontAtStart", Some(&on.to_string()), |v| v.front_at_start = on);
    }

    pub fn sort(&self) -> Sort {
        self.get(|v| v.sort)
    }

    pub fn set_sort(&self, s: Sort) {
        self.change("sort", Some(s.name()), |v| v.sort = s);
    }

    /// Every choice as settings.properties writes it ("watching" too, which is not saved).
    pub fn snapshot(&self) -> Props {
        let v = self.v.read().unwrap().clone();
        let mut p = Props::new();
        p.insert("watching".into(), v.watching.to_string());
        p.insert("notifications".into(), v.notifications.to_string());
        p.insert("subfolders".into(), v.subfolders.to_string());
        p.insert("embeds".into(), v.embeds.to_string());
        p.insert("fast".into(), v.fast.to_string());
        p.insert("details".into(), v.details_open.to_string());
        p.insert("maxRetries".into(), v.max_retries.to_string());
        p.insert("retryDelaySec".into(), v.retry_delay_sec.to_string());
        p.insert("videosDir".into(), v.videos_dir.to_string_lossy().into_owned());
        p.insert("quality".into(), v.quality.name().into());
        for (site, q) in &v.site_qualities {
            p.insert(format!("quality.{site}"), q.name().into());
        }
        for site in &v.sites_off {
            p.insert(format!("site.{site}"), "off".into());
        }
        for (site, file) in &v.chosen_cookies {
            p.insert(format!("cookies.{site}"), file.to_string_lossy().into_owned());
        }
        p.insert("language".into(), v.language.name().into());
        p.insert("appearance".into(), v.appearance.name().into());
        p.insert("frontAtStart".into(), v.front_at_start.to_string());
        p.insert("sort".into(), v.sort.name().into());
        p
    }

    /// A choice the front made (its "set"), in settings.properties form; value None = removed. Goes through the
    /// setter, so it is saved, logged and told to the listeners (the tray menu) as if made here. Unknown keys are
    /// ignored (a newer front).
    pub fn apply(&self, key: &str, value: Option<&str>) {
        let on = value.is_some_and(|v| v.eq_ignore_ascii_case("true"));
        let num = || value.and_then(|v| v.trim().parse::<u32>().ok());
        match key {
            "watching" => self.set_watching(on),
            "notifications" => self.set_notifications(on),
            "subfolders" => self.set_subfolders(on),
            "embeds" => self.set_embeds(on),
            "fast" => self.set_fast(on),
            "details" => self.set_details_open(on),
            "maxRetries" => {
                if let Some(n) = num() {
                    self.set_max_retries(n);
                }
            }
            "retryDelaySec" => {
                if let Some(n) = num() {
                    self.set_retry_delay_sec(n);
                }
            }
            "videosDir" => {
                if let Some(v) = value.filter(|v| !v.trim().is_empty()) {
                    self.set_videos_dir(Path::new(v));
                }
            }
            "quality" => self.set_quality(Quality::parse(value.unwrap_or(""))),
            "language" => self.set_language(lang::Choice::parse(value.unwrap_or(""))),
            "appearance" => self.set_appearance(Appearance::parse(value.unwrap_or(""))),
            "frontAtStart" => self.set_front_at_start(on),
            "sort" => self.set_sort(Sort::parse(value.unwrap_or(""))),
            _ => {
                let Some((kind, name)) = key.split_once('.') else { return };
                let Some(site) = Site::from_name(name) else { return };
                match kind {
                    "quality" => self.set_site_quality(site, value.map(Quality::parse)),
                    "site" => self.set_site_on(site, value != Some("off")),
                    "cookies" => self.set_chosen_cookies(site, value.filter(|v| !v.trim().is_empty()).map(Path::new)),
                    _ => {}
                }
            }
        }
    }

    /// At startup: the saved language takes effect (the front applies the theme itself).
    pub fn apply_look(&self) {
        lang::set(self.language());
    }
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
    use std::sync::Mutex as StdMutex;

    struct Recording(StdMutex<Vec<String>>, Props);

    impl Store for Arc<Recording> {
        fn load(&self) -> Props {
            self.1.clone()
        }
        fn save(&self, key: &str, value: Option<&str>) {
            self.0.lock().unwrap().push(format!("{key}={}", value.unwrap_or("<removed>")));
        }
    }

    #[test]
    fn defaults_read_save_apply() {
        let mut start = Props::new();
        start.insert("quality".into(), "P1080".into());
        start.insert("quality.YOUTUBE".into(), "P720".into());
        start.insert("site.KICK".into(), "off".into());
        start.insert("maxRetries".into(), "x".into());
        let rec = Arc::new(Recording(StdMutex::new(Vec::new()), start));
        let p = Prefs::new(Box::new(rec.clone()));
        assert!(p.is_watching() && p.notifications() && p.fast() && !p.front_at_start());
        assert_eq!(p.max_retries(), 2);
        assert_eq!(p.quality(), Quality::P1080);
        assert_eq!(p.quality_for(Site::YOUTUBE), Quality::P720);
        assert_eq!(p.quality_for(Site::TIKTOK), Quality::P1080);
        assert!(!p.site_on(Site::KICK) && p.site_on(Site::YOUTUBE));

        let heard = Arc::new(StdMutex::new(Vec::new()));
        let h = heard.clone();
        p.on_change(move |k| h.lock().unwrap().push(k.to_string()));
        p.apply("watching", Some("false"));
        p.apply("maxRetries", Some("4"));
        p.apply("quality.YOUTUBE", None);
        p.apply("site.KICK", None);
        p.apply("cookies.X", Some("/tmp/x.txt"));
        p.apply("sort", Some("TITLE"));
        p.apply("nonsense", Some("1"));
        p.apply("quality.NOPE", Some("P480"));
        assert!(!p.is_watching());
        assert_eq!(p.max_retries(), 4);
        assert_eq!(p.site_quality(Site::YOUTUBE), None);
        assert!(p.site_on(Site::KICK));
        assert_eq!(p.chosen_cookies(Site::X), Some(PathBuf::from("/tmp/x.txt")));
        assert_eq!(p.sort(), Sort::TITLE);
        assert_eq!(
            *rec.0.lock().unwrap(),
            ["maxRetries=4", "quality.YOUTUBE=<removed>", "site.KICK=<removed>", "cookies.X=/tmp/x.txt", "sort=TITLE"]
        );
        assert_eq!(
            *heard.lock().unwrap(),
            ["watching", "maxRetries", "quality.YOUTUBE", "site.KICK", "cookies.X", "sort"]
        );
        let snap = p.snapshot();
        assert_eq!(snap["watching"], "false");
        assert_eq!(snap["cookies.X"], "/tmp/x.txt");
        assert!(!snap.contains_key("quality.YOUTUBE"));
    }
}
