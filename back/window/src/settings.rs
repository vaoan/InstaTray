//! "Ajustes": the options set once (folder, clipboard, retries, notifications,
//! quality, language, theme, login), the cookie files per site and the machine's upkeep (leftovers, tools). Every
//! control saves what the user picks as a "set" at once; what looks at the machine is asked of the back and
//! answers later. What it says is `settings_view.rs`; settings.slint paints it.

use crate::frame::{self, fit, update, Sheet};
use crate::pickers;
use crate::remote::{Remote, Window};
use crate::settings_view::{self as sv, DELAYS};
use crate::view::{self, choice};
use crate::words::{self, quality_text};
use crate::{CookieLine, GlyphKind, PickRow, PrefSwitch, SettingsTab, SettingsWindow};
use instatray_engine::{Quality, Site};
use instatray_shared::lang::{self, t};
use instatray_shared::message::Message;
use instatray_shared::names;
use instatray_shared::prefs::{Appearance, Prefs, Thumbnails};
use instatray_shared::replies::{AutostartStatus as Status, CookieRow, Residue};
use slint::{CloseRequestResponse, ComponentHandle, Model, ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

struct State {
    /// Sites with a quality menu, in the Calidad tab's order.
    sites: Vec<Site>,
    /// None until the back answers, and while a change is on its way (clicks are ignored then).
    autostart: Option<Status>,
    cookie_rows: Vec<CookieRow>,
    /// The texts the Calidad menus show: rebuilt only when they change.
    picks_shown: Vec<String>,
    installing: bool,
    /// The install's last progress line while it is shown (worded again when the language changes).
    tools_line: Option<Message>,
    /// What the back last said is missing (worded again when the language changes), None until it answers.
    missing: Option<Vec<String>>,
}

pub struct Settings {
    pub ui: SettingsWindow,
    remote: Arc<Remote>,
    st: RefCell<State>,
    sheet: Sheet<Settings>,
    language: frame::Language,
    /// What closing does (the owner lets it go).
    on_close: Rc<dyn Fn()>,
}

window_slot!(Settings);

impl Settings {
    /// Builds the window (not shown). sites: the Calidad tab's (the yt-dlp sites; the previews pass a few);
    /// `on_close`: what closing it does.
    pub fn new(
        remote: &Arc<Remote>,
        sites: Vec<Site>,
        on_close: Rc<dyn Fn()>,
    ) -> Result<Rc<Settings>, slint::PlatformError> {
        let ui = SettingsWindow::new()?;
        frame::dress(&ui, remote.prefs());
        let s = Rc::new(Settings {
            ui,
            remote: remote.clone(),
            st: RefCell::new(State {
                sites,
                autostart: None,
                cookie_rows: Vec::new(),
                picks_shown: Vec::new(),
                installing: false,
                tools_line: None,
                missing: None,
            }),
            sheet: Sheet::default(),
            language: frame::Language::default(),
            on_close,
        });
        s.wire();
        keep(&s);
        remote.on_state(Window::Settings, || with(|s| s.reload()));
        s.load();
        s.word();
        s.show_startup_checking();
        s.ui.set_tools_text(words::checking().into());
        Ok(s)
    }

    /// The texts worded here that only change with the language.
    fn word(&self) {
        self.ui.set_clean_help(sv::clean_help().into());
        self.ui.set_tools_help(sv::tools_help(cfg!(windows)).into());
        self.ui.set_version_text(lang::f("Versión %s", &[&env!("CARGO_PKG_VERSION")]).into());
    }

    fn wire(self: &Rc<Self>) {
        on!(self, on_tab_picked, |s, i| s.show_tab(s.tab_at(i as usize)));
        on!(self, on_show_tab, |s, tab| s.show_tab(Some(tab)));
        on!(self, on_tab_step, |s, delta, wrap| {
            let count = s.ui.get_tab_names().row_count();
            let at = (0..count).find(|&i| s.tab_at(i) == Some(s.ui.get_page())).unwrap_or(0);
            s.show_tab(s.tab_at(view::step(at, delta, count, wrap)));
        });
        on!(self, on_theme_picked, |s, i| s.pick(&Appearance::VALUES, i, Prefs::set_appearance));
        on!(self, on_language_picked, |s, i| s.pick(&lang::Choice::VALUES, i, Prefs::set_language));
        on!(self, on_thumbnails_picked, |s, i| s.pick(&Thumbnails::VALUES, i, Prefs::set_thumbnails));
        on!(self, on_retries_picked, |s, i| s.pick(&sv::retries(), i, Prefs::set_max_retries));
        on!(self, on_delay_picked, |s, i| s.pick(&DELAYS, i, Prefs::set_retry_delay_sec));
        on!(self, on_quality_picked, |s, i| s.pick(Quality::values(), i, Prefs::set_quality));
        on!(self, on_site_quality_picked, |s, row, i| {
            let site = s.st.borrow().sites.get(row as usize).copied();
            if let Some(site) = site {
                s.pick(&sv::site_picks(), i, |p, q| p.set_site_quality(site, q));
            }
        });
        on!(self, on_flip, |s, which| s.flip(which));
        on!(self, on_change_folder, |s| {
            pickers::choose_videos_dir(s.remote.prefs()); // the system's picker; blocks like a modal dialog
            s.load();
        });
        on!(self, on_startup_toggled, |s| s.flip_autostart());
        on!(self, on_clean, |s| s.clean());
        on!(self, on_install, |s| s.install());
        on!(self, on_cookie_remove, |s, i| s.change_cookies(i, |p, row| p.set_chosen_cookies(row.site, None)));
        on!(self, on_cookie_choose, |s, i| {
            // the system's picker, starting by the file the site uses now (the back said which)
            s.change_cookies(i, |p, row| pickers::choose_cookie_file(p, row.site, row.file.as_deref()));
        });
        on!(self, on_cookie_toggled, |s, i| s.change_cookies(i, |p, row| p.set_site_on(row.site, !row.on)));
        on!(self, state on_answered, |s, yes| s.sheet.answered(&s.ui, &s, yes));
        on!(self, state on_refit, |s| fit(&s.ui));
        close_with!(self, CloseRequestResponse::HideWindow);
    }

    /// Re-reads every value, asks the back for what it looks up, shows the window.
    pub fn open(self: &Rc<Self>) {
        self.load();
        self.ask_machine();
        self.ask_autostart();
        if !frame::show(&self.ui, "the Ajustes window") {
            return;
        }
        self.ui.invoke_focus_keys();
        fit(&self.ui);
    }

    /// The tab in place `i` (settings.slint's `tab-names`), when there is one.
    fn tab_at(&self, i: usize) -> Option<SettingsTab> {
        self.ui.get_tab_names().row_data(i).map(|t| t.tab)
    }

    /// Shows `tab` (None: stays where it was).
    pub fn show_tab(&self, tab: Option<SettingsTab>) {
        if let Some(tab) = tab {
            self.ui.set_page(tab);
        }
    }

    /// The cookie rows (and the General tab's cookie line) and the tools: what the back reads from the disk.
    fn ask_machine(&self) {
        self.ui.set_cookies_summary(t("Buscando cookies…").into());
        self.refresh_cookies();
        self.remote.missing_tools(|missing| {
            with(|s| {
                let installing = {
                    let mut st = s.st.borrow_mut();
                    st.missing = Some(missing);
                    if !st.installing {
                        st.tools_line = None; // an install keeps its progress line
                    }
                    st.installing
                };
                if !installing {
                    s.show_tools();
                }
            });
        });
    }

    /// Requisitos' title: the install's last line while one shows, else what is missing.
    fn show_tools(&self) {
        let (mark, text) = {
            let st = self.st.borrow();
            match (&st.tools_line, &st.missing) {
                (Some(line), _) => (GlyphKind::None, line.text()),
                (None, Some(missing)) => sv::tools_text(missing),
                (None, None) => (GlyphKind::None, words::checking()),
            }
        };
        self.ui.set_tools_mark(mark);
        self.ui.set_tools_text(text.into());
        fit(&self.ui);
    }

    fn ask_autostart(&self) {
        self.remote.autostart(|status| with(|s| s.show_autostart(status)));
    }

    /// After each state: the choices, the theme and the language (texts the back wrote are asked again).
    pub fn reload(&self) {
        self.load();
        if self.language.switched() {
            self.word();
            self.show_tools();
            let status = self.st.borrow().autostart.clone();
            match status {
                Some(status) => self.show_autostart(status),
                None => self.show_startup_checking(),
            }
            if self.ui.window().is_visible() {
                self.ask_machine();
            }
        }
    }

    /// Every control shows the saved value.
    fn load(&self) {
        let p = self.remote.prefs();
        frame::follow(&self.ui, p);
        let ui = &self.ui;
        let (text, entries) = choice(&Appearance::VALUES, p.appearance(), sv::appearance_text);
        ui.set_theme_text(text.into());
        update(&ui.get_theme_options(), entries, |m| ui.set_theme_options(m));
        let (text, entries) = choice(&lang::Choice::VALUES, p.language(), sv::language_text);
        ui.set_language_text(text.into());
        update(&ui.get_language_options(), entries, |m| ui.set_language_options(m));
        let (text, entries) = choice(&Thumbnails::VALUES, p.thumbnails(), sv::thumbnails_text);
        ui.set_thumbnails_text(text.into());
        update(&ui.get_thumbnails_options(), entries, |m| ui.set_thumbnails_options(m));
        let (text, entries) = choice(&sv::retries(), p.max_retries(), sv::retries_text);
        ui.set_retries_text(text.into());
        update(&ui.get_retries_options(), entries, |m| ui.set_retries_options(m));
        let (text, entries) = choice(&DELAYS, p.retry_delay_sec(), sv::delay_text);
        ui.set_delay_text(text.into());
        update(&ui.get_delay_options(), entries, |m| ui.set_delay_options(m));
        ui.set_folder_text(sv::videos_folder_label(p).into());
        ui.set_subfolders(p.subfolders());
        ui.set_watching(p.is_watching());
        ui.set_embeds(p.embeds());
        ui.set_fast(p.fast());
        ui.set_front_at_start(p.front_at_start());
        ui.set_notify(p.notifications());
        ui.set_notify_done(p.notify_done());
        let general = p.quality();
        let (text, entries) = choice(Quality::values(), general, quality_text);
        ui.set_quality_text(text.into());
        update(&ui.get_quality_options(), entries, |m| ui.set_quality_options(m));
        self.load_picks(general);
    }

    /// The Calidad tab's site menus, rebuilt only when one of them reads differently.
    fn load_picks(&self, general: Quality) {
        let p = self.remote.prefs();
        let picks = sv::site_picks();
        // each site: its name, the menu's text and entries
        let shown: Vec<(String, String, Vec<crate::MenuEntry>)> = self
            .st
            .borrow()
            .sites
            .iter()
            .map(|site| {
                let (text, entries) = choice(&picks, p.site_quality(*site), |q| sv::site_pick_text(q, general));
                (names::display(*site), text, entries)
            })
            .collect();
        let texts: Vec<String> = shown.iter().flat_map(|(name, text, _)| [name.clone(), text.clone()]).collect();
        if texts == self.st.borrow().picks_shown {
            return;
        }
        let rows: Vec<PickRow> = shown
            .into_iter()
            .map(|(name, text, entries)| PickRow {
                name: name.into(),
                text: text.into(),
                options: ModelRc::new(VecModel::from(entries)),
            })
            .collect();
        self.ui.set_site_qualities(ModelRc::new(VecModel::from(rows)));
        self.st.borrow_mut().picks_shown = texts;
    }

    /// A menu's choice saved, then every control again (e.g. "Predeterminada (…)" names the general cap).
    fn pick<T: Copy>(&self, values: &[T], i: i32, save: impl Fn(&Prefs, T)) {
        if let Some(v) = values.get(i as usize) {
            save(self.remote.prefs(), *v);
            self.load();
        }
    }

    /// A switch backed by one choice.
    fn flip(&self, which: PrefSwitch) {
        let p = self.remote.prefs();
        match which {
            PrefSwitch::Subfolders => p.set_subfolders(!p.subfolders()),
            PrefSwitch::Watching => p.set_watching(!p.is_watching()),
            PrefSwitch::Embeds => p.set_embeds(!p.embeds()),
            PrefSwitch::Fast => p.set_fast(!p.fast()),
            PrefSwitch::FrontAtStart => p.set_front_at_start(!p.front_at_start()),
            PrefSwitch::Notifications => p.set_notifications(!p.notifications()),
            PrefSwitch::NotifyDone => p.set_notify_done(!p.notify_done()),
        }
        self.load();
    }

    // ---------------------------------------------------------------- Inicio

    /// Inicio while the back hasn't said where the login entry points.
    fn show_startup_checking(&self) {
        self.ui.set_startup_help(words::checking().into());
    }

    fn show_autostart(&self, status: Status) {
        let (on, help, tip) = sv::autostart_view(&status);
        self.ui.set_startup(on);
        self.ui.set_startup_help(help.into());
        self.ui.set_startup_tip(tip.into());
        self.st.borrow_mut().autostart = Some(status);
        fit(&self.ui);
    }

    fn flip_autostart(&self) {
        let Some(status) = self.st.borrow().autostart.clone() else { return };
        let Some(on) = sv::autostart_click(&status) else { return };
        self.st.borrow_mut().autostart = None; // ignores clicks until the answer
        self.ui.set_startup(on);
        self.remote.set_autostart(on, |status| {
            with(|s| match status {
                Some(status) => s.show_autostart(status),
                None => s.ask_autostart(), // the back failed: what the system says now
            });
        });
    }

    // ---------------------------------------------------------------- Cookies

    /// A change to the cookie row at `i` (as the back last listed it), then the rows again.
    fn change_cookies(&self, i: i32, change: impl FnOnce(&Prefs, &CookieRow)) {
        let row = self.st.borrow().cookie_rows.get(i as usize).cloned();
        if let Some(row) = row {
            change(self.remote.prefs(), &row);
            self.refresh_cookies();
        }
    }

    /// The Cookies tab's rows and the General tab's line, again.
    fn refresh_cookies(&self) {
        self.remote.cookie_rows(|rows| with(|s| s.show_cookie_rows(rows)));
    }

    fn show_cookie_rows(&self, rows: Vec<CookieRow>) {
        let lines: Vec<CookieLine> = rows
            .iter()
            .map(|r| CookieLine {
                name: names::display(r.site).into(),
                file: sv::cookie_file_text(r).into(),
                tip: r.file.as_ref().map_or_else(String::new, |f| f.to_string_lossy().into_owned()).into(),
                chosen: r.chosen,
                on: r.on,
            })
            .collect();
        update(&self.ui.get_cookie_rows(), lines, |m| self.ui.set_cookie_rows(m));
        self.ui.set_cookies_summary(sv::cookies_summary(&rows).into());
        self.st.borrow_mut().cookie_rows = rows;
        fit(&self.ui);
    }

    // ---------------------------------------------------------------- Mantenimiento, Requisitos

    /// Looks for leftovers, says how much they are, deletes them for good after a Yes (No by default).
    fn clean(&self) {
        self.ui.set_clean_enabled(false);
        self.ui.set_clean_help(t("Buscando…").into());
        self.remote.find_residue(|r| {
            with(|s| match r {
                Some(r) => s.residue_found(r),
                None => s.clean_done(sv::clean_help()), // the back failed: can be tried again
            });
        });
    }

    fn residue_found(&self, r: Residue) {
        let note = sv::unreadable_note(&r);
        let Some(question) = sv::residue_question(&r) else {
            self.clean_done(format!("{}{note}", t("No hay residuos.")));
            return;
        };
        let answer: frame::Answer<Settings> = Box::new(move |s: &Settings, yes| {
            if !yes {
                s.clean_done(sv::clean_help());
                return;
            }
            s.remote.delete_residue(&r, move |freed| {
                with(|s| s.clean_done(freed.map_or_else(sv::clean_help, |f| format!("{}{note}", sv::freed_text(f)))));
            });
        });
        self.sheet.ask(&self.ui, question, false, answer); // deletes files: Enter answers No
    }

    /// "Limpiar residuos" can be pressed again; its help says what happened.
    fn clean_done(&self, help: String) {
        self.ui.set_clean_help(help.into());
        self.ui.set_clean_enabled(true);
        fit(&self.ui);
    }

    fn install(&self) {
        self.ui.set_install_enabled(false);
        self.st.borrow_mut().installing = true;
        self.remote.install_tools(
            |line| {
                with(|s| {
                    s.st.borrow_mut().tools_line = Some(line);
                    s.show_tools();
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
}
