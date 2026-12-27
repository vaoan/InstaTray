//! "Ajustes" (port of SettingsDialog.java): the options set once (folder, clipboard, retries, notifications,
//! quality, language, theme, login), the cookie files per site and the machine's upkeep (leftovers, tools). Every
//! control saves what the user picks as a "set" at once; what looks at the machine is asked of the back and
//! answers later. What it says is `settings_view.rs`; settings.slint paints it.

use crate::downloads::entry;
use crate::remote::Remote;
use crate::settings_view::{self as sv, APPEARANCES, DELAYS, LANGUAGES, RETRIES};
use crate::{placement, theme, tiles};
use crate::{CookieLine, Grid, MenuEntry, PickRow, SettingsWindow, Theme};
use instatray::autostart::Status;
use instatray::hosts::{CookieRow, Residue};
use instatray::lang::{self, t};
use instatray_engine::{Quality, Site};
use slint::{CloseRequestResponse, ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// What Sí / No on the sheet do.
type Answer = Box<dyn FnOnce(&Settings, bool)>;

struct State {
    /// Sites with a quality menu, in the Calidad tab's order.
    sites: Vec<Site>,
    /// None until the back answers, and while a change is on its way (clicks are ignored then).
    autostart: Option<Status>,
    cookie_rows: Vec<CookieRow>,
    /// The texts the Calidad menus show: rebuilt only when they change.
    picks_shown: Vec<String>,
    installing: bool,
    answer: Option<Answer>,
    english: bool,
}

pub struct Settings {
    pub ui: SettingsWindow,
    remote: Arc<Remote>,
    st: RefCell<State>,
    /// What closing does (the owner lets it go).
    pub on_close: RefCell<Rc<dyn Fn()>>,
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<Settings>>> = const { RefCell::new(None) };
}

/// The window, if it is open (replies from the back find it here).
pub fn with(f: impl FnOnce(&Rc<Settings>)) {
    if let Some(s) = CURRENT.with(|c| c.borrow().clone()) {
        f(&s);
    }
}

/// Lets the window go.
pub fn forget() {
    CURRENT.with(|c| *c.borrow_mut() = None);
}

pub fn is_open() -> bool {
    CURRENT.with(|c| c.borrow().is_some())
}

impl Settings {
    /// Builds the window (not shown). sites: the Calidad tab's (the yt-dlp sites; the previews pass a few).
    pub fn new(remote: &Arc<Remote>, sites: Vec<Site>) -> Result<Rc<Settings>, slint::PlatformError> {
        let ui = SettingsWindow::new()?;
        theme::install(&ui.global::<Theme>(), &ui.global::<Grid>(), remote.prefs().appearance());
        ui.set_app_icon(tiles::app_icon(128));
        ui.set_windows(cfg!(windows));
        let s = Rc::new(Settings {
            ui,
            remote: remote.clone(),
            st: RefCell::new(State {
                sites,
                autostart: None,
                cookie_rows: Vec::new(),
                picks_shown: Vec::new(),
                installing: false,
                answer: None,
                english: lang::is_english(),
            }),
            on_close: RefCell::new(Rc::new(|| {})),
        });
        s.wire();
        CURRENT.with(|c| *c.borrow_mut() = Some(s.clone()));
        remote.on_state("settings", || with(|s| s.reload()));
        s.load();
        s.ui.set_clean_help(sv::clean_help().into());
        s.ui.set_startup_help(t("Revisando…").into());
        s.ui.set_tools_text(t("Revisando…").into());
        Ok(s)
    }

    fn wire(self: &Rc<Self>) {
        let ui = &self.ui;
        macro_rules! on {
            ($set:ident, |$s:ident $(, $a:ident)*| $body:expr) => {{
                let w = Rc::downgrade(self);
                ui.$set(move |$($a),*| {
                    if let Some($s) = w.upgrade() {
                        $body
                    }
                });
            }};
        }
        on!(on_theme_picked, |s, i| s.pick(&APPEARANCES, i, super::prefs::Prefs::set_appearance));
        on!(on_language_picked, |s, i| s.pick(&LANGUAGES, i, super::prefs::Prefs::set_language));
        on!(on_retries_picked, |s, i| s.pick(&RETRIES, i, super::prefs::Prefs::set_max_retries));
        on!(on_delay_picked, |s, i| s.pick(&DELAYS, i, super::prefs::Prefs::set_retry_delay_sec));
        on!(on_quality_picked, |s, i| s.pick(Quality::values(), i, super::prefs::Prefs::set_quality));
        on!(on_site_quality_picked, |s, row, i| {
            let site = s.st.borrow().sites.get(row as usize).copied();
            if let (Some(site), Some(q)) = (site, sv::site_picks().get(i as usize)) {
                s.remote.prefs().set_site_quality(site, *q);
                s.load();
            }
        });
        on!(on_flip, |s, key| s.flip(&key));
        on!(on_change_folder, |s| {
            s.remote.choose_videos_dir(); // the system's picker; blocks like a modal dialog
            s.load();
        });
        on!(on_startup_toggled, |s| s.flip_autostart());
        on!(on_clean, |s| s.clean());
        on!(on_install, |s| s.install());
        on!(on_cookie_remove, |s, i| {
            if let Some(site) = s.cookie_site(i) {
                s.remote.prefs().set_chosen_cookies(site, None);
                s.refresh_cookies();
            }
        });
        on!(on_cookie_choose, |s, i| {
            if let Some(site) = s.cookie_site(i) {
                s.remote.choose_cookie_file(site);
                s.refresh_cookies();
            }
        });
        on!(on_cookie_toggled, |s, i| {
            let row = s.st.borrow().cookie_rows.get(i as usize).cloned();
            if let Some(row) = row {
                s.remote.prefs().set_site_on(row.site, !row.on);
                s.refresh_cookies();
            }
        });
        on!(on_confirm_answered, |s, yes| {
            s.ui.set_confirm_open(false);
            s.ui.invoke_focus_keys();
            let answer = s.st.borrow_mut().answer.take();
            if let Some(a) = answer {
                a(&s, yes);
            }
        });
        on!(on_close_window, |s| (s.on_close.borrow().clone())());
        on!(on_refit, |s| s.fit());
        let w = Rc::downgrade(self);
        self.ui.window().on_close_requested(move || {
            if let Some(s) = w.upgrade() {
                (s.on_close.borrow().clone())();
            }
            CloseRequestResponse::HideWindow
        });
    }

    /// Re-reads every value, asks the back for what it looks up, shows the window.
    pub fn open(self: &Rc<Self>) {
        self.load();
        self.ask_machine();
        self.ask_autostart();
        if let Err(e) = self.ui.show() {
            eprintln!("InstaTray front: can't show Ajustes: {e}");
            return;
        }
        self.ui.invoke_focus_keys();
        self.fit();
    }

    /// The cookie lines, the cookie rows and the tools: what the back reads from the disk (again after the
    /// language changes: it writes them in its language).
    fn ask_machine(&self) {
        self.ui.set_cookies_summary(t("Buscando cookies…").into());
        self.remote.cookies_summary(|text| {
            with(|s| {
                s.ui.set_cookies_summary(text.into());
                s.fit();
            });
        });
        self.refresh_rows();
        self.remote.missing_tools(|missing| {
            with(|s| {
                if !s.st.borrow().installing {
                    s.ui.set_tools_text(sv::tools_text(&missing).into()); // an install keeps its progress line
                    s.fit();
                }
            });
        });
    }

    fn ask_autostart(&self) {
        self.remote.autostart(|status| with(|s| s.show_autostart(status)));
    }

    /// After each state: the choices, the theme and the language (texts the back wrote are asked again).
    pub fn reload(&self) {
        let english = lang::is_english();
        let switched = std::mem::replace(&mut self.st.borrow_mut().english, english) != english;
        self.load();
        if switched {
            self.ui.set_clean_help(sv::clean_help().into());
            let status = self.st.borrow().autostart.clone();
            if let Some(status) = status {
                self.show_autostart(status);
            }
            if self.ui.window().is_visible() {
                self.ask_machine();
            }
        }
    }

    /// Every control shows the saved value.
    fn load(&self) {
        let p = self.remote.prefs();
        crate::look::apply(p.language());
        self.ui.global::<Theme>().set_mode(theme::mode(p.appearance()));
        let ui = &self.ui;
        let (appearance, language) = (p.appearance(), p.language());
        ui.set_theme_text(sv::appearance_text(appearance).into());
        ui.set_theme_options(menu(APPEARANCES.iter().map(|a| (sv::appearance_text(*a), *a == appearance))));
        ui.set_language_text(sv::language_text(language).into());
        ui.set_language_options(menu(LANGUAGES.iter().map(|c| (sv::language_text(*c), *c == language))));
        let (retries, delay) = (p.max_retries(), p.retry_delay_sec());
        ui.set_retries_text(sv::retries_text(retries).into());
        ui.set_retries_options(menu(RETRIES.iter().map(|n| (sv::retries_text(*n), *n == retries))));
        ui.set_delay_text(sv::delay_text(delay).into());
        ui.set_delay_options(menu(DELAYS.iter().map(|n| (sv::delay_text(*n), *n == delay))));
        ui.set_folder_text(self.remote.mirror.lock().unwrap().videos_folder.clone().into());
        ui.set_subfolders(p.subfolders());
        ui.set_watching(p.is_watching());
        ui.set_embeds(p.embeds());
        ui.set_fast(p.fast());
        ui.set_front_at_start(p.front_at_start());
        ui.set_notify(p.notifications());
        let general = p.quality();
        ui.set_quality_text(sv::quality_text(general).into());
        ui.set_quality_options(menu(Quality::values().iter().map(|q| (sv::quality_text(*q), *q == general))));
        ui.set_version_text(lang::f("Versión %s", &[&env!("CARGO_PKG_VERSION")]).into());
        self.load_picks(general);
    }

    /// The Calidad tab's site menus, rebuilt only when one of them reads differently.
    fn load_picks(&self, general: Quality) {
        let p = self.remote.prefs();
        let sites = self.st.borrow().sites.clone();
        let picks = sv::site_picks();
        let texts: Vec<String> = sites
            .iter()
            .flat_map(|site| {
                let own = p.site_quality(*site);
                [instatray::names::folder_name(*site).to_string(), sv::site_pick_text(own, general)]
            })
            .collect();
        if texts == self.st.borrow().picks_shown {
            return;
        }
        let rows: Vec<PickRow> = sites
            .iter()
            .map(|site| {
                let own = p.site_quality(*site);
                PickRow {
                    name: t(instatray::names::folder_name(*site)).into(),
                    text: sv::site_pick_text(own, general).into(),
                    options: menu(picks.iter().map(|q| (sv::site_pick_text(*q, general), *q == own))),
                }
            })
            .collect();
        self.ui.set_site_qualities(ModelRc::new(VecModel::from(rows)));
        self.st.borrow_mut().picks_shown = texts;
    }

    /// A menu's choice saved, then every control again (e.g. "Predeterminada (…)" names the general cap).
    fn pick<T: Copy>(&self, values: &[T], i: i32, save: impl Fn(&crate::prefs::Prefs, T)) {
        if let Some(v) = values.get(i as usize) {
            save(self.remote.prefs(), *v);
            self.load();
        }
    }

    /// A switch backed by one settings.properties key.
    fn flip(&self, key: &str) {
        let p = self.remote.prefs();
        match key {
            "subfolders" => p.set_subfolders(!p.subfolders()),
            "watching" => p.set_watching(!p.is_watching()),
            "embeds" => p.set_embeds(!p.embeds()),
            "fast" => p.set_fast(!p.fast()),
            "frontAtStart" => p.set_front_at_start(!p.front_at_start()),
            "notifications" => p.set_notifications(!p.notifications()),
            _ => return,
        }
        self.load();
    }

    // ---------------------------------------------------------------- Inicio

    fn show_autostart(&self, status: Status) {
        let (on, help, tip) = sv::autostart_view(&status);
        self.ui.set_startup(on);
        self.ui.set_startup_help(help.into());
        self.ui.set_startup_tip(tip.into());
        self.st.borrow_mut().autostart = Some(status);
        self.fit();
    }

    fn flip_autostart(&self) {
        let Some(status) = self.st.borrow().autostart.clone() else { return };
        let Some(on) = sv::autostart_click(&status) else { return };
        self.st.borrow_mut().autostart = None; // ignores clicks until the answer
        self.ui.set_startup(on);
        self.remote.set_autostart(on, |status| with(|s| s.show_autostart(status)));
    }

    // ---------------------------------------------------------------- Cookies

    fn cookie_site(&self, row: i32) -> Option<Site> {
        self.st.borrow().cookie_rows.get(row as usize).map(|r| r.site)
    }

    fn refresh_rows(&self) {
        self.remote.cookie_rows(|rows| with(|s| s.show_cookie_rows(rows)));
    }

    /// The Cookies tab's rows and the General tab's line, again.
    fn refresh_cookies(&self) {
        self.refresh_rows();
        self.remote.cookies_summary(|text| with(|s| s.ui.set_cookies_summary(text.into())));
    }

    fn show_cookie_rows(&self, rows: Vec<CookieRow>) {
        let lines: Vec<CookieLine> = rows
            .iter()
            .map(|r| CookieLine {
                name: r.name.clone().into(),
                file: sv::cookie_file_text(r).into(),
                tip: r.file.as_ref().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default().into(),
                chosen: r.chosen,
                on: r.on,
            })
            .collect();
        self.ui.set_cookie_rows(ModelRc::new(VecModel::from(lines)));
        self.st.borrow_mut().cookie_rows = rows;
    }

    // ---------------------------------------------------------------- Mantenimiento, Requisitos

    /// Looks for leftovers, says how much they are, deletes them for good after a Yes (No by default).
    fn clean(&self) {
        self.ui.set_clean_enabled(false);
        self.ui.set_clean_help(t("Buscando…").into());
        self.remote.find_residue(|r| with(|s| s.residue_found(r)));
    }

    fn residue_found(&self, r: Residue) {
        let note = sv::unreadable_note(&r);
        let Some(question) = sv::residue_question(&r) else {
            self.ui.set_clean_help(format!("{}{note}", t("No hay residuos.")).into());
            self.ui.set_clean_enabled(true);
            self.fit();
            return;
        };
        self.confirm(
            question,
            false,
            Box::new(move |s, yes| {
                if !yes {
                    s.ui.set_clean_help(sv::clean_help().into());
                    s.ui.set_clean_enabled(true);
                    return;
                }
                s.remote.delete_residue(&r, move |text| {
                    with(|s| {
                        s.ui.set_clean_help(format!("{text}{note}").into());
                        s.ui.set_clean_enabled(true);
                        s.fit();
                    });
                });
            }),
        );
    }

    fn install(&self) {
        self.ui.set_install_enabled(false);
        self.st.borrow_mut().installing = true;
        self.remote.install_tools(
            |line| {
                with(|s| {
                    s.ui.set_tools_text(line.into());
                    s.fit();
                });
            },
            || {
                with(|s| {
                    s.st.borrow_mut().installing = false;
                    s.ui.set_install_enabled(true);
                });
            },
        );
    }

    /// The yes/no sheet; `yes_default` false = Enter answers No (questions that delete files).
    fn confirm(&self, question: crate::Question, yes_default: bool, answer: Answer) {
        self.st.borrow_mut().answer = Some(answer);
        self.ui.set_confirm_question(question);
        self.ui.set_confirm_yes_default(yes_default);
        self.ui.set_confirm_open(true);
    }

    /// `pack()`, never taller than the screen (the General tab then scrolls).
    pub fn fit(&self) {
        if !self.ui.window().is_visible() {
            return;
        }
        let ui = self.ui.as_weak();
        placement::fit(self.ui.window(), self.ui.get_fit_height(), 640.0, move |cap| {
            if let Some(ui) = ui.upgrade() {
                ui.set_height_cap(cap);
            }
        });
    }
}

fn menu(items: impl Iterator<Item = (String, bool)>) -> ModelRc<MenuEntry> {
    ModelRc::new(VecModel::from(items.map(|(label, checked)| entry(&label, checked)).collect::<Vec<_>>()))
}
