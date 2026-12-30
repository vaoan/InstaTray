//! The menu-bar / notification-area item: icon, menu, status line, badge, tooltip, notifications.
//! The menu is a plain model here; a backend shows it: macOS = the native helper InstaTrayBar (Swift),
//! Windows = `Shell_NotifyIcon`. Both also give the clipboard.

#[cfg(not(windows))]
mod mac;
#[cfg(windows)]
mod windows;

use crate::hosts::QueueStatus;
use crate::job::JobRef;
use crate::lang::{self, t};
use crate::message::Message;
use crate::names;
use crate::prefs::{key, Prefs};
use instatray_engine::Site;
use instatray_icon::{Mark, Palette, TRAY_PX};
use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// How background work reaches the user: the status line, icon, tooltip and notifications.
pub trait Ui: Send + Sync {
    /// The status line, worded in the current language (again when it changes).
    fn status(&self, m: &Message);
    /// Back to "nothing happening".
    fn status_idle(&self);
    /// A system notification of a failure, unless the user muted them; a click on it shows the window.
    fn notify(&self, title: &str, text: &str);
    /// A finished download, unless the user muted those; a click on it plays `file` as "Ver" does.
    fn notify_done(&self, title: &str, text: &str, file: &Path);
    /// The queue changed: icon, badge and tooltip anew.
    fn refresh(&self);
    /// Speed or time left changed: the tooltip anew, at most about once a second.
    fn refresh_tooltip(&self);
}

/// What the icon and the tooltip show of the queue.
pub trait Source: QueueStatus {
    fn pending_count(&self) -> usize;
    fn active_site(&self) -> Option<Site>;
    /// Progress of the current download, 0..100, or -1 when unknown.
    fn active_percent(&self) -> i32;
    fn current(&self) -> Option<JobRef>;
}

/// The clipboard, as the backend reads it.
pub trait Clipboard: Send + Sync {
    /// The plain text, and the HTML of a rich copy (a selection copied in a browser); "" when absent.
    fn read(&self) -> (String, String);
    fn write(&self, text: &str);
    /// False when it is known that the clipboard has not changed since the last call.
    fn may_have_changed(&self) -> bool;
}

/// One line of the menu as the backends get it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Separator,
    /// checked: None = a plain item.
    Item {
        label: String,
        enabled: bool,
        checked: Option<bool>,
    },
}

/// What a backend does. Calls may come from any thread.
pub trait Backend: Send + Sync {
    /// template: macOS tints it to suit the bar (only the shape counts).
    fn set_icon(&self, png: &[u8], template: bool);
    fn set_tooltip(&self, text: &str);
    fn set_menu(&self, lines: &[Line]);
    /// Opens the menu as a click would, or closes it (control "menu"). False when the backend can't.
    fn toggle_menu(&self) -> bool;
    /// A notification; a click on it comes back as `Events::notified` with this tag.
    fn notify(&self, title: &str, text: &str, tag: u64);
    fn clipboard(&self) -> Arc<dyn Clipboard>;
}

/// What the backend reports back.
pub struct Events {
    /// A menu line was chosen (its index).
    pub click: Box<dyn Fn(usize) + Send + Sync>,
    /// The clipboard may have changed (macOS helper), or the 1 s tick of Windows' watcher.
    pub clip: Box<dyn Fn() + Send + Sync>,
    /// Windows: double-click on the icon.
    pub activate: Box<dyn Fn() + Send + Sync>,
    /// A notification was clicked (its tag).
    pub notified: Box<dyn Fn(u64) + Send + Sync>,
}

/// What a click on a notification does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Click {
    Window,
    /// The video, as "Ver" opens it.
    Play(PathBuf),
}

/// Clicks remembered for the notifications still on screen (the oldest are forgotten: Notification Centre may
/// keep them, but a click then shows the window).
const CLICKS_KEPT: usize = 20;

type Action = Arc<dyn Fn() + Send + Sync>;

