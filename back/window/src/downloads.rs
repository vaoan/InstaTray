//! The downloads window's behaviour: it shows the mirror of the back's state and turns clicks into requests. Pure rules
//! live in view.rs; what the back answers lives in remote.rs; downloads.slint only paints.
//!
//! It refreshes every 500 ms while visible (a state round trip, nothing when hidden), and moves the progress bars
//! every 40 ms only while a download row shows.

use crate::frame::{self, on_yes, update, Sheet};
use crate::mirror::Mirror;
use crate::query_view;
use crate::remote::{Remote, Window};
use crate::selection::Selection;
use crate::settings_view;
use crate::view::{self, Action, Fix, FooterAction, MenuCmd};
use crate::{glass, tiles};
use crate::{
    Anim, ChipData, DownloadsWindow, FooterItem, GlyphKind, MenuEntry, Pictures, RowButton, RowData, SettingsTab,
};
use instatray_engine::Site;
use instatray_shared::job::{Filter, Notice, Row, Status};
use instatray_shared::lang::{self, t};
use instatray_shared::prefs::Thumbnails;
use instatray_shared::query::{Menus, QueryResult, Request, Sort};
use slint::{CloseRequestResponse, ComponentHandle, Image, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(500);
/// How long the line over the list stays.
const MESSAGE: Duration = Duration::from_secs(6);
/// The files are checked every this many polls (3 s): a video moved or deleted meanwhile shows as gone.
const CHECK_FILES_EVERY: u32 = 6;

/// What the window remembers between reloads (what the user chose to see is the remote's `query::Request`, sent
/// with each state).
#[derive(Default)]
struct State {
    selection: Selection,
    /// The ids the list shows, in order (the back's answer).
    shown: Vec<u64>,
    /// What the site / author menus offer, in their order ("" / None first = all).
    site_values: Vec<Option<Site>>,
    author_values: Vec<String>,
    /// Detalles: the row whose output is shown, what is shown, and whether the back is being asked.
    details_for: Option<u64>,
    details_text: String,
    output_asked: bool,
    menu: Vec<MenuCmd>,
    menu_job: u64,
    ticks: u32,
    /// The videos' pictures (Ajustes → Miniaturas) of the rows the list shows, by row id (None: the back has none),
    /// and whether one is being asked (one at a time; only while the window shows).
    pictures: HashMap<u64, Option<Image>>,
    picture_asked: bool,
    /// The alert over the list, and the rows whose alert was closed with ✕ (this session).
    alert: Option<view::Alert>,
    dismissed: HashSet<u64>,
}

pub struct Downloads {
    pub ui: DownloadsWindow,
    remote: Arc<Remote>,
    st: RefCell<State>,
    sheet: Sheet<Downloads>,
    language: frame::Language,
    rows: Rc<VecModel<RowData>>,
    visible: Cell<bool>,
    /// The system asks for less motion (read at each show): the bars stand still.
    still: Cell<bool>,
    poll: Timer,
    anim: Timer,
    anim_start: Instant,
    message: Timer,
    on_settings: Rc<dyn Fn(Option<SettingsTab>)>,
    on_actions: Rc<dyn Fn(u64)>,
    on_close: Rc<dyn Fn()>,
}

/// What a reload reads of the mirror, copied out: the mirror's lock is held only while copying, never while the
/// window is set.
struct Seen {
    /// The rows the list shows, in order, each with its place in the queue (0: not waiting).
    shown: Vec<(Row, usize)>,
    tools_busy: bool,
    paused: bool,
    filtered: QueryResult,
    total: usize,
    /// The notice, and the titles of the earlier downloads of its links, by key.
    notice: Option<(Notice, HashMap<String, String>)>,
    /// Every failed row, newest first, whatever the list shows (the alert is about all of them).
    failed: Vec<Row>,
}

impl Seen {
    fn read(m: &Mirror) -> Seen {
        let queue = m.queue_jobs();
        let notice = m.notice.as_ref().map(|n| {
            let titles = m
                .finished_jobs()
                .into_iter()
                .filter(|j| n.links.iter().any(|l| l.key == j.link.key))
                .map(|j| (j.link.key.clone(), j.title.clone()))
                .collect();
            (n.clone(), titles)
        });
        Seen {
            shown: m.shown().into_iter().map(|j| (j.clone(), view::queue_position(&queue, j.id))).collect(),
            tools_busy: m.tools_busy,
            paused: m.paused,
            filtered: m.filtered.clone().unwrap_or_default(),
            total: m.jobs.len(),
            notice,
            failed: m.finished_jobs().into_iter().filter(|j| j.status == Status::FAILED).cloned().collect(),
        }
    }
}

/// What the downloads window asks of whoever owns it: Ajustes and a row's Acciones (other windows), and what
/// closing it does. The default does nothing (previews, tests).
pub struct Hooks {
    /// Ajustes, on the tab given (else where it was).
    pub settings: Rc<dyn Fn(Option<SettingsTab>)>,
    pub actions: Rc<dyn Fn(u64)>,
    pub close: Rc<dyn Fn()>,
}

impl Default for Hooks {
    fn default() -> Hooks {
        Hooks { settings: Rc::new(|_| {}), actions: Rc::new(|_| {}), close: Rc::new(|| {}) }
    }
}

window_slot!(Downloads);

impl Downloads {
    /// Builds the window (not shown) and wires it.
    pub fn new(remote: &Arc<Remote>, hooks: Hooks) -> Result<Rc<Downloads>, slint::PlatformError> {
        let ui = DownloadsWindow::new()?;
        frame::dress(&ui, remote.prefs());
        let rows = Rc::new(VecModel::<RowData>::default());
        ui.set_rows(ModelRc::from(rows.clone()));
        let d = Rc::new(Downloads {
            ui,
            remote: remote.clone(),
            st: RefCell::new(State::default()),
            sheet: Sheet::default(),
            language: frame::Language::default(),
            rows,
            visible: Cell::new(false),
            still: Cell::new(false),
            poll: Timer::default(),
            anim: Timer::default(),
            anim_start: Instant::now(),
            message: Timer::default(),
            on_settings: hooks.settings,
            on_actions: hooks.actions,
            on_close: hooks.close,
        });
        d.wire();
        keep(&d);
        remote.on_state(Window::Downloads, || with(|d| d.reload()));
        d.requery();
        Ok(d)
    }

    fn wire(self: &Rc<Self>) {
        self.wire_toolbar();
        self.wire_list();
        self.wire_footer();
        on!(self, state on_answered, |d, yes| d.sheet.answered(&d.ui, &d, yes));
        // on_close hides it or ends the process
        close_with!(self, CloseRequestResponse::KeepWindowShown);
    }

    /// Descargar and its link sheet, Ajustes, the notice card, the chips, the search box and its menus.
    fn wire_toolbar(self: &Rc<Self>) {
        on!(self, on_download, |d| d.download());
        on!(self, on_ask_link, |d| d.ask_link());
        on!(self, on_link_answered, |d, ok| d.link_answered(ok));
        on!(self, on_open_settings, |d| (d.on_settings)(None));
        on!(self, on_alert_fix, |d| d.fix_alert());
        on!(self, on_alert_dismiss, |d| {
            let rows = d.st.borrow().alert.as_ref().map(|a| a.rows.clone()).unwrap_or_default();
            d.st.borrow_mut().dismissed.extend(rows);
            d.reload();
        });
        on!(self, on_notice_accept, |d| {
            d.remote.accept_notice();
            d.reload();
        });
        on!(self, on_notice_dismiss, |d| {
            d.remote.dismiss_notice();
            d.reload();
        });
        on!(self, on_chip_clicked, |d, i| {
            if let Some(f) = Filter::VALUES.get(i as usize) {
                d.set_filter(*f);
            }
        });
        on!(self, on_chip_step, |d, delta| d.set_filter(view::chip_step(d.filter(), delta)));
        on!(self, on_search_edited, |d| d.requery());
        on!(self, on_clear_filters, |d| d.clear_filters());
        on!(self, on_site_picked, |d, i| {
            let v = d.st.borrow().site_values.get(i as usize).copied();
            if let Some(v) = v {
                d.change_query(|q| q.menus.site = v);
            }
        });
        on!(self, on_author_picked, |d, i| {
            let v = d.st.borrow().author_values.get(i as usize).cloned();
            if let Some(v) = v {
                d.change_query(|q| q.menus.author = v);
            }
        });
        on!(self, on_sort_picked, |d, i| {
            if let Some(s) = Sort::VALUES.get(i as usize) {
                d.remote.prefs().set_sort(*s);
                d.requery();
            }
        });
    }

    /// The rows: their buttons, the mouse, the keyboard and the context menu.
    fn wire_list(self: &Rc<Self>) {
        on!(self, on_row_button, |d, row, which| d.row_button(row as usize, which));
        on!(self, on_row_pressed, |d, row, shift, toggle| d.select(|s, shown| s.press(
            shown,
            row as usize,
            shift,
            toggle
        )));
        on!(self, on_row_double_clicked, |d, row| d.run_primary(d.job_at(row as usize)));
        on!(self, on_row_menu, |d, row, x, y| d.show_menu(row as usize, x, y));
        on!(self, on_menu_picked, |d, i| d.menu_picked(i as usize));
        on!(self, on_list_enter, |d| d.run_primary(d.first_selected()));
        on!(self, on_list_delete, |d| d.delete_selected());
        on!(self, on_list_move, |d, delta, extend| d.move_to(|s, shown| s.step(shown, delta, extend)));
        on!(self, on_list_jump, |d, end, extend| d.move_to(|s, shown| s.jump(shown, end, extend)));
        on!(self, on_list_select_all, |d| d.select(Selection::all));
        on!(self, on_list_focused, |d| {
            // Tab brought the keyboard: something to act on, like a list control
            let first = |s: &mut Selection, shown: &[u64]| s.is_empty() && s.step(shown, 1, false).is_some();
            if d.select(first) {
                d.ui.invoke_scroll_to_row(0);
            }
        });
        on!(self, on_list_menu, |d| {
            let at = {
                let st = d.st.borrow();
                st.selection.first_index(&st.shown)
            };
            if let Some(i) = at {
                d.ui.invoke_scroll_to_row(i as i32);
                d.ui.invoke_menu_for_row(i as i32);
            }
        });
    }

    /// The watch switch, the folder, the chip's actions and Detalles.
    fn wire_footer(self: &Rc<Self>) {
        on!(self, on_footer_action, |d, i| {
            let actions = view::footer(d.filter());
            if let Some(a) = actions.get(i as usize) {
                d.footer_action(*a);
            }
        });
        on!(self, on_toggle_watch, |d| {
            let p = d.remote.prefs();
            p.set_watching(!p.is_watching());
            d.reload();
        });
        on!(self, on_open_folder, |d| d.remote.open_folder());
        on!(self, on_copy_details, |d| {
            let text = d.st.borrow().details_text.clone();
            d.remote.copy(&text);
        });
        on!(self, on_close_details, |d| d.footer_action(FooterAction::DETAILS));
    }

    // ---------------------------------------------------------------- showing

    /// Shows the window on the "Todas" chip and starts polling.
    pub fn show(self: &Rc<Self>) {
        self.set_filter(Filter::ALL);
        if !frame::show(&self.ui, "the downloads window") {
            return;
        }
        self.visible.set(true);
        self.still.set(crate::motion::reduce_motion());
        self.ui.invoke_focus_window();
        // no text cursor anywhere until asked: its blink repaints the whole window twice a second (3.5 % CPU idle
        // against 0.2 %)
        let w = Rc::downgrade(self);
        self.poll.start(TimerMode::Repeated, POLL, move || {
            if let Some(d) = w.upgrade() {
                d.tick();
            }
        });
        self.remote.check_files();
        self.remote.refresh();
        self.reload(); // visible now: the rows' pictures are asked for
    }

    /// Hidden: no polling, no animation (a hidden window costs no wakeups), no pictures kept.
    pub fn hide(&self) {
        let _ = self.ui.hide();
        self.visible.set(false);
        self.poll.stop();
        self.anim.stop();
        self.st.borrow_mut().pictures.clear();
        self.reload();
    }

    /// The --preview pictures: shown on a chip, maybe with a row selected; no timers.
    pub fn preview(&self, f: Filter, select: Option<i32>) {
        let _ = self.ui.show();
        self.set_filter(f);
        if let Some(i) = select {
            self.select(|s, shown| s.press(shown, i as usize, false, false));
        }
    }

    /// The keyboard moved the selection (`go`: the row it went to): that row scrolled into view.
    fn move_to(&self, go: impl FnOnce(&mut Selection, &[u64]) -> Option<usize>) {
        if let Some(i) = self.select(go) {
            self.ui.invoke_scroll_to_row(i as i32);
        }
    }

    /// Changes the selection against the rows shown, then shows it.
    fn select<R>(&self, change: impl FnOnce(&mut Selection, &[u64]) -> R) -> R {
        let r = {
            let mut st = self.st.borrow_mut();
            let st = &mut *st;
            change(&mut st.selection, &st.shown)
        };
        self.reload();
        r
    }

    fn tick(&self) {
        self.remote.refresh(); // its answer reloads the window
        let n = {
            let mut st = self.st.borrow_mut();
            st.ticks += 1;
            st.ticks
        };
        if n % CHECK_FILES_EVERY == 0 {
            self.remote.check_files(); // a video moved or deleted meanwhile shows as gone, with Reintentar
        }
    }

    /// One line over the list; clears itself after 6 s.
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

    /// The chip that is on.
    fn filter(&self) -> Filter {
        self.remote.with_query(|q| q.status)
    }

    fn set_filter(&self, f: Filter) {
        self.change_query(|q| q.status = f);
    }

    /// "Limpiar filtros": every row again (chip Todas, no search, both menus back to all); the order stays.
    fn clear_filters(&self) {
        self.ui.set_search_text(SharedString::new());
        self.change_query(|q| {
            q.status = Filter::ALL;
            q.menus = Menus::default();
        });
        // the button is gone: the keyboard goes to the list (not the search box: no text cursor blinking for nothing)
        self.ui.invoke_focus_list();
    }

    /// The search box or the order changed: the list again.
    fn requery(&self) {
        self.change_query(|_| {});
    }

    /// Chip, search box, menus or order changed: the back answers the new list. The search box and the order are
    /// read as they are now (the order is a choice: Prefs).
    fn change_query(&self, change: impl FnOnce(&mut Request)) {
        let mut q = self.remote.query();
        change(&mut q);
        q.text = self.ui.get_search_text().to_string();
        q.sort = self.remote.prefs().sort();
        self.remote.set_query(q);
        self.reload();
    }

    /// Descargar: what is on the clipboard; when nothing there is a link, the sheet asks for one.
    fn download(&self) {
        self.remote.submit_copied(|| with(|d| d.ask_link()));
    }

    /// The link sheet, empty.
    fn ask_link(&self) {
        self.ui.set_link_text(SharedString::new());
        self.say_on_link_sheet("", false);
        self.ui.set_link_sheet_open(true);
    }

    /// The line under the link sheet's field: grey while the back looks at the link, red when it had nothing.
    fn say_on_link_sheet(&self, text: &str, searching: bool) {
        self.ui.set_link_message(text.into());
        self.ui.set_link_searching(searching);
    }

    /// The link sheet's link had no video.
    fn say_nothing_found(&self) {
        self.say_on_link_sheet(&t("Ese enlace no tiene un video compatible"), false);
    }

    /// The --preview pictures: the link sheet open with `text`, saying it had no video when `nothing`.
    pub fn show_link_sheet(&self, text: &str, nothing: bool) {
        self.ask_link();
        self.ui.set_link_text(text.into());
        if nothing {
            self.say_nothing_found();
        }
    }

    fn close_link_sheet(&self) {
        self.ui.set_link_sheet_open(false);
        self.ui.set_link_text(SharedString::new());
        self.ui.invoke_focus_window();
    }

    /// The link sheet answered. Cancelar closes it; Descargar sends its text and the sheet stays, saying it is
    /// looking, until the back answers: a link → it closes (the row shows); nothing → it says so, the text there to
    /// fix; an error → it closes.
    fn link_answered(&self, ok: bool) {
        if !ok {
            self.close_link_sheet();
            return;
        }
        let text = self.ui.get_link_text().trim().to_string();
        if text.is_empty() || self.ui.get_link_searching() {
            return;
        }
        self.say_on_link_sheet(&t("Buscando el video…"), true);
        self.remote.submit(&text, move |found| {
            with(|d| {
                if !d.ui.get_link_sheet_open() || !d.ui.get_link_searching() {
                    return; // cancelled meanwhile
                }
                if found == Some(false) {
                    d.say_nothing_found();
                } else {
                    d.close_link_sheet();
                }
            });
        });
    }

    // ---------------------------------------------------------------- reading the mirror

    fn job_at(&self, row: usize) -> Option<Row> {
        let id = *self.st.borrow().shown.get(row)?;
        self.remote.job(id)
    }

    fn first_selected(&self) -> Option<Row> {
        let id = {
            let st = self.st.borrow();
            st.selection.first(&st.shown)?
        };
        self.remote.job(id)
    }

    /// Everything the window shows, from the mirror. Cheap: runs after each state and after each click.
    pub fn reload(&self) {
        frame::follow(&self.ui, self.remote.prefs());
        if self.language.switched() {
            let mut st = self.st.borrow_mut();
            st.details_for = None; // written in the other language
            st.details_text.clear();
            drop(st);
            self.ui.set_field_message(SharedString::new());
            if !self.ui.get_link_searching() {
                self.ui.set_link_message(SharedString::new()); // worded in the other language
            }
        }
        let seen = self.remote.with_mirror(Seen::read);
        let q = self.remote.query();
        let first = self.reload_rows(&seen);
        self.reload_filters(&q, &seen.filtered, seen.total);
        self.reload_notice(seen.notice.as_ref());
        self.reload_alert(&seen.failed);
        let details_open = self.reload_footer(q.status, seen.paused);
        self.animate(seen.shown.iter().any(|(j, _)| j.status == Status::DOWNLOADING));
        self.refresh_details(details_open, first);
    }

    /// The list: replaced only when its rows changed, else row by row where something changed. The first selected
    /// row (what Detalles shows).
    fn reload_rows(&self, seen: &Seen) -> Option<Row> {
        let now = instatray_shared::time::now_ms();
        let ids: Vec<u64> = seen.shown.iter().map(|(j, _)| j.id).collect();
        let mode = self.remote.prefs().thumbnails();
        self.ui.set_pictures(pictures(mode));
        let wanted: Vec<u64> = if mode == Thumbnails::Off {
            Vec::new()
        } else {
            seen.shown.iter().filter(|(j, _)| view::file_there(j)).map(|(j, _)| j.id).collect()
        };
        let first = self.show_rows(seen, &ids, &wanted, now);
        self.ask_picture(&wanted);
        first
    }

    /// The rows themselves (`reload_rows`).
    fn show_rows(&self, seen: &Seen, ids: &[u64], wanted: &[u64], now: i64) -> Option<Row> {
        let mut st = self.st.borrow_mut();
        st.selection.retain(ids);
        st.pictures.retain(|id, _| wanted.contains(id));
        let data: Vec<RowData> = seen
            .shown
            .iter()
            .map(|(j, place)| {
                let picture = st.pictures.get(&j.id).cloned().flatten();
                row_data(j, *place, now, seen.tools_busy, st.selection.contains(j.id), picture)
            })
            .collect();
        if st.shown == ids {
            for (i, r) in data.into_iter().enumerate() {
                if self.rows.row_data(i).as_ref() != Some(&r) {
                    self.rows.set_row_data(i, r);
                }
            }
        } else {
            self.rows.set_vec(data);
            st.shown = ids.to_vec();
        }
        let first = st.selection.first(&st.shown)?;
        seen.shown.iter().find(|(j, _)| j.id == first).map(|(j, _)| j.clone())
    }

    /// The next picture the list lacks, one at a time and only while the window shows: each answer reloads, which
    /// asks for the next.
    fn ask_picture(&self, wanted: &[u64]) {
        if !self.visible.get() {
            return;
        }
        let id = {
            let mut st = self.st.borrow_mut();
            if st.picture_asked {
                return;
            }
            let Some(id) = wanted.iter().find(|id| !st.pictures.contains_key(id)).copied() else { return };
            st.picture_asked = true;
            id
        };
        self.remote.thumbnail(id, move |png| {
            with(|d| {
                let picture = png.and_then(|p| tiles::picture(&p));
                d.set_picture(id, picture);
                d.st.borrow_mut().picture_asked = false;
                d.reload();
            });
        });
    }

    /// A row's picture (the back's answer; the previews' samples).
    pub fn set_picture(&self, id: u64, picture: Option<Image>) {
        self.st.borrow_mut().pictures.insert(id, picture);
    }

    /// The chips, the site / author / order menus, the summary and the empty list's text.
    fn reload_filters(&self, q: &Request, filtered: &QueryResult, total: usize) {
        let ui = &self.ui;
        let chips: Vec<ChipData> = Filter::VALUES
            .iter()
            .map(|f| ChipData {
                label: t(view::filter_label(*f)).into(),
                count: filtered.count(*f) as i32,
                on: *f == q.status,
            })
            .collect();
        update(&ui.get_chips(), chips, |c| ui.set_chips(c));
        let (site_values, site_entries, site_text) = view::site_menu(q.menus.site, &filtered.sites);
        let (author_values, author_entries, author_text) = view::author_menu(&q.menus.author, &filtered.authors);
        {
            let mut st = self.st.borrow_mut();
            st.site_values = site_values;
            st.author_values = author_values;
        }
        update(&ui.get_site_options(), site_entries, |e| ui.set_site_options(e));
        ui.set_site_text(site_text.into());
        update(&ui.get_author_options(), author_entries, |e| ui.set_author_options(e));
        ui.set_author_text(author_text.into());
        let (text, entries) = view::choice(&Sort::VALUES, self.remote.prefs().sort(), |s| t(view::sort_label(s)));
        ui.set_sort_text(text.into());
        update(&ui.get_sort_options(), entries, |e| ui.set_sort_options(e));
        ui.set_summary(query_view::summary_line(&q.text, &q.menus, filtered.shown.len(), total).into());
        let narrowed = query_view::narrows(&q.text, &q.menus);
        ui.set_empty_text(view::empty_text(q.status, self.remote.prefs().is_watching(), narrowed).into());
        // an empty list with nothing filtered out invites the first link; else it offers to show everything again
        ui.set_empty_invites(!narrowed && q.status == Filter::ALL);
        ui.set_empty_clears(narrowed || q.status != Filter::ALL);
    }

    /// The card of links the watcher skipped.
    fn reload_notice(&self, notice: Option<&(Notice, HashMap<String, String>)>) {
        match notice {
            Some((n, titles)) => {
                self.ui.set_has_notice(true);
                self.ui.set_notice_tile(tiles::tile(n.links[0].site));
                self.ui.set_notice_headline(view::headline(n).into());
                self.ui.set_notice_detail(view::detail(n, |k| titles.get(k).cloned()).into());
                self.ui.set_notice_action(view::notice_action(n.kind).into());
            }
            None => self.ui.set_has_notice(false),
        }
    }

    /// The alert over the list: the newest problem only the user can fix, and what to do.
    fn reload_alert(&self, failed: &[Row]) {
        let rows: Vec<&Row> = failed.iter().collect();
        let alert = {
            let mut st = self.st.borrow_mut();
            // a row retried or removed may fail again later: its alert comes back then
            st.dismissed.retain(|id| failed.iter().any(|j| j.id == *id));
            view::alert(&rows, &st.dismissed)
        };
        let ui = &self.ui;
        ui.set_has_alert(alert.is_some());
        if let Some(a) = &alert {
            ui.set_alert_headline(a.headline.as_str().into());
            ui.set_alert_help(a.help.as_str().into());
            ui.set_alert_action(a.fix.text().into());
        }
        self.st.borrow_mut().alert = alert;
    }

    /// The alert's button: Ajustes where the fix is, or a retry of every download it is about.
    fn fix_alert(&self) {
        let Some((fix, rows)) = self.st.borrow().alert.as_ref().map(|a| (a.fix, a.rows.clone())) else { return };
        match fix {
            Fix::Cookies => (self.on_settings)(Some(SettingsTab::Cookies)),
            Fix::Tools => (self.on_settings)(Some(SettingsTab::General)),
            Fix::Retry => rows.into_iter().for_each(|id| self.remote.retry(id)),
        }
    }

    /// The footer (the watch switch, the folder, the chip's actions); whether Detalles is open.
    fn reload_footer(&self, filter: Filter, paused: bool) -> bool {
        let prefs = self.remote.prefs();
        let watching = prefs.is_watching();
        self.ui.set_watching(watching);
        self.ui.set_watch_text(view::watch_text(watching).into());
        self.ui.set_folder_text(settings_view::videos_folder_label(prefs).into());
        let details_open = prefs.details_open();
        self.ui.set_details_open(details_open);
        let footer: Vec<FooterItem> =
            view::footer(filter).into_iter().map(|a| view::footer_item(a, paused, details_open)).collect();
        update(&self.ui.get_footer_actions(), footer, |f| self.ui.set_footer_actions(f));
        details_open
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
    fn refresh_details(&self, open: bool, first: Option<Row>) {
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
                // the back failed: shown as no output yet
                let out = out.unwrap_or_default();
                d.set_details(Some(id), view::details_text(&j, instatray_shared::time::now_ms(), &out));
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
        self.ui.set_details_scroll(if same_row { self.ui.get_details_end() } else { 0.0 });
        let mut st = self.st.borrow_mut();
        st.details_for = id;
        st.details_text = text;
    }

    // ---------------------------------------------------------------- doing

    fn row_button(&self, row: usize, which: RowButton) {
        let Some(j) = self.job_at(row) else { return };
        let action = match which {
            RowButton::Primary => view::primary(&j),
            RowButton::Secondary => Some(view::secondary(&j)),
            RowButton::Dismiss => Some(view::dismiss(&j)),
            RowButton::Actions => Some(Action::ACTIONS),
        };
        if let Some(a) = action {
            self.run(a, &j);
        }
    }

    /// The blue button's action (double click, Enter), when the row has one.
    fn run_primary(&self, j: Option<Row>) {
        if let Some((a, j)) = j.and_then(|j| Some((view::primary(&j)?, j))) {
            self.run(a, &j);
        }
    }

    fn run(&self, a: Action, j: &Row) {
        let r = &self.remote;
        match a {
            Action::CANCEL => r.cancel(j.id),
            Action::TOP => r.to_top(j.id),
            Action::REMOVE => r.remove(j.id),
            Action::PLAY | Action::REVEAL => {
                let Some(file) = j.files.first() else { return };
                // the back checks the files (checkFiles): the front never touches the disk, whose first access
                // may stop this thread on a macOS permission prompt; Explorer would show an unrelated folder
                if j.missing {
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
                self.sheet.ask(
                    &self.ui,
                    view::remove_question(&[j]),
                    true,
                    on_yes(move |d: &Downloads| d.remote.remove(id)),
                );
            }
            Action::DELETE_FILE => {
                let id = j.id;
                let delete = on_yes(move |d: &Downloads| d.remote.delete_files(id));
                self.sheet.ask(&self.ui, view::delete_file_question(j), false, delete);
                // Enter answers No
            }
            Action::ACTIONS => (self.on_actions)(j.id),
            Action::COOKIES => (self.on_settings)(Some(SettingsTab::Cookies)),
        }
        self.reload();
    }

    fn delete_selected(&self) {
        let ids = {
            let st = self.st.borrow();
            st.selection.in_order(&st.shown)
        };
        let jobs: Vec<Row> =
            ids.into_iter().filter_map(|id| self.remote.job(id)).filter(view::removable_by_key).collect();
        if jobs.is_empty() {
            return;
        }
        let refs: Vec<&Row> = jobs.iter().collect();
        let ids: Vec<u64> = jobs.iter().map(|j| j.id).collect();
        self.sheet.ask(
            &self.ui,
            view::remove_question(&refs),
            true,
            on_yes(move |d: &Downloads| {
                for id in ids {
                    d.remote.remove(id);
                }
            }),
        );
    }

    fn footer_action(&self, a: FooterAction) {
        match a {
            FooterAction::PAUSE => self.remote.set_paused(!self.remote.paused()),
            FooterAction::CANCEL_ALL => self.sheet.ask(
                &self.ui,
                view::question(t("¿Cancelar la descarga actual y quitar las que esperan?"), "", String::new()),
                true,
                on_yes(|d: &Downloads| d.remote.cancel_all()),
            ),
            FooterAction::RETRY_ALL => {
                for j in self.shown_where(failed) {
                    self.remote.retry(j);
                }
            }
            FooterAction::DELETE_ALL_FAILED => {
                self.remove_all(failed, lang::key("¿Quitar de la lista las %d descargas fallidas?"), None);
            }
            FooterAction::REMOVE_ALL_DONE => self.remove_all(
                |j| j.status == Status::DONE,
                lang::key("¿Quitar de la lista las %d descargas listas?"),
                Some(lang::key("Los videos se quedan en tu carpeta.")),
            ),
            FooterAction::DETAILS => {
                let p = self.remote.prefs();
                p.set_details_open(!p.details_open());
            }
        }
        self.reload();
    }

    /// The shown rows that match (bulk actions only touch what the list shows: with a search, the rest stays).
    fn shown_where(&self, which: impl Fn(&Row) -> bool) -> Vec<u64> {
        let ids = self.st.borrow().shown.clone();
        self.remote.with_mirror(|m| ids.into_iter().filter(|id| m.job(*id).is_some_and(&which)).collect())
    }

    /// question: Spanish key with one %d; detail: Spanish key.
    fn remove_all(&self, which: impl Fn(&Row) -> bool, question: &str, detail: Option<&str>) {
        let ids = self.shown_where(which);
        if ids.is_empty() {
            return;
        }
        let q = view::question(lang::f(question, &[&ids.len()]), "", detail.map_or_else(String::new, t));
        self.sheet.ask(&self.ui, q, true, on_yes(move |d: &Downloads| d.remote.remove_finished(&ids)));
    }

    // ---------------------------------------------------------------- the row's context menu

    fn show_menu(&self, row: usize, x: f32, y: f32) {
        let Some(j) = self.job_at(row) else { return };
        if !self.st.borrow().selection.contains(j.id) {
            self.st.borrow_mut().selection.only(j.id);
        }
        let (cmds, entries): (Vec<MenuCmd>, Vec<MenuEntry>) = view::row_menu(&j).into_iter().unzip();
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
            (st.menu.get(i).copied(), st.menu_job)
        };
        let (Some(cmd), Some(j)) = (cmd, self.remote.job(id)) else { return };
        match cmd {
            MenuCmd::Act(a) => self.run(a, &j),
            MenuCmd::CopyLink => self.remote.copy(&j.link.url),
            MenuCmd::Details => {
                self.st.borrow_mut().selection.only(id);
                let p = self.remote.prefs();
                if !p.details_open() {
                    p.set_details_open(true);
                }
                self.reload();
            }
            MenuCmd::Separator => {}
        }
    }
}

// ---------------------------------------------------------------- building what the .slint shows

/// The rows the Fallidas chip lists (failed or cancelled): what its footer's actions touch.
fn failed(j: &Row) -> bool {
    Filter::FAILED.matches(j.status)
}

/// Ajustes → Miniaturas as the rows paint it.
fn pictures(t: Thumbnails) -> Pictures {
    match t {
        Thumbnails::Off => Pictures::Off,
        Thumbnails::On => Pictures::On,
        Thumbnails::Both => Pictures::Both,
    }
}

fn row_data(
    j: &Row,
    queue_position: usize,
    now: i64,
    tools_busy: bool,
    selected: bool,
    picture: Option<Image>,
) -> RowData {
    let primary = view::primary(j);
    let (mark, subtitle) = view::subtitle(j, queue_position, now, tools_busy);
    let (secondary, dismiss) = (view::secondary(j), view::dismiss(j));
    RowData {
        title: view::title(j).into(),
        subtitle: subtitle.into(),
        mark,
        tone: view::tone(j),
        help: view::problem(j).map(|p| p.help).unwrap_or_default().into(),
        tile: tiles::tile(j.link.site),
        has_picture: picture.is_some(),
        picture: picture.unwrap_or_default(),
        bar: view::bar_mode(j),
        fraction: view::fraction(j),
        primary_label: primary.map_or_else(String::new, Action::text).into(),
        primary_glyph: primary.map_or(GlyphKind::None, Action::glyph),
        has_primary: primary.is_some(),
        secondary_label: secondary.text().into(),
        secondary_glyph: secondary.glyph(),
        dismiss_glyph: dismiss.glyph(),
        // the icon-only column: the tooltip names the action
        dismiss_tip: dismiss.text().into(),
        selected,
    }
}
