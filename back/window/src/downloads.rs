//! The downloads window's behaviour (port of DownloadsWindow.java + the mouse half of JobRows.java): it shows the
//! mirror of the back's state and turns clicks into requests. Pure rules live in view.rs; what the back answers
//! lives in remote.rs; downloads.slint only paints.
//!
//! It refreshes every 500 ms while visible (a state round trip, nothing when hidden), and moves the progress bars
//! every 40 ms only while a download row shows.

use crate::remote::{Query, Remote};
use crate::selection::Selection;
use crate::view::{self, Action, Bar, FooterAction, Glyph, Tone};
use crate::wire::Job;
use crate::{glass, theme, tiles};
use crate::{Anim, ChipData, DownloadsWindow, FooterItem, GlyphKind, Grid, MenuEntry, RowData, Theme};
use instatray::job::{Filter, Status};
use instatray::lang::{self, t};
use instatray::names;
use instatray::query::Sort;
use instatray_engine::Site;
use slint::{CloseRequestResponse, ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(500);
const MESSAGE: Duration = Duration::from_secs(6);

/// What the context menu's entries do.
#[derive(Clone, Copy)]
enum MenuCmd {
    Act(Action),
    CopyLink,
    Details,
    None,
}

type Pending = Box<dyn FnOnce(&Downloads)>;

struct State {
    filter: Filter,
    selection: Selection,
    /// The ids the list shows, in order (the back's answer).
    shown: Vec<u64>,
    /// What the site / author menus offer, in their order ("" / None first = all).
    site_values: Vec<Option<Site>>,
    author_values: Vec<String>,
    site: Option<Site>,
    author: String,
    /// Detalles: the row whose output is shown, what is shown, and whether the back is being asked.
    details_for: Option<u64>,
    details_text: String,
    output_asked: bool,
    /// The question on the sheet: what Sí does.
    pending: Option<Pending>,
    menu: Vec<MenuCmd>,
    menu_job: u64,
    ticks: u32,
}

impl State {
    fn new() -> State {
        State {
            filter: Filter::ALL,
            selection: Selection::default(),
            shown: Vec::new(),
            site_values: Vec::new(),
            author_values: Vec::new(),
            site: None,
            author: String::new(),
            details_for: None,
            details_text: String::new(),
            output_asked: false,
            pending: None,
            menu: Vec::new(),
            menu_job: 0,
            ticks: 0,
        }
    }
}

pub struct Downloads {
    pub ui: DownloadsWindow,
    remote: Arc<Remote>,
    st: RefCell<State>,
    rows: Rc<VecModel<RowData>>,
    visible: Cell<bool>,
    /// The system asks for less motion (read at each show): the bars stand still.
    still: Cell<bool>,
    poll: Timer,
    anim: Timer,
    anim_start: Instant,
    message: Timer,
    /// Ajustes and Acciones (other windows, opened by whoever owns this one) and what closing does.
    pub on_settings: RefCell<Rc<dyn Fn()>>,
    pub on_actions: RefCell<Rc<dyn Fn(u64)>>,
    pub on_close: RefCell<Rc<dyn Fn()>>,
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<Downloads>>> = const { RefCell::new(None) };
}

/// Lets the window go (the previews build one per picture).
pub fn forget() {
    CURRENT.with(|c| *c.borrow_mut() = None);
}

/// The window, if it was built (work that arrives from the reader thread finds it here).
pub fn with(f: impl FnOnce(&Rc<Downloads>)) {
    if let Some(d) = CURRENT.with(|c| c.borrow().clone()) {
        f(&d);
    }
}

impl Downloads {
    /// Builds the window (not shown) and wires it.
    pub fn new(remote: &Arc<Remote>) -> Result<Rc<Downloads>, slint::PlatformError> {
        let ui = DownloadsWindow::new()?;
        theme::install(&ui.global::<Theme>(), &ui.global::<Grid>(), remote.prefs().appearance());
        ui.set_app_icon(tiles::app_icon(128));
        let rows = Rc::new(VecModel::<RowData>::default());
        ui.set_rows(ModelRc::from(rows.clone()));
        let d = Rc::new(Downloads {
            ui,
            remote: remote.clone(),
            st: RefCell::new(State::new()),
            rows,
            visible: Cell::new(false),
            still: Cell::new(false),
            poll: Timer::default(),
            anim: Timer::default(),
            anim_start: Instant::now(),
            message: Timer::default(),
            on_settings: RefCell::new(Rc::new(|| {})),
            on_actions: RefCell::new(Rc::new(|_| {})),
            on_close: RefCell::new(Rc::new(|| {})),
        });
        d.wire();
        CURRENT.with(|c| *c.borrow_mut() = Some(d.clone()));
        remote.on_state("downloads", || with(|d| d.reload()));
        let mut q = remote.query();
        q.sort = remote.prefs().sort();
        remote.set_query(q);
        d.reload();
        Ok(d)
    }

    #[expect(clippy::too_many_lines, reason = "one line per callback of downloads.slint: the window's wiring table")]
    fn wire(self: &Rc<Self>) {
        let ui = &self.ui;
        macro_rules! on {
            ($set:ident, |$d:ident $(, $a:ident)*| $body:expr) => {{
                let w = Rc::downgrade(self);
                ui.$set(move |$($a),*| {
                    if let Some($d) = w.upgrade() {
                        $body
                    }
                });
            }};
        }
        on!(on_submit, |d| d.submit());
        on!(on_open_settings, |d| (d.on_settings.borrow().clone())());
        on!(on_close_window, |d| (d.on_close.borrow().clone())());
        on!(on_chip_clicked, |d, i| d.set_filter(Filter::VALUES[i as usize]));
        on!(on_search_edited, |d| d.query_changed());
        on!(on_site_picked, |d, i| {
            let v = d.st.borrow().site_values.get(i as usize).copied();
            if let Some(v) = v {
                d.st.borrow_mut().site = v;
                d.query_changed();
            }
        });
        on!(on_author_picked, |d, i| {
            let v = d.st.borrow().author_values.get(i as usize).cloned();
            if let Some(v) = v {
                d.st.borrow_mut().author = v;
                d.query_changed();
            }
        });
        on!(on_sort_picked, |d, i| {
            d.remote.prefs().set_sort(Sort::VALUES[i as usize]);
            d.query_changed();
        });
        on!(on_notice_accept, |d| {
            d.remote.accept_notice();
            d.reload();
        });
        on!(on_notice_dismiss, |d| {
            d.remote.dismiss_notice();
            d.reload();
        });
        on!(on_row_button, |d, row, which| d.row_button(row as usize, which));
        on!(on_row_pressed, |d, row, shift, toggle| {
            let shown = d.st.borrow().shown.clone();
            d.st.borrow_mut().selection.press(&shown, row as usize, shift, toggle);
            d.reload();
        });
        on!(on_row_double_clicked, |d, row| {
            if let Some(j) = d.job_at(row as usize) {
                if let Some(a) = view::primary(&j) {
                    d.run(a, &j);
                }
            }
        });
        on!(on_row_menu, |d, row, x, y| d.show_menu(row as usize, x, y));
        on!(on_menu_picked, |d, i| d.menu_picked(i as usize));
        on!(on_list_enter, |d| {
            if let Some(j) = d.first_selected() {
                if let Some(a) = view::primary(&j) {
                    d.run(a, &j);
                }
            }
        });
        on!(on_list_delete, |d| d.delete_selected());
        on!(on_list_move, |d, delta, extend| {
            let shown = d.st.borrow().shown.clone();
            let at = d.st.borrow_mut().selection.step(&shown, delta, extend);
            d.reload();
            if let Some(i) = at {
                d.ui.invoke_scroll_to_row(i as i32);
            }
        });
        on!(on_list_select_all, |d| {
            let shown = d.st.borrow().shown.clone();
            d.st.borrow_mut().selection.all(&shown);
            d.reload();
        });
        on!(on_list_focused, |d| {
            // Tab brought the keyboard: something to act on, like a list control
            let (empty, shown) = {
                let st = d.st.borrow();
                (st.selection.is_empty(), st.shown.clone())
            };
            if empty && !shown.is_empty() {
                d.st.borrow_mut().selection.step(&shown, 1, false);
                d.reload();
                d.ui.invoke_scroll_to_row(0);
            }
        });
        on!(on_list_menu, |d| {
            let at = {
                let st = d.st.borrow();
                st.selection.first(&st.shown).and_then(|id| st.shown.iter().position(|&x| x == id))
            };
            if let Some(i) = at {
                d.ui.invoke_scroll_to_row(i as i32);
                d.ui.invoke_menu_for_row(i as i32);
            }
        });
        on!(on_chip_step, |d, delta| {
            let now = d.st.borrow().filter;
            d.set_filter(view::chip_step(now, delta));
        });
        on!(on_footer_action, |d, i| {
            let actions = view::footer(d.st.borrow().filter);
            if let Some(a) = actions.get(i as usize) {
                d.footer_action(*a);
            }
        });
        on!(on_toggle_watch, |d| {
            let p = d.remote.prefs();
            p.set_watching(!p.is_watching());
            d.reload();
        });
        on!(on_open_folder, |d| d.remote.open_folder());
        on!(on_copy_details, |d| {
            let text = d.st.borrow().details_text.clone();
            d.remote.copy(&text);
        });
        on!(on_close_details, |d| d.footer_action(FooterAction::DETAILS));
        on!(on_confirm_answered, |d, yes| {
            d.ui.set_confirm_open(false);
            let pending = d.st.borrow_mut().pending.take();
            if let (true, Some(f)) = (yes, pending) {
                f(&d);
            }
            d.ui.invoke_focus_list();
        });

        let w = Rc::downgrade(self);
        self.ui.window().on_close_requested(move || {
            if let Some(d) = w.upgrade() {
                (d.on_close.borrow().clone())();
            }
            CloseRequestResponse::KeepWindowShown // on_close hides it or ends the process
        });
    }

    // ---------------------------------------------------------------- showing

    /// Shows the window on the "Todas" chip and starts polling.
    pub fn show(self: &Rc<Self>) {
        self.set_filter(Filter::ALL);
        if let Err(e) = self.ui.show() {
            eprintln!("InstaTray front: can't show the window: {e}");
            return;
        }
        self.visible.set(true);
        self.still.set(crate::look::reduce_motion());
        self.ui.invoke_focus_window();
        // no cursor in the link field until clicked (as the Java window): its blink repaints the whole window twice
        // a second (3.5 % CPU idle against 0.2 %)
        let w = Rc::downgrade(self);
        self.poll.start(TimerMode::Repeated, POLL, move || {
            if let Some(d) = w.upgrade() {
                d.tick();
            }
        });
        self.remote.check_files();
        self.remote.refresh();
    }

    /// Hidden: no polling, no animation (a hidden window costs no wakeups).
    pub fn hide(&self) {
        let _ = self.ui.hide();
        self.visible.set(false);
        self.poll.stop();
        self.anim.stop();
    }

    /// The --preview pictures: shown on a chip, maybe with a row selected; no timers.
    pub fn preview(&self, f: Filter, select: Option<i32>) {
        let _ = self.ui.show();
        self.set_filter(f);
        if let Some(i) = select {
            let shown = self.st.borrow().shown.clone();
            self.st.borrow_mut().selection.press(&shown, i as usize, false, false);
            self.reload();
        }
    }

    fn tick(&self) {
        self.remote.refresh(); // its answer reloads the window
        let n = {
            let mut st = self.st.borrow_mut();
            st.ticks += 1;
            st.ticks
        };
        if n % 6 == 0 {
            self.remote.check_files(); // a video moved or deleted meanwhile shows as gone, with Reintentar
        }
    }

    /// One line under the link field; clears itself after 6 s.
    pub fn show_field_message(&self, text: &str) {
        self.ui.set_field_message(text.into());
        let ui = self.ui.as_weak();
        self.message.start(TimerMode::SingleShot, MESSAGE, move || {
            if let Some(ui) = ui.upgrade() {
                ui.set_field_message(SharedString::new());
            }
        });
    }

    // ---------------------------------------------------------------- what the user chose

    fn set_filter(&self, f: Filter) {
        self.st.borrow_mut().filter = f;
        self.query_changed();
    }

    /// Chip, search box, menus or order changed: the back answers the new list.
    fn query_changed(&self) {
        let q = {
            let st = self.st.borrow();
            Query {
                status: st.filter,
                text: self.ui.get_search_text().to_string(),
                sort: self.remote.prefs().sort(),
                site: st.site,
                author: st.author.clone(),
            }
        };
        self.remote.set_query(q);
        self.reload();
    }

    fn submit(&self) {
        let text = self.ui.get_link_text().trim().to_string();
        if text.is_empty() {
            return;
        }
        self.ui.set_link_text(SharedString::new());
        let typed = text.clone();
        self.remote.submit(&text, move || {
            with(|d| {
                d.show_field_message(&t("Ese enlace no tiene un video compatible"));
                if d.ui.get_link_text().is_empty() {
                    d.ui.set_link_text(typed.into()); // let the user fix it
                }
            });
        });
    }

    // ---------------------------------------------------------------- reading the mirror

    fn job(&self, id: u64) -> Option<Job> {
        self.remote.mirror.lock().unwrap().job(id).cloned()
    }

    fn job_at(&self, row: usize) -> Option<Job> {
        let id = *self.st.borrow().shown.get(row)?;
        self.job(id)
    }

    fn first_selected(&self) -> Option<Job> {
        let id = {
            let st = self.st.borrow();
            st.selection.first(&st.shown)?
        };
        self.job(id)
    }

    /// Everything the window shows, from the mirror. Cheap: runs after each state and after each click.
    pub fn reload(&self) {
        let now = instatray::time::now_ms();
        let prefs = self.remote.prefs();
        if crate::look::apply(prefs.language()) {
            let mut st = self.st.borrow_mut();
            st.details_for = None; // written in the other language
            st.details_text.clear();
            drop(st);
            self.ui.set_field_message(SharedString::new());
        }
        self.ui.global::<Theme>().set_mode(theme::mode(prefs.appearance()));
        let m = self.remote.mirror.lock().unwrap();
        let queue = m.queue_jobs();
        let shown: Vec<&Job> = m.shown();
        let ids: Vec<u64> = shown.iter().map(|j| j.id).collect();
        let filtered = m.filtered.clone().unwrap_or_default();
        let mut st = self.st.borrow_mut();
        st.selection.retain(&ids);

        // rows: replaced only when the list changed, else row by row where something changed
        let data: Vec<RowData> = shown
            .iter()
            .map(|j| row_data(j, view::queue_position(&queue, j.id), now, m.tools_busy, st.selection.contains(j.id)))
            .collect();
        if self.rows.row_count() != data.len() || st.shown != ids {
            self.rows.set_vec(data);
        } else {
            for (i, r) in data.into_iter().enumerate() {
                if self.rows.row_data(i).as_ref() != Some(&r) {
                    self.rows.set_row_data(i, r);
                }
            }
        }
        let downloading = shown.iter().any(|j| j.status == Status::DOWNLOADING);
        st.shown = ids;

        // chips, menus, summary
        let chips: Vec<ChipData> = Filter::VALUES
            .iter()
            .map(|f| ChipData {
                label: t(view::filter_label(*f)).into(),
                count: filtered.count(*f) as i32,
                on: *f == st.filter,
            })
            .collect();
        changed(&self.ui.get_chips(), &chips).then(|| self.ui.set_chips(ModelRc::new(VecModel::from(chips))));
        let (site_values, site_entries, site_text) = site_menu(st.site, &filtered.sites);
        let (author_values, author_entries, author_text) = author_menu(&st.author, &filtered.authors);
        st.site_values = site_values;
        st.author_values = author_values;
        changed(&self.ui.get_site_options(), &site_entries)
            .then(|| self.ui.set_site_options(ModelRc::new(VecModel::from(site_entries))));
        self.ui.set_site_text(site_text.into());
        changed(&self.ui.get_author_options(), &author_entries)
            .then(|| self.ui.set_author_options(ModelRc::new(VecModel::from(author_entries))));
        self.ui.set_author_text(author_text.into());
        let sort = prefs.sort();
        let sorts: Vec<MenuEntry> = Sort::VALUES.iter().map(|s| entry(&t(view::sort_label(*s)), *s == sort)).collect();
        changed(&self.ui.get_sort_options(), &sorts)
            .then(|| self.ui.set_sort_options(ModelRc::new(VecModel::from(sorts))));
        self.ui.set_sort_text(t(view::sort_label(sort)).into());
        self.ui.set_summary(filtered.summary.clone().into());
        let searching = !self.ui.get_search_text().trim().is_empty();
        self.ui.set_empty_text(
            if searching { t("Nada coincide con la búsqueda.") } else { view::empty_text(st.filter) }.into(),
        );

        // the notice card
        match &m.notice {
            Some(n) => {
                let titles: HashMap<&str, &str> =
                    m.finished_jobs().iter().map(|j| (j.link.key.as_str(), j.title.as_str())).collect();
                self.ui.set_has_notice(true);
                self.ui.set_notice_tile(tiles::tile(n.links[0].site));
                self.ui.set_notice_headline(view::headline(n).into());
                self.ui.set_notice_detail(view::detail(n, |k| titles.get(k).map(ToString::to_string)).into());
                self.ui.set_notice_action(n.action().into());
            }
            None => self.ui.set_has_notice(false),
        }

        // footer
        let watching = prefs.is_watching();
        self.ui.set_watching(watching);
        self.ui.set_watch_text(if watching { t("Vigilando portapapeles") } else { t("Portapapeles en pausa") }.into());
        self.ui.set_folder_text(m.videos_folder.clone().into());
        let details_open = prefs.details_open();
        self.ui.set_details_open(details_open);
        let footer: Vec<FooterItem> = view::footer(st.filter)
            .into_iter()
            .map(|a| {
                let text = view::footer_label(a, m.paused, details_open);
                let (mark, label) = split_mark(&text);
                FooterItem { label: label.into(), mark }
            })
            .collect();
        changed(&self.ui.get_footer_actions(), &footer)
            .then(|| self.ui.set_footer_actions(ModelRc::new(VecModel::from(footer))));
        let first = st.selection.first(&st.shown).and_then(|id| m.job(id).cloned());
        drop(st);
        drop(m);
        self.animate(downloading);
        self.refresh_details(details_open, first);
    }

    /// The bars move only while a download row shows and the window is visible.
    fn animate(&self, downloading: bool) {
        let on = downloading && self.visible.get() && !self.still.get();
        if self.still.get() {
            // a still picture: no shimmer, the indeterminate block in the middle
            let a = self.ui.global::<Anim>();
            a.set_shimmer(0.0);
            a.set_sweep(0.5);
        }
        if on == self.anim.running() {
            return;
        }
        if !on {
            self.anim.stop();
            return;
        }
        let (ui, start) = (self.ui.as_weak(), self.anim_start);
        self.anim.start(TimerMode::Repeated, Duration::from_millis(glass::TICK_MS), move || {
            if let Some(ui) = ui.upgrade() {
                let ms = start.elapsed().as_millis() as i64;
                let a = ui.global::<Anim>();
                a.set_shimmer(glass::shimmer_phase(ms) as f32);
                a.set_sweep(glass::sweep_phase(ms) as f32);
            }
        });
    }

    /// Detalles: the selected row's link, status and tool output (asked from the back while it shows).
    fn refresh_details(&self, open: bool, first: Option<Job>) {
        if !open {
            return;
        }
        let Some(j) = first else {
            self.set_details(None, t("Selecciona una descarga para ver qué pasó."));
            return;
        };
        if std::mem::replace(&mut self.st.borrow_mut().output_asked, true) {
            return;
        }
        let id = j.id;
        self.remote.output(id, move |out| {
            with(|d| {
                d.st.borrow_mut().output_asked = false;
                let now = instatray::time::now_ms();
                let mut text = format!("{}\n{}", j.link.url, j.status_text(now));
                if !j.message.is_empty() {
                    _ = write!(text, " — {}", t(&j.message));
                }
                if !j.files.is_empty() {
                    _ = write!(text, "\n{}", lang::f("Archivo: %s", &[&j.files.join(", ")]));
                }
                let out = if out.is_empty() { t("(sin salida todavía, o de una sesión anterior)") } else { out };
                _ = write!(text, "\n\n{out}");
                d.set_details(Some(id), text);
            });
        });
    }

    fn set_details(&self, id: Option<u64>, text: String) {
        let (same_row, same_text) = {
            let st = self.st.borrow();
            (st.details_for == id, st.details_text == text)
        };
        if same_row && same_text {
            return;
        }
        self.ui.set_details_text(text.clone().into());
        // keep scrolled to the end while it streams; a new row starts at the top
        let end = (self.ui.get_details_view_height() - self.ui.get_details_content_height() - 12.0).min(0.0);
        self.ui.set_details_scroll(if same_row { end } else { 0.0 });
        let mut st = self.st.borrow_mut();
        st.details_for = id;
        st.details_text = text;
    }

    // ---------------------------------------------------------------- doing

    fn row_button(&self, row: usize, which: i32) {
        let Some(j) = self.job_at(row) else { return };
        let action = match which {
            0 => view::primary(&j),
            1 => Some(view::secondary(&j)),
            2 => Some(view::dismiss(&j)),
            _ => Some(Action::ACTIONS),
        };
        if let Some(a) = action {
            self.run(a, &j);
        }
    }

    fn run(&self, a: Action, j: &Job) {
        let r = &self.remote;
        match a {
            Action::CANCEL => r.cancel(j.id),
            Action::TOP => r.move_job(j.id, None),
            Action::REMOVE => r.remove(j.id),
            Action::PLAY | Action::REVEAL => {
                let Some(file) = j.files.first() else { return };
                if !Path::new(file).exists() {
                    // Explorer would show an unrelated folder
                    self.show_field_message(&t("No encuentro el archivo; quizá lo moviste o lo borraste."));
                    r.open_folder();
                } else if a == Action::PLAY {
                    r.open(file);
                } else {
                    r.reveal(Path::new(file));
                }
            }
            Action::OPEN_PAGE => r.open(if j.page.is_empty() { &j.link.url } else { &j.page }),
            Action::RETRY => r.retry(j.id),
            Action::DELETE => {
                let id = j.id;
                self.confirm(view::remove_question(&[j]), true, Box::new(move |d| d.remote.remove(id)));
            }
            Action::DELETE_FILE => {
                let id = j.id;
                self.confirm(view::delete_file_question(j), false, Box::new(move |d| d.remote.delete_files(id)));
            }
            Action::ACTIONS => (self.on_actions.borrow().clone())(j.id),
        }
        self.reload();
    }

    fn delete_selected(&self) {
        let ids = {
            let st = self.st.borrow();
            st.selection.in_order(&st.shown)
        };
        let jobs: Vec<Job> = ids.into_iter().filter_map(|id| self.job(id)).filter(view::removable_by_key).collect();
        if jobs.is_empty() {
            return;
        }
        let refs: Vec<&Job> = jobs.iter().collect();
        let ids: Vec<u64> = jobs.iter().map(|j| j.id).collect();
        self.confirm(
            view::remove_question(&refs),
            true,
            Box::new(move |d| {
                for id in ids {
                    d.remote.remove(id);
                }
            }),
        );
    }

    fn footer_action(&self, a: FooterAction) {
        match a {
            FooterAction::PAUSE => {
                let paused = self.remote.mirror.lock().unwrap().paused;
                self.remote.set_paused(!paused);
            }
            FooterAction::CANCEL_ALL => self.confirm(
                view::question(t("¿Cancelar la descarga actual y quitar las que esperan?"), "", String::new()),
                true,
                Box::new(|d| d.remote.cancel_all()),
            ),
            FooterAction::RETRY_ALL => {
                for j in self.shown_where(|j| Filter::FAILED.matches(j.status)) {
                    self.remote.retry(j);
                }
            }
            FooterAction::DELETE_ALL_FAILED => self.remove_all(
                |j| Filter::FAILED.matches(j.status),
                lang::key("¿Quitar de la lista las %d descargas fallidas?"),
                "",
            ),
            FooterAction::REMOVE_ALL_DONE => self.remove_all(
                |j| j.status == Status::DONE,
                lang::key("¿Quitar de la lista las %d descargas listas?"),
                lang::key("Los videos se quedan en tu carpeta."),
            ),
            FooterAction::DETAILS => {
                let p = self.remote.prefs();
                p.set_details_open(!p.details_open());
            }
        }
        self.reload();
    }

    /// The shown rows that match (bulk actions only touch what the list shows: with a search, the rest stays).
    fn shown_where(&self, which: impl Fn(&Job) -> bool) -> Vec<u64> {
        let ids = self.st.borrow().shown.clone();
        let m = self.remote.mirror.lock().unwrap();
        ids.into_iter().filter(|id| m.job(*id).is_some_and(&which)).collect()
    }

    /// question: Spanish key with one %d; detail: Spanish key ("" for none).
    fn remove_all(&self, which: impl Fn(&Job) -> bool, question: &str, detail: &str) {
        let ids = self.shown_where(which);
        if ids.is_empty() {
            return;
        }
        let detail = if detail.is_empty() { String::new() } else { t(detail) };
        let q = view::question(lang::f(question, &[&ids.len()]), "", detail);
        self.confirm(q, true, Box::new(move |d| d.remote.remove_finished(&ids)));
    }

    /// The yes/no sheet; `yes_default` false = Enter answers No (questions that delete files).
    fn confirm(&self, question: crate::Question, yes_default: bool, on_yes: Pending) {
        self.st.borrow_mut().pending = Some(on_yes);
        self.ui.set_confirm_question(question);
        self.ui.set_confirm_yes_default(yes_default);
        self.ui.set_confirm_open(true);
    }

    fn footer_action_details_on(&self) {
        if !self.remote.prefs().details_open() {
            self.footer_action(FooterAction::DETAILS);
        }
    }

    // ---------------------------------------------------------------- the row's context menu

    fn show_menu(&self, row: usize, x: f32, y: f32) {
        let Some(j) = self.job_at(row) else { return };
        if !self.st.borrow().selection.contains(j.id) {
            self.st.borrow_mut().selection.only(j.id);
        }
        let mut cmds = Vec::new();
        let mut entries = Vec::new();
        for a in [view::primary(&j), Some(view::secondary(&j)), Some(view::dismiss(&j))].into_iter().flatten() {
            cmds.push(MenuCmd::Act(a));
            entries.push(entry(&a.text(), false));
        }
        cmds.push(MenuCmd::Act(Action::ACTIONS));
        entries.push(entry(&t("Acciones…"), false));
        cmds.push(MenuCmd::None);
        entries.push(MenuEntry { label: SharedString::new(), checked: false, separator: true });
        cmds.push(MenuCmd::CopyLink);
        entries.push(entry(&t("Copiar enlace"), false));
        cmds.push(MenuCmd::Details);
        entries.push(entry(&t("Detalles"), false));
        {
            let mut st = self.st.borrow_mut();
            st.menu = cmds;
            st.menu_job = j.id;
        }
        self.ui.set_menu_entries(ModelRc::new(VecModel::from(entries)));
        self.ui.set_menu_x(x);
        self.ui.set_menu_y(y);
        self.reload();
        self.ui.invoke_show_menu();
    }

    fn menu_picked(&self, i: usize) {
        let (cmd, id) = {
            let st = self.st.borrow();
            (st.menu.get(i).copied().unwrap_or(MenuCmd::None), st.menu_job)
        };
        let Some(j) = self.job(id) else { return };
        match cmd {
            MenuCmd::Act(a) => self.run(a, &j),
            MenuCmd::CopyLink => self.remote.copy(&j.link.url),
            MenuCmd::Details => {
                self.st.borrow_mut().selection.only(id);
                self.footer_action_details_on();
                self.reload();
            }
            MenuCmd::None => {}
        }
    }
}

// ---------------------------------------------------------------- building what the .slint shows

fn glyph(g: Glyph) -> GlyphKind {
    match g {
        Glyph::Cross => GlyphKind::Cross,
        Glyph::Up => GlyphKind::Up,
        Glyph::Play => GlyphKind::Play,
        Glyph::Magnifier => GlyphKind::Magnifier,
        Glyph::Globe => GlyphKind::Globe,
        Glyph::Retry => GlyphKind::Retry,
        Glyph::Trash => GlyphKind::Trash,
        Glyph::More => GlyphKind::More,
    }
}

/// The leading symbol of a text, drawn as a glyph: ✕ ⏸ ▶ ↻ 🗑 aren't in every system font (the software renderer
/// left a gap), and drawn they match the buttons'.
fn split_mark(text: &str) -> (GlyphKind, &str) {
    let marks = [
        ("✕ ", GlyphKind::Cross),
        ("⏸ ", GlyphKind::Pause),
        ("▶ ", GlyphKind::Play),
        ("↻ ", GlyphKind::Retry),
        ("🗑 ", GlyphKind::Trash),
    ];
    for (mark, g) in marks {
        if let Some(rest) = text.strip_prefix(mark) {
            return (g, rest);
        }
    }
    (GlyphKind::None, text)
}

fn row_data(j: &Job, queue_position: usize, now: i64, tools_busy: bool, selected: bool) -> RowData {
    let primary = view::primary(j);
    let subtitle = view::subtitle(j, queue_position, now, tools_busy);
    let (mark, subtitle) = split_mark(&subtitle);
    let (secondary, dismiss) = (view::secondary(j), view::dismiss(j));
    RowData {
        id: j.id as i32,
        title: view::title(j).into(),
        subtitle: subtitle.into(),
        mark,
        tone: match view::tone(j) {
            Tone::Normal => 0,
            Tone::Ok => 1,
            Tone::Bad => 2,
            Tone::Muted => 3,
        },
        tile: tiles::tile(j.link.site),
        bar: match view::bar_mode(j) {
            Bar::None => 0,
            Bar::Determinate => 1,
            Bar::Indeterminate => 2,
        },
        fraction: j.percent.max(0) as f32 / 100.0,
        primary_label: primary.map(Action::text).unwrap_or_default().into(),
        primary_glyph: primary.map_or(GlyphKind::None, |a| glyph(a.glyph())),
        has_primary: primary.is_some(),
        secondary_label: secondary.text().into(),
        secondary_glyph: glyph(secondary.glyph()),
        dismiss_glyph: glyph(dismiss.glyph()),
        // the icon-only column: the tooltip names the action
        dismiss_tip: dismiss.text().into(),
        selected,
    }
}

pub(crate) fn entry(label: &str, checked: bool) -> MenuEntry {
    MenuEntry { label: label.into(), checked, separator: false }
}

/// The site menu: all, then what the back counted (most first); the chosen one stays even at 0.
fn site_menu(chosen: Option<Site>, found: &[(Site, usize)]) -> (Vec<Option<Site>>, Vec<MenuEntry>, String) {
    let mut values: Vec<Option<Site>> = vec![None];
    values.extend(found.iter().map(|(s, _)| Some(*s)));
    if !values.contains(&chosen) {
        values.push(chosen);
    }
    let label = |v: &Option<Site>| match v {
        None => t("Todos los sitios"),
        Some(s) => {
            let n = found.iter().find(|(x, _)| x == s).map_or(0, |(_, n)| *n);
            format!("{} ({n})", names::display(*s))
        }
    };
    let entries = values.iter().map(|v| entry(&label(v), *v == chosen)).collect();
    (values, entries, label(&chosen))
}

/// The author menu, the same way.
fn author_menu(chosen: &str, found: &[(String, usize)]) -> (Vec<String>, Vec<MenuEntry>, String) {
    let mut values = vec![String::new()];
    values.extend(found.iter().map(|(a, _)| a.clone()));
    if !values.iter().any(|v| v == chosen) {
        values.push(chosen.to_string());
    }
    let label = |v: &str| {
        if v.is_empty() {
            t("Todos los autores")
        } else {
            let n = found.iter().find(|(x, _)| x == v).map_or(0, |(_, n)| *n);
            format!("{v} ({n})")
        }
    };
    let entries = values.iter().map(|v| entry(&label(v), v == chosen)).collect();
    let text = label(chosen);
    (values, entries, text)
}

/// A list property differs from these values: a new model always counts as a change (models compare by identity),
/// and every change repaints the whole window, so the 500 ms poll replaces only what changed.
fn changed<T: Clone + PartialEq + 'static>(current: &ModelRc<T>, new: &[T]) -> bool {
    current.row_count() != new.len() || current.iter().zip(new).any(|(a, b)| a != *b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_become_glyphs() {
        assert!(matches!(split_mark("✕ Falló"), (GlyphKind::Cross, "Falló")));
        assert!(matches!(split_mark("⏸ Pausar"), (GlyphKind::Pause, "Pausar")));
        assert!(matches!(split_mark("✓ Listo"), (GlyphKind::None, "✓ Listo")));
    }

    #[test]
    fn menus_offer_what_the_back_counted() {
        let _l = crate::LANG.lock().unwrap();
        lang::force(false);
        let (values, entries, text) = site_menu(Some(Site::X), &[(Site::YOUTUBE, 3)]);
        assert_eq!(values, [None, Some(Site::YOUTUBE), Some(Site::X)], "the chosen one stays even at 0");
        assert_eq!(text, "X (0)");
        assert!(entries[2].checked && !entries[0].checked);
        assert_eq!(entries[1].label, "YouTube (3)");
        let (values, entries, text) = author_menu("", &[("ana".into(), 2)]);
        assert_eq!(values, ["", "ana"]);
        assert_eq!((text.as_str(), entries[1].label.as_str()), ("Todos los autores", "ana (2)"));
    }
}