enum Entry {
    Separator,
    Item { key: &'static str, action: Action, enabled: bool },
    Check { key: &'static str, on: bool, toggle: Arc<dyn Fn(bool) + Send + Sync> },
    Status,
}

/// The actions of the menu that belong to other parts.
pub struct MenuActions {
    pub show_window: Action,
    pub download_copied: Action,
    pub close_front: Action,
    pub quit: Action,
}

struct State {
    entries: Vec<Entry>,
    status: Message,
    last_icon_key: String,
    last_tooltip: String,
    last_tooltip_at: Option<Instant>,
    last_menu: Vec<Line>,
    /// The latest notifications' tags and what a click on each does.
    clicks: VecDeque<(u64, Click)>,
    next_tag: u64,
}

pub struct TrayUi {
    prefs: Arc<Prefs>,
    /// "Mostrar ventana", also a double-click on the Windows icon.
    show_window: Action,
    backend: OnceLock<Arc<dyn Backend>>,
    source: OnceLock<Arc<dyn Source>>,
    st: Mutex<State>,
    icons: Mutex<HashMap<String, Arc<Vec<u8>>>>,
}

const IDLE_WATCHING: &str = lang::key("Listo — copia un enlace de video");
const IDLE_NOT_WATCHING: &str = lang::key("Listo — pega un enlace en la ventana");
/// The menu lines changed from elsewhere, found by their label key.
const WATCH: &str = lang::key("Vigilar portapapeles");
const NOTIFY: &str = lang::key("Avisar si una descarga falla");
const CLOSE_FRONT: &str = lang::key("Cerrar interfaz");
/// The tooltip shortens a title to this many characters.
const TITLE_CHARS: usize = 50;
/// Badge: past this many pending downloads it says "9+".
const BADGE_MAX: usize = 9;
/// The tile's fill moves in steps of this many percent: with several downloads pending (the badge is their count)
/// the icon is redrawn every 5 %, not every 1 %. (One download's badge is its exact percentage anyway.)
const FILL_STEP: i32 = 5;
/// Drawn icons kept for reuse; past this many the cache starts over (one download's badge alone draws ~100).
const ICON_CACHE_MAX: usize = 32;
/// Speed and time left change the tooltip at most this often.
const TOOLTIP_EVERY: Duration = Duration::from_millis(900);
/// The cache key of the idle arrow (macOS: a template image).
const ARROW_ICON: &str = "ARROW";

impl Entry {
    fn key(&self) -> Option<&'static str> {
        match self {
            Entry::Item { key, .. } | Entry::Check { key, .. } => Some(*key),
            Entry::Separator | Entry::Status => None,
        }
    }
}

/// The menu, top to bottom.
fn menu_entries(prefs: &Arc<Prefs>, actions: MenuActions) -> Vec<Entry> {
    let (watch_prefs, notify_prefs, folder_prefs) = (prefs.clone(), prefs.clone(), prefs.clone());
    vec![
        Entry::Status,
        Entry::Separator,
        Entry::Check { key: WATCH, on: prefs.is_watching(), toggle: Arc::new(move |on| watch_prefs.set_watching(on)) },
        Entry::Check {
            key: NOTIFY,
            on: prefs.notifications(),
            toggle: Arc::new(move |on| notify_prefs.set_notifications(on)),
        },
        Entry::Item {
            key: lang::key("Descargar enlace copiado ahora"),
            action: actions.download_copied,
            enabled: true,
        },
        Entry::Item { key: lang::key("Mostrar ventana"), action: actions.show_window, enabled: true },
        Entry::Item { key: CLOSE_FRONT, action: actions.close_front, enabled: false },
        Entry::Separator,
        Entry::Item {
            key: lang::key("Abrir carpeta de videos"),
            action: Arc::new(move || crate::opener::open_path(&folder_prefs.videos_dir())),
            enabled: true,
        },
        Entry::Item {
            key: lang::key("Ver registro"),
            action: Arc::new(|| {
                if let Some(f) = crate::log::file() {
                    crate::opener::open_path(&f);
                }
            }),
            enabled: true,
        },
        Entry::Separator,
        Entry::Item { key: lang::key("Salir del todo"), action: actions.quit, enabled: true },
    ]
}

impl TrayUi {
    pub fn new(prefs: Arc<Prefs>, actions: MenuActions) -> Arc<TrayUi> {
        let show_window = actions.show_window.clone();
        let entries = menu_entries(&prefs, actions);
        Arc::new(TrayUi {
            prefs,
            show_window,
            backend: OnceLock::new(),
            source: OnceLock::new(),
            st: Mutex::new(State {
                entries,
                status: Message::new(IDLE_WATCHING),
                last_icon_key: String::new(),
                last_tooltip: String::new(),
                last_tooltip_at: None,
                last_menu: Vec::new(),
                clicks: VecDeque::new(),
                next_tag: 1,
            }),
            icons: Mutex::new(HashMap::new()),
        })
    }

