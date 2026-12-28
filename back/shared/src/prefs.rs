//! What the user chose in Ajustes (and the tray's switches): read once from the store, kept in memory, each
//! change saved at once under its key and told to the listeners. The back keeps them in settings.properties (its
//! `settings::Disk` store) and applies the front's "set" (the app's prefs.rs: `apply`, the log, the language); the
//! front holds a copy in memory, `replace`d from each state (the window's remote.rs `reload`), and sends its changes
//! as "set".

use crate::lang;
use crate::query::Sort;
use instatray_engine::{Quality, Site};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

/// The settings.properties keys (also a state's "prefs" and a "set"'s "key", PROTOCOL.md).
pub mod key {
    use instatray_engine::Site;

    /// Not saved: every start watches.
    pub const WATCHING: &str = "watching";
    pub const NOTIFICATIONS: &str = "notifications";
    pub const SUBFOLDERS: &str = "subfolders";
    pub const EMBEDS: &str = "embeds";
    pub const FAST: &str = "fast";
    pub const DETAILS: &str = "details";
    pub const MAX_RETRIES: &str = "maxRetries";
    pub const RETRY_DELAY_SEC: &str = "retryDelaySec";
    pub const VIDEOS_DIR: &str = "videosDir";
    /// The general quality, and the prefix of each site's own ("quality.YOUTUBE").
    pub const QUALITY: &str = "quality";
    /// Prefix of a site turned off ("site.KICK=off").
    pub const SITE: &str = "site";
    /// Prefix of a site's chosen cookie file ("cookies.X").
    pub const COOKIES: &str = "cookies";
    pub const LANGUAGE: &str = "language";
    pub const APPEARANCE: &str = "appearance";
    pub const THUMBNAILS: &str = "thumbnails";
    pub const FRONT_AT_START: &str = "frontAtStart";
    pub const SORT: &str = "sort";
    /// Not a choice: the queue's pause, changed through "set" like one, never saved.
    pub const PAUSED: &str = "paused";

    /// "quality.YOUTUBE", "site.KICK", "cookies.X": `prefix` is QUALITY, SITE or COOKIES.
    pub fn of(prefix: &str, site: Site) -> String {
        format!("{prefix}.{}", site.name())
    }

    /// ("quality", YOUTUBE) for "quality.YOUTUBE"; None for other keys and unknown sites.
    pub fn split(key: &str) -> Option<(&str, Site)> {
        let (prefix, name) = key.split_once('.')?;
        Some((prefix, Site::from_name(name)?))
    }
}

/// How settings.properties writes each kind of value, read back by `read` and by the back's `apply` alike.
pub mod value {
    use std::path::PathBuf;

    /// "true" (any case) is on, anything else off.
    pub fn flag(v: Option<&str>) -> Option<bool> {
        v.map(|v| v.eq_ignore_ascii_case("true"))
    }

    pub fn number(v: Option<&str>) -> Option<u32> {
        v.and_then(|v| v.trim().parse().ok())
    }

    /// A folder or file; blank is none.
    pub fn path(v: Option<&str>) -> Option<PathBuf> {
        v.filter(|v| !v.trim().is_empty()).map(PathBuf::from)
    }

    /// "site.<SITE>": only "off" turns the site off.
    pub fn site_on(v: Option<&str>) -> bool {
        v != Some(OFF)
    }

    pub const OFF: &str = "off";
}

/// The choices by settings.properties key (also how they cross the channel: a state's "prefs", "set").
pub type Props = BTreeMap<String, String>;

/// Where the choices are kept: settings.properties for the back, memory for the front and tests.
pub trait Store: Send + Sync {
    fn load(&self) -> Props;
    /// value None: the key is removed.
    fn save(&self, key: &str, value: Option<&str>);
}

/// A store that forgets: starts from the given choices and saves nothing.
struct Memory(Props);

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