    /// Puts the icon up. Must run on the main thread; on Windows it then runs the message loop and never returns.
    /// `ready` runs once the backend is there (the clipboard can be read).
    pub fn run(
        self: &Arc<Self>,
        source: Arc<dyn Source>,
        ready: impl FnOnce() + Send + 'static,
        on_clip: impl Fn() + Send + Sync + 'static,
    ) {
        let _ = self.source.set(source);
        self.follow_prefs();
        let me = self.clone();
        lang::add_listener(move || {
            // language changed: labels from their keys, the status line and tooltip anew
            me.sync_menu();
            me.refresh();
        });
        let (me, clicked) = (self.clone(), self.clone());
        let show = self.show_window.clone();
        let events = Events {
            click: Box::new(move |i| me.activate(i)),
            clip: Box::new(on_clip),
            activate: Box::new(move || show()),
            notified: Box::new(move |tag| clicked.notification_clicked(tag)),
        };
        #[cfg(not(windows))]
        {
            let backend = mac::start(events);
            self.install(backend);
            ready();
            mac::park();
        }
        #[cfg(windows)]
        {
            let me = self.clone();
            windows::run(events, move |backend| {
                me.install(backend);
                std::thread::spawn(ready);
            });
        }
    }

    fn install(&self, backend: Arc<dyn Backend>) {
        let (png, template) = self.idle_icon();
        backend.set_icon(&png, template);
        backend.set_tooltip(crate::platform::APP_NAME);
        let _ = self.backend.set(backend);
        self.sync_menu();
    }

    pub fn clipboard(&self) -> Option<Arc<dyn Clipboard>> {
        self.backend.get().map(|b| b.clipboard())
    }

    /// The two switches can also be flipped in the windows.
    fn follow_prefs(self: &Arc<Self>) {
        let me = Arc::downgrade(self);
        self.prefs.on_change(move |k| {
            let Some(me) = me.upgrade() else { return };
            match k {
                key::WATCHING => {
                    me.set_check(WATCH, me.prefs.is_watching());
                    me.status_idle();
                }
                key::NOTIFICATIONS => me.set_check(NOTIFY, me.prefs.notifications()),
                _ => {}
            }
        });
    }

    /// The menu entry with this label key.
    fn with_entry(&self, key: &str, change: impl FnOnce(&mut Entry)) {
        if let Some(e) = self.st.lock().unwrap().entries.iter_mut().find(|e| e.key() == Some(key)) {
            change(e);
        }
        self.sync_menu();
    }

    fn set_check(&self, key: &str, value: bool) {
        self.with_entry(key, |e| {
            if let Entry::Check { on, .. } = e {
                *on = value;
            }
        });
    }

    /// The front came or went (any thread): "Cerrar interfaz" follows.
    pub fn front_connected(&self, connected: bool) {
        self.with_entry(CLOSE_FRONT, |e| {
            if let Entry::Item { enabled, .. } = e {
                *enabled = connected;
            }
        });
    }

    /// A line of the menu was chosen.
    fn activate(&self, index: usize) {
        let action: Option<Box<dyn FnOnce() + Send>> = {
            let mut s = self.st.lock().unwrap();
            match s.entries.get_mut(index) {
                Some(Entry::Item { action, enabled: true, .. }) => {
                    let a = action.clone();
                    Some(Box::new(move || a()))
                }
                Some(Entry::Check { on, toggle, .. }) => {
                    *on = !*on;
                    let (t, v) = (toggle.clone(), *on);
                    Some(Box::new(move || t(v)))
                }
                _ => None,
            }
        };
        if let Some(a) = action {
            self.sync_menu(); // a toggled check mark shows at once

            // off the reader / message-loop thread: an action may take a while (quit waits for nothing, but
            // "Descargar enlace copiado ahora" reads the clipboard through the very helper this thread reads)
            std::thread::spawn(a);
        }
    }

    /// Sends the menu if any label, check mark or enabled state changed since the last time.
    fn sync_menu(&self) {
        let Some(b) = self.backend.get() else { return };
        let lines = {
            let mut s = self.st.lock().unwrap();
            let status = s.status.text();
            let lines: Vec<Line> = s
                .entries
                .iter()
                .map(|e| match e {
                    Entry::Separator => Line::Separator,
                    Entry::Status => Line::Item { label: status.clone(), enabled: false, checked: None },
                    Entry::Item { key, enabled, .. } => Line::Item { label: t(key), enabled: *enabled, checked: None },
                    Entry::Check { key, on, .. } => Line::Item { label: t(key), enabled: true, checked: Some(*on) },
                })
                .collect();
            if lines == s.last_menu {
                return;
            }
            s.last_menu.clone_from(&lines);
            lines
        };
        b.set_menu(&lines);
    }

    /// Opens the menu-bar menu as a click would, or closes it. False without the native item.
    pub fn toggle_menu(&self) -> bool {
        self.backend.get().is_some_and(|b| b.toggle_menu())
    }

    pub fn last_tooltip(&self) -> String {
        self.st.lock().unwrap().last_tooltip.clone()
    }

    fn icon(&self, key: &str, make: impl FnOnce() -> Vec<u8>) -> Arc<Vec<u8>> {
        let mut icons = self.icons.lock().unwrap();
        if icons.len() >= ICON_CACHE_MAX && !icons.contains_key(key) {
            icons.clear();
        }
        icons.entry(key.to_string()).or_insert_with(|| Arc::new(make())).clone()
    }

    /// Nothing pending: macOS shows the download arrow as a template image (tinted to suit the bar); Windows the
    /// aqua tile with its arrow (a fixed white arrow would vanish on a light taskbar). The PNG, and whether it is a
    /// template.
    fn idle_icon(&self) -> (Arc<Vec<u8>>, bool) {
        if crate::platform::WINDOWS {
            (self.icon(&icon_key(Palette::IDLE, None, -1), || Self::tile(Palette::IDLE, None, -1)), false)
        } else {
            (self.icon(ARROW_ICON, || instatray_icon::render_tray_arrow(TRAY_PX)), true)
        }
    }

    /// A notification unless muted (`wanted` false: the tray icon and the window still show it), its click kept.
    fn post(&self, wanted: bool, title: &str, text: &str, click: Click) {
        if !wanted {
            crate::log::write(format!("Notification muted: {title} — {text}"));
            return;
        }
        crate::log::write(format!("Notification: {title} — {text}"));
        let tag = {
            let mut st = self.st.lock().unwrap();
            let tag = st.next_tag;
            st.next_tag += 1;
            keep_last(&mut st.clicks, (tag, click), CLICKS_KEPT);
            tag
        };
        if let Some(b) = self.backend.get() {
            b.notify(title, text, tag);
        }
    }

    /// A notification was clicked: its video plays (a file gone or a tag forgotten: the window shows instead).
    /// Off the tray's thread: the file check may touch a folder macOS asks about.
    fn notification_clicked(&self, tag: u64) {
        let click = self.st.lock().unwrap().clicks.iter().find(|(t, _)| *t == tag).map(|(_, c)| c.clone());
        let show = self.show_window.clone();
        std::thread::spawn(move || match click {
            Some(Click::Play(file)) if file.is_file() => crate::opener::open(&file.to_string_lossy()),
            _ => show(),
        });
    }

    /// A site-colored (or aqua) tile: the badge, else the arrow; filled to `step` percent (-1: not at all).
    fn tile(palette: Palette, badge: Option<&str>, step: i32) -> Vec<u8> {
        let level = (step >= 0).then_some(step as f32 / 100.0);
        instatray_icon::render(TRAY_PX, palette, badge.map_or(Mark::Arrow, Mark::Badge), level)
    }