channel_enum! {
    /// Ajustes → Apariencia → Miniaturas: what the downloads window's rows show at their left (painted by the front).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
    pub enum Thumbnails {
        /// The site's tile only, no picture asked for.
        Off = "off",
        /// The video's picture, with a small tile of its site on it; the tile alone where there is no picture.
        #[default]
        On = "on",
        /// The site's tile, then the video's picture.
        Both = "both",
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
    pub site_qualities: BTreeMap<Site, Quality>,
    /// Sites turned off in Ajustes → Cookies ("site.<SITE>=off"): the watcher ignores their links.
    pub sites_off: BTreeSet<Site>,
    /// Cookie files picked in Ajustes → Cookies ("cookies.<SITE>"); they win over the ones in Downloads.
    pub chosen_cookies: BTreeMap<Site, PathBuf>,
    pub language: lang::Choice,
    pub appearance: Appearance,
    pub thumbnails: Thumbnails,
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

/// Most automatic retries of a failed download (Ajustes offers 0–5).
pub const MAX_RETRIES: u32 = 5;

/// The choices in `p`, the defaults for what it lacks (the one place the defaults are written; the window reads its
/// copy of the back's choices with it too).
pub fn read(p: &Props) -> Values {
    let get = |k: &str| p.get(k).map(String::as_str);
    let flag = |k: &str, default: bool| value::flag(get(k)).unwrap_or(default);
    let number = |k: &str, default: u32| value::number(get(k)).unwrap_or(default);
    let text = |k: &str| get(k).unwrap_or("");
    let mut site_qualities = BTreeMap::new();
    for site in Site::values() {
        if let Some(q) = get(&key::of(key::QUALITY, *site)) {
            site_qualities.insert(*site, Quality::parse(q));
        }
    }
    let mut sites_off = BTreeSet::new();
    let mut chosen_cookies = BTreeMap::new();
    for site in Site::named() {
        if !value::site_on(get(&key::of(key::SITE, *site))) {
            sites_off.insert(*site);
        }
        if let Some(file) = value::path(get(&key::of(key::COOKIES, *site))) {
            chosen_cookies.insert(*site, file);
        }
    }
    Values {
        // never saved by the back (every start watches); a state's "prefs" says it
        watching: flag(key::WATCHING, true),
        notifications: flag(key::NOTIFICATIONS, true),
        subfolders: flag(key::SUBFOLDERS, false),
        embeds: flag(key::EMBEDS, false),
        fast: flag(key::FAST, true),
        details_open: flag(key::DETAILS, false),
        max_retries: number(key::MAX_RETRIES, 2).min(MAX_RETRIES),
        retry_delay_sec: number(key::RETRY_DELAY_SEC, 30),
        videos_dir: value::path(get(key::VIDEOS_DIR)).unwrap_or_else(crate::paths::default_videos_dir),
        quality: Quality::parse(text(key::QUALITY)),
        site_qualities,
        sites_off,
        chosen_cookies,
        language: lang::Choice::parse(text(key::LANGUAGE)),
        appearance: Appearance::parse(text(key::APPEARANCE)),
        thumbnails: Thumbnails::parse(text(key::THUMBNAILS)).unwrap_or_default(),
        // off by default (2026-12-26): the hidden front cost ~45 MB at rest; the user chose memory
        front_at_start: flag(key::FRONT_AT_START, false),
        sort: Sort::parse(text(key::SORT)).unwrap_or_default(),
    }
}

impl Prefs {
    pub fn new(store: Box<dyn Store>) -> Prefs {
        let mut saved = store.load();
        saved.remove(key::WATCHING); // every start watches
        let v = read(&saved);
        Prefs { store, v: RwLock::new(v), listeners: Mutex::new(Vec::new()) }
    }

    pub fn memory(start: Props) -> Prefs {
        Prefs::new(Box::new(Memory(start)))
    }

    /// Every value at once, from a newer copy of the choices (the window's, from each state): not saved, not told.
    pub fn replace(&self, v: Values) {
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
        self.change_unsaved(key::WATCHING, |v| v.watching = on);
    }

    pub fn notifications(&self) -> bool {
        self.get(|v| v.notifications)
    }

    pub fn set_notifications(&self, on: bool) {
        self.change(key::NOTIFICATIONS, Some(&on.to_string()), |v| v.notifications = on);
    }

    pub fn subfolders(&self) -> bool {
        self.get(|v| v.subfolders)
    }

    pub fn set_subfolders(&self, on: bool) {
        self.change(key::SUBFOLDERS, Some(&on.to_string()), |v| v.subfolders = on);
    }

    pub fn embeds(&self) -> bool {
        self.get(|v| v.embeds)
    }

    pub fn set_embeds(&self, on: bool) {
        self.change(key::EMBEDS, Some(&on.to_string()), |v| v.embeds = on);
    }

    pub fn fast(&self) -> bool {
        self.get(|v| v.fast)
    }

    pub fn set_fast(&self, on: bool) {
        self.change(key::FAST, Some(&on.to_string()), |v| v.fast = on);
    }

    pub fn details_open(&self) -> bool {
        self.get(|v| v.details_open)
    }

    pub fn set_details_open(&self, open: bool) {
        self.change(key::DETAILS, Some(&open.to_string()), |v| v.details_open = open);
    }

    // ------------------------------------------------------------ retries

    pub fn max_retries(&self) -> u32 {
        self.get(|v| v.max_retries)
    }

    /// At most `MAX_RETRIES`.
    pub fn set_max_retries(&self, n: u32) {
        let n = n.min(MAX_RETRIES);
        self.change(key::MAX_RETRIES, Some(&n.to_string()), |v| v.max_retries = n);
    }

    pub fn retry_delay_sec(&self) -> u32 {
        self.get(|v| v.retry_delay_sec)
    }

    pub fn set_retry_delay_sec(&self, sec: u32) {
        self.change(key::RETRY_DELAY_SEC, Some(&sec.to_string()), |v| v.retry_delay_sec = sec);
    }

    // ------------------------------------------------------------ quality

    pub fn quality(&self) -> Quality {
        self.get(|v| v.quality)
    }

    pub fn set_quality(&self, q: Quality) {
        self.change(key::QUALITY, Some(q.name()), |v| v.quality = q);
    }

    /// The site's own cap, None when it follows the general one.
    pub fn site_quality(&self, site: Site) -> Option<Quality> {
        self.get(|v| v.site_qualities.get(&site).copied())
    }

    /// q None: back to the general one.
    pub fn set_site_quality(&self, site: Site, q: Option<Quality>) {
        self.change(&key::of(key::QUALITY, site), q.map(|q| q.name()), |v| match q {
            Some(q) => {
                v.site_qualities.insert(site, q);
            }
            None => {
                v.site_qualities.remove(&site);
            }
        });
    }

    // ------------------------------------------------------------ folder

    pub fn videos_dir(&self) -> PathBuf {
        self.get(|v| v.videos_dir.clone())
    }

    pub fn set_videos_dir(&self, chosen: &Path) {
        let s = chosen.to_string_lossy().into_owned();
        self.change(key::VIDEOS_DIR, Some(&s), |v| v.videos_dir = chosen.to_path_buf());
    }

    // ------------------------------------------------------------ sites and their cookies

    pub fn site_on(&self, site: Site) -> bool {
        self.get(|v| !v.sites_off.contains(&site))
    }

    /// Off: the clipboard watcher ignores the site's links (with or without cookies); the window field still works.
    pub fn set_site_on(&self, site: Site, on: bool) {
        let saved = if on { None } else { Some(value::OFF) };
        self.change(&key::of(key::SITE, site), saved, |v| {
            if on {
                v.sites_off.remove(&site);
            } else {
                v.sites_off.insert(site);
            }
        });
    }

    /// The cookie file picked for the site, or None: then the one in Downloads is used.
    pub fn chosen_cookies(&self, site: Site) -> Option<PathBuf> {
        self.get(|v| v.chosen_cookies.get(&site).cloned())
    }

    /// file None: forgets the choice.
    pub fn set_chosen_cookies(&self, site: Site, file: Option<&Path>) {
        let saved = file.map(|f| f.to_string_lossy().into_owned());
        self.change(&key::of(key::COOKIES, site), saved.as_deref(), |v| match file {
            Some(f) => {
                v.chosen_cookies.insert(site, f.to_path_buf());
            }
            None => {
                v.chosen_cookies.remove(&site);
            }
        });
    }

    // ------------------------------------------------------------ look

    pub fn language(&self) -> lang::Choice {
        self.get(|v| v.language)
    }

    /// Saves the choice; each side applies it itself (the back's listener, the window's `look`).
    pub fn set_language(&self, choice: lang::Choice) {
        self.change(key::LANGUAGE, Some(choice.name()), |v| v.language = choice);
    }

    pub fn appearance(&self) -> Appearance {
        self.get(|v| v.appearance)
    }

    pub fn set_appearance(&self, mode: Appearance) {
        self.change(key::APPEARANCE, Some(mode.name()), |v| v.appearance = mode);
    }

    pub fn thumbnails(&self) -> Thumbnails {
        self.get(|v| v.thumbnails)
    }

    pub fn set_thumbnails(&self, t: Thumbnails) {
        self.change(key::THUMBNAILS, Some(t.name()), |v| v.thumbnails = t);
    }

    // ------------------------------------------------------------ the front (PROTOCOL.md: "prefs" and "set")

    pub fn front_at_start(&self) -> bool {
        self.get(|v| v.front_at_start)
    }

    pub fn set_front_at_start(&self, on: bool) {
        self.change(key::FRONT_AT_START, Some(&on.to_string()), |v| v.front_at_start = on);
    }

    pub fn sort(&self) -> Sort {
        self.get(|v| v.sort)
    }

    pub fn set_sort(&self, s: Sort) {
        self.change(key::SORT, Some(s.name()), |v| v.sort = s);
    }

    /// Every choice as settings.properties writes it ("watching" too, which is not saved).
    pub fn snapshot(&self) -> Props {
        props_of(&self.v.read().unwrap())
    }

    /// A choice in settings.properties form (the front's "set"; value None or blank = back to the default): read
    /// as the file is read (`read`: a value it can't read is the default), saved in the form it reads back as and
    /// told to the listeners, as the setters do. Unknown keys and values that change nothing are ignored.
    pub fn apply(&self, k: &str, value: Option<&str>) {
        let value = value.filter(|t| !t.trim().is_empty());
        let saved = {
            let mut v = self.v.write().unwrap();
            let mut p = props_of(&v);
            let before = p.get(k).cloned();
            match value {
                Some(t) => p.insert(k.into(), t.into()),
                None => p.remove(k),
            };
            let new = read(&p);
            let after = props_of(&new).remove(k);
            if after == before {
                return;
            }
            *v = new;
            // removed (the default from now on), else as read back
            value.and(after)
        };
        if k != key::WATCHING {
            self.store.save(k, saved.as_deref());
        }
        self.tell(k);
    }
}

/// The values in settings.properties form ("watching" too).
fn props_of(v: &Values) -> Props {
    let mut p = Props::new();
    let mut put = |k: &str, value: String| {
        p.insert(k.into(), value);
    };
    put(key::WATCHING, v.watching.to_string());
    put(key::NOTIFICATIONS, v.notifications.to_string());
    put(key::SUBFOLDERS, v.subfolders.to_string());
    put(key::EMBEDS, v.embeds.to_string());
    put(key::FAST, v.fast.to_string());
    put(key::DETAILS, v.details_open.to_string());
    put(key::MAX_RETRIES, v.max_retries.to_string());
    put(key::RETRY_DELAY_SEC, v.retry_delay_sec.to_string());
    put(key::VIDEOS_DIR, v.videos_dir.to_string_lossy().into_owned());
    put(key::QUALITY, v.quality.name().into());
    for (site, q) in &v.site_qualities {
        put(&key::of(key::QUALITY, *site), q.name().into());
    }
    for site in &v.sites_off {
        put(&key::of(key::SITE, *site), value::OFF.into());
    }
    for (site, file) in &v.chosen_cookies {
        put(&key::of(key::COOKIES, *site), file.to_string_lossy().into_owned());
    }
    put(key::LANGUAGE, v.language.name().into());
    put(key::APPEARANCE, v.appearance.name().into());
    put(key::THUMBNAILS, v.thumbnails.name().into());
    put(key::FRONT_AT_START, v.front_at_start.to_string());
    put(key::SORT, v.sort.name().into());
    p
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
    fn defaults_read_save_tell() {
        let mut start = Props::new();
        start.insert("quality".into(), "P1080".into());
        start.insert("quality.YOUTUBE".into(), "P720".into());
        start.insert("site.KICK".into(), "off".into());
        start.insert("maxRetries".into(), "x".into());
        start.insert("watching".into(), "false".into());
        start.insert("videosDir".into(), " ".into());
        start.insert("cookies.X".into(), String::new());
        let rec = Arc::new(Recording(StdMutex::new(Vec::new()), start));
        let p = Prefs::new(Box::new(rec.clone()));
        assert!(p.is_watching() && p.notifications() && p.fast() && !p.front_at_start(), "every start watches");
        assert_eq!(p.max_retries(), 2);
        assert_eq!(p.quality(), Quality::P1080);
        assert_eq!(p.site_quality(Site::YOUTUBE), Some(Quality::P720));
        assert!(!p.site_on(Site::KICK) && p.site_on(Site::YOUTUBE));
        assert_eq!(p.videos_dir(), crate::paths::default_videos_dir(), "blank = the default");
        assert_eq!(p.chosen_cookies(Site::X), None);

        let heard = Arc::new(StdMutex::new(Vec::new()));
        let h = heard.clone();
        p.on_change(move |k| h.lock().unwrap().push(k.to_string()));
        p.set_watching(false);
        p.set_max_retries(4);
        p.set_site_quality(Site::YOUTUBE, None);
        p.set_site_on(Site::KICK, true);
        p.set_chosen_cookies(Site::X, Some(Path::new("/tmp/x.txt")));
        p.set_sort(Sort::TITLE);
        assert!(!p.is_watching());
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
        // what a snapshot says is read back as itself (a state's "prefs" in the window), but every start watches
        assert_eq!(props_of(&read(&snap)), snap);
        let mut again = Prefs::memory(snap.clone()).snapshot();
        assert_eq!(again.insert("watching".into(), "false".into()).as_deref(), Some("true"));
        assert_eq!(again, snap);
        p.set_max_retries(9);
        assert_eq!(p.max_retries(), MAX_RETRIES);
        let mut many = Props::new();
        many.insert("maxRetries".into(), "9".into());
        assert_eq!(read(&many).max_retries, MAX_RETRIES);
        // replace: every value at once, nothing saved or told
        let before = rec.0.lock().unwrap().len();
        p.replace(read(&Props::new()));
        assert_eq!((p.sort(), p.max_retries()), (Sort::NEWEST, 2));
        assert_eq!((rec.0.lock().unwrap().len(), heard.lock().unwrap().len()), (before, 7));
    }

    #[test]
    fn applies_what_the_front_sets() {
        let mut start = Props::new();
        start.insert("quality".into(), "P1080".into());
        start.insert("quality.YOUTUBE".into(), "P720".into());
        start.insert("site.KICK".into(), "off".into());
        start.insert("videosDir".into(), "/v".into());
        let rec = Arc::new(Recording(StdMutex::new(Vec::new()), start));
        let p = Prefs::new(Box::new(rec.clone()));
        let heard = Arc::new(StdMutex::new(Vec::new()));
        let h = heard.clone();
        p.on_change(move |k| h.lock().unwrap().push(k.to_string()));
        p.apply("watching", Some("false"));
        p.apply("maxRetries", Some("4"));
        p.apply("maxRetries", Some("4"));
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
        assert_eq!(p.videos_dir(), crate::paths::default_videos_dir(), "blank = the default");
        assert_eq!(p.site_quality(Site::YOUTUBE), None);
        assert!(p.site_on(Site::KICK));
        assert_eq!(p.chosen_cookies(Site::X), Some(PathBuf::from("/tmp/x.txt")));
        assert_eq!(p.sort(), Sort::TITLE);
        assert_eq!(p.language(), lang::Choice::En);
        assert_eq!(
            *heard.lock().unwrap(),
            ["watching", "maxRetries", "videosDir", "quality.YOUTUBE", "site.KICK", "cookies.X", "sort", "language"]
        );
        assert_eq!(
            *rec.0.lock().unwrap(),
            [
                "maxRetries=4",
                "videosDir=<removed>",
                "quality.YOUTUBE=<removed>",
                "site.KICK=<removed>",
                "cookies.X=/tmp/x.txt",
                "sort=TITLE",
                "language=en"
            ],
            "saved as read back; watching never"
        );
        // a value it can't read is the default; too many retries are the most
        p.apply("maxRetries", Some("x"));
        assert_eq!(p.max_retries(), 2);
        p.apply("maxRetries", Some("9"));
        assert_eq!(p.max_retries(), MAX_RETRIES);
        // the rows' pictures: on unless chosen otherwise
        assert_eq!(p.thumbnails(), Thumbnails::On);
        p.apply("thumbnails", Some("both"));
        assert_eq!(p.thumbnails(), Thumbnails::Both);
        p.apply("thumbnails", Some("x"));
        assert_eq!(p.thumbnails(), Thumbnails::On);
        p.set_thumbnails(Thumbnails::Off);
        assert_eq!((p.thumbnails(), p.snapshot()["thumbnails"].as_str()), (Thumbnails::Off, "off"));
    }

    #[test]
    fn keys_and_values() {
        assert_eq!(key::of(key::QUALITY, Site::YOUTUBE), "quality.YOUTUBE");
        assert_eq!(key::split("cookies.X"), Some((key::COOKIES, Site::X)));
        assert_eq!((key::split("quality"), key::split("quality.NOPE")), (None, None));
        assert_eq!(
            (value::flag(Some("TRUE")), value::flag(Some("x")), value::flag(None)),
            (Some(true), Some(false), None)
        );
        assert_eq!((value::number(Some(" 4 ")), value::number(Some("x"))), (Some(4), None));
        assert_eq!((value::path(Some(" ")), value::path(Some("/a"))), (None, Some(PathBuf::from("/a"))));
        assert!(value::site_on(None) && value::site_on(Some("on")) && !value::site_on(Some("off")));
    }
}