    /// "YouTube · Me at the zoo — 45% · 2.1 MB/s · quedan 0:12 · +2 en cola"
    fn tooltip(src: &dyn Source, pending: usize) -> String {
        if src.is_paused() && pending > 0 {
            return if pending == 1 {
                t("InstaTray — cola en pausa, 1 pendiente")
            } else {
                lang::f("InstaTray — cola en pausa, %d pendientes", &[&pending])
            };
        }
        let current = src.current().filter(|j| !j.is_finished());
        let Some(j) = current else {
            if pending == 0 {
                return t("InstaTray — sin descargas");
            }
            return if src.tools_busy() {
                lang::f("InstaTray — %d en cola, actualizando herramientas", &[&pending])
            } else {
                lang::f("InstaTray — %d en cola", &[&pending])
            };
        };
        let s = j.snapshot();
        let mut sb = names::label(&j.link);
        if !s.title.trim().is_empty() {
            _ = write!(sb, " · {}", names::shorten(&s.title, TITLE_CHARS));
        }
        sb += " — ";
        sb += &s.progress_line(false);
        if pending > 1 {
            _ = write!(sb, " · {}", lang::f("+%d en cola", &[&(pending - 1)]));
        }
        if s.attempt > 0 {
            _ = write!(sb, " · {}", lang::f("reintento %d", &[&s.attempt]));
        }
        sb
    }
}

/// Adds `item`, forgetting the oldest past `max` (what the notifications remember).
fn keep_last<T>(list: &mut VecDeque<T>, item: T, max: usize) {
    list.push_back(item);
    while list.len() > max {
        list.pop_front();
    }
}

/// The icon cache's key, also logged: "PALETTE:badge:fill step".
fn icon_key(palette: Palette, badge: Option<&str>, step: i32) -> String {
    format!("{}:{}:{}", palette.name(), badge.unwrap_or("-"), step)
}

impl Ui for TrayUi {
    fn status(&self, m: &Message) {
        self.st.lock().unwrap().status.clone_from(m);
        self.sync_menu();
    }

    /// Nothing happening: what to do next (the clipboard switch itself is the menu's next line).
    fn status_idle(&self) {
        self.status(&Message::new(if self.prefs.is_watching() { IDLE_WATCHING } else { IDLE_NOT_WATCHING }));
    }

    fn notify(&self, title: &str, text: &str) {
        self.post(self.prefs.notifications(), title, text, Click::Window);
    }

    fn notify_done(&self, title: &str, text: &str, file: &Path) {
        self.post(self.prefs.notify_done(), title, text, Click::Play(file.to_path_buf()));
    }

    /// Idle: the download arrow. Busy: tile in the active site's color with the number of pending downloads
    /// (current one + queue), or the percentage when there is only one.
    fn refresh(&self) {
        let (Some(src), Some(b)) = (self.source.get(), self.backend.get()) else { return };
        let pending = src.pending_count();
        let site = src.active_site();
        let palette = match site {
            Some(s) if pending > 0 => Palette::for_site(s.name()),
            _ => Palette::IDLE,
        };
        let idle = palette == Palette::IDLE;
        let pct = if idle { -1 } else { src.active_percent() };
        // One item: the number is its download percentage. Several: how many are pending.
        // (one item with unknown progress, e.g. gallery-dl: the site-colored tile shows the download arrow)
        let badge: Option<String> = if idle {
            None
        } else if pending == 1 {
            (pct >= 0).then(|| format!("{pct}%"))
        } else if pending > BADGE_MAX {
            Some(format!("{BADGE_MAX}+"))
        } else {
            Some(pending.to_string())
        };
        let step = if pct < 0 { -1 } else { pct / FILL_STEP * FILL_STEP };
        let key = icon_key(palette, badge.as_deref(), step);
        let tip = Self::tooltip(src.as_ref(), pending);
        let (icon_changed, tip_changed) = {
            let mut s = self.st.lock().unwrap();
            let changed = (s.last_icon_key != key, s.last_tooltip != tip);
            s.last_icon_key.clone_from(&key);
            s.last_tooltip.clone_from(&tip);
            s.last_tooltip_at = Some(Instant::now());
            changed
        };
        if icon_changed {
            crate::log::write(format!("Tray icon -> {key}"));
            let (png, template) = if idle {
                self.idle_icon()
            } else {
                (self.icon(&key, || Self::tile(palette, badge.as_deref(), step)), false)
            };
            b.set_icon(&png, template);
        }
        if tip_changed {
            b.set_tooltip(&tip);
        }
    }

    fn refresh_tooltip(&self) {
        let (Some(src), Some(b)) = (self.source.get(), self.backend.get()) else { return };
        {
            let s = self.st.lock().unwrap();
            if s.last_tooltip_at.is_some_and(|at| at.elapsed() < TOOLTIP_EVERY) {
                return;
            }
        }
        let tip = Self::tooltip(src.as_ref(), src.pending_count());
        {
            let mut s = self.st.lock().unwrap();
            if tip == s.last_tooltip {
                return;
            }
            s.last_tooltip.clone_from(&tip);
            s.last_tooltip_at = Some(Instant::now());
        }
        b.set_tooltip(&tip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::job::{Job, Status};
    use instatray_engine::Link;

    /// A backend that remembers what it was given.
    #[derive(Default)]
    struct Recorder {
        /// Each icon: its PNG, and whether it went as a template.
        icons: Mutex<Vec<(Vec<u8>, bool)>>,
        tips: Mutex<Vec<String>>,
        menus: Mutex<Vec<Vec<Line>>>,
        notes: Mutex<Vec<String>>,
        tags: Mutex<Vec<u64>>,
    }

    impl Backend for Recorder {
        fn set_icon(&self, png: &[u8], template: bool) {
            self.icons.lock().unwrap().push((png.to_vec(), template));
        }
        fn set_tooltip(&self, text: &str) {
            self.tips.lock().unwrap().push(text.into());
        }
        fn set_menu(&self, lines: &[Line]) {
            self.menus.lock().unwrap().push(lines.to_vec());
        }
        fn toggle_menu(&self) -> bool {
            true
        }
        fn notify(&self, title: &str, text: &str, tag: u64) {
            self.notes.lock().unwrap().push(format!("{title}: {text}"));
            self.tags.lock().unwrap().push(tag);
        }
        fn clipboard(&self) -> Arc<dyn Clipboard> {
            unreachable!("not read here")
        }
    }

    #[derive(Default)]
    struct Queue {
        pending: usize,
        current: Option<JobRef>,
        paused: bool,
        busy: bool,
    }

    impl QueueStatus for Queue {
        fn is_paused(&self) -> bool {
            self.paused
        }
        fn tools_busy(&self) -> bool {
            self.busy
        }
    }

    impl Source for Queue {
        fn pending_count(&self) -> usize {
            self.pending
        }
        fn active_site(&self) -> Option<Site> {
            self.current.as_ref().map(|j| j.link.site)
        }
        fn active_percent(&self) -> i32 {
            self.current.as_ref().map_or(-1, |j| j.state().percent)
        }
        fn current(&self) -> Option<JobRef> {
            self.current.clone()
        }
    }

    /// The menu actions that ran, by name.
    type Ran = Arc<Mutex<Vec<&'static str>>>;

    fn tray() -> (Arc<TrayUi>, Arc<Recorder>, Ran) {
        let done = Arc::new(Mutex::new(Vec::new()));
        let act = |name: &'static str| -> Action {
            let d = done.clone();
            Arc::new(move || d.lock().unwrap().push(name))
        };
        let actions = MenuActions {
            show_window: act("show"),
            download_copied: act("copied"),
            close_front: act("close"),
            quit: act("quit"),
        };
        let tray = TrayUi::new(Arc::new(Prefs::memory(crate::prefs::Props::new())), actions);
        tray.follow_prefs();
        let backend = Arc::new(Recorder::default());
        tray.install(backend.clone());
        (tray, backend, done)
    }

    fn labels(menu: &[Line]) -> Vec<String> {
        menu.iter()
            .map(|l| match l {
                Line::Separator => "—".into(),
                Line::Item { label, enabled, checked } => {
                    let mark = match checked {
                        Some(true) => "[x] ",
                        Some(false) => "[ ] ",
                        None => "",
                    };
                    format!("{mark}{label}{}", if *enabled { "" } else { " (off)" })
                }
            })
            .collect()
    }

    fn last_menu(b: &Recorder) -> Vec<String> {
        labels(b.menus.lock().unwrap().last().expect("a menu"))
    }

    fn wait_until(what: &str, f: impl Fn() -> bool) {
        for _ in 0..300 {
            if f() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("timed out waiting for {what}");
    }

    #[test]
    fn the_menu_and_what_it_does() {
        let (tray, b, done) = tray();
        let templates: Vec<bool> = b.icons.lock().unwrap().iter().map(|i| i.1).collect();
        assert_eq!(templates, [!crate::platform::WINDOWS], "the arrow, tinted on macOS");
        assert_eq!(
            last_menu(&b),
            [
                "Listo — copia un enlace de video (off)",
                "—",
                "[x] Vigilar portapapeles",
                "[x] Avisar si una descarga falla",
                "Descargar enlace copiado ahora",
                "Mostrar ventana",
                "Cerrar interfaz (off)",
                "—",
                "Abrir carpeta de videos",
                "Ver registro",
                "—",
                "Salir del todo",
            ]
        );
        tray.front_connected(true);
        assert_eq!(last_menu(&b)[6], "Cerrar interfaz");
        tray.activate(6);
        tray.activate(4);
        tray.activate(0); // the status line does nothing
        wait_until("the actions", || done.lock().unwrap().len() == 2);

        // the watcher's switch: the choice changes, and the idle line says what to do instead
        tray.activate(2); // "Vigilar portapapeles"
        wait_until("watching off", || !tray.prefs.is_watching());
        wait_until("the menu follows", || last_menu(&b)[2] == "[ ] Vigilar portapapeles");
        tray.status_idle();
        assert_eq!(last_menu(&b)[0], "Listo — pega un enlace en la ventana (off)");
        // flipped elsewhere (the window): the menu follows too
        tray.prefs.set_notifications(false);
        assert_eq!(last_menu(&b)[3], "[ ] Avisar si una descarga falla");
        let menus = b.menus.lock().unwrap().len();
        tray.prefs.set_notifications(false);
        assert_eq!(b.menus.lock().unwrap().len(), menus, "an unchanged menu is not sent again");

        tray.status(&Message::new("Ya descargado: %s").arg("YouTube abc"));
        assert_eq!(last_menu(&b)[0], "Ya descargado: YouTube abc (off)");
        assert!(tray.toggle_menu());
    }

    #[test]
    fn notifications_only_when_wanted() {
        let (tray, b, _) = tray();
        tray.notify("Falló", "YouTube abc");
        tray.prefs.set_notifications(false);
        tray.notify("Falló", "otra");
        assert_eq!(b.notes.lock().unwrap().as_slice(), ["Falló: YouTube abc"]);
    }

    /// A finished download notifies unless muted; a click whose video is gone (or a failure's) shows the window.
    #[test]
    fn finished_downloads_notify_and_clicks_come_back() {
        let (tray, b, done) = tray();
        let gone = Path::new("/nonexistent/instatray/a.mp4");
        tray.notify_done("Descargado", "YouTube abc", gone);
        tray.notify("Falló", "YouTube def");
        tray.prefs.set_notify_done(false);
        tray.notify_done("Descargado", "otra", gone);
        assert_eq!(b.notes.lock().unwrap().as_slice(), ["Descargado: YouTube abc", "Falló: YouTube def"]);
        let tags = b.tags.lock().unwrap().clone();
        assert_eq!(tags.len(), 2);
        assert_ne!(tags[0], tags[1]);
        assert_eq!(tray.st.lock().unwrap().clicks[0].1, Click::Play(gone.to_path_buf()));
        for (i, tag) in tags.into_iter().chain([999]).enumerate() {
            tray.notification_clicked(tag);
            // the click runs on its own thread
            for _ in 0..200 {
                if done.lock().unwrap().len() > i {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert_eq!(done.lock().unwrap().as_slice(), ["show", "show", "show"]);
    }

    #[test]
    fn tooltip_says_what_is_going_on() {
        let tip = |q: &Queue| TrayUi::tooltip(q, q.pending);
        assert_eq!(tip(&Queue::default()), "InstaTray — sin descargas");
        assert_eq!(
            tip(&Queue { paused: true, pending: 1, ..Queue::default() }),
            "InstaTray — cola en pausa, 1 pendiente"
        );
        assert_eq!(
            tip(&Queue { paused: true, pending: 3, ..Queue::default() }),
            "InstaTray — cola en pausa, 3 pendientes"
        );
        assert_eq!(tip(&Queue { pending: 2, ..Queue::default() }), "InstaTray — 2 en cola");
        assert_eq!(
            tip(&Queue { pending: 2, busy: true, ..Queue::default() }),
            "InstaTray — 2 en cola, actualizando herramientas"
        );
        let j = Job::new(Link::new(Site::YOUTUBE, "yt:abc".into(), "https://youtu.be/abc".into()), 0);
        {
            let mut s = j.state();
            s.status = Status::DOWNLOADING;
            s.percent = -1;
        }
        let q = Queue { pending: 1, current: Some(j.clone()), ..Queue::default() };
        assert_eq!(tip(&q), "YouTube — preparando…");
        {
            let mut s = j.state();
            s.title = "Me at the zoo".into();
            s.percent = 45;
            s.speed = "2.1 MB/s".into();
            s.eta = "0:12".into();
            s.attempt = 1;
        }
        let q = Queue { pending: 3, current: Some(j), ..Queue::default() };
        assert_eq!(tip(&q), "YouTube · Me at the zoo — 45% · 2.1 MB/s · quedan 0:12 · +2 en cola · reintento 1");
    }

    #[test]
    fn icon_and_badge_follow_the_queue() {
        let (tray, b, _) = tray();
        let j = Job::new(Link::new(Site::YOUTUBE, "yt:abc".into(), "https://youtu.be/abc".into()), 0);
        j.state().status = Status::DOWNLOADING;
        j.state().percent = 47;
        let _ = tray.source.set(Arc::new(Queue { pending: 1, current: Some(j), ..Queue::default() }));
        tray.refresh();
        assert_eq!(tray.st.lock().unwrap().last_icon_key, "YOUTUBE:47%:45", "one download: its percentage");
        assert_eq!(b.icons.lock().unwrap().last().map(|i| i.1), Some(false), "a site tile is never tinted");
        assert!(tray.last_tooltip().contains("47%"));
        let (icons, tips) = (b.icons.lock().unwrap().len(), b.tips.lock().unwrap().len());
        tray.refresh();
        assert_eq!(b.icons.lock().unwrap().len(), icons, "the same icon is not sent again");
        assert_eq!(b.tips.lock().unwrap().len(), tips, "nor the same tooltip");
        tray.refresh_tooltip(); // within the second: nothing new
        assert_eq!(b.tips.lock().unwrap().len(), tips);
    }

    #[test]
    fn the_idle_icon_is_the_same_at_start_and_after_work() {
        let (tray, b, _) = tray();
        let _ = tray.source.set(Arc::new(Queue::default()));
        tray.st.lock().unwrap().last_icon_key = "YOUTUBE:2:-1".into(); // as after a download
        tray.refresh();
        let icons = b.icons.lock().unwrap();
        assert_eq!(icons.len(), 2);
        assert_eq!(icons[1], icons[0], "idle again: the icon it started with");
    }

    #[test]
    fn the_icon_cache_stays_small() {
        let (tray, _, _) = tray();
        for pct in 0..100 {
            let _ = tray.icon(&icon_key(Palette::IDLE, Some(&format!("{pct}%")), -1), || vec![0]);
        }
        assert!(tray.icons.lock().unwrap().len() <= ICON_CACHE_MAX);
    }
}
