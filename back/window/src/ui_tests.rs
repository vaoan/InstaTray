//! Behaviour tests of the real windows (downloads, Ajustes, Acciones), headless: Slint's testing platform (no
//! screen, mock time) with the back replaced by `Remote::offline`, which records every request. Keys and clicks go
//! through the window as the system would send them, so the .slint key handlers, focus and popups are what is
//! tested, not only the Rust behind them.

use crate::actions::Actions;
use crate::downloads::{self, Downloads, Hooks};
use crate::frame::Frame;
use crate::preview::{fixture_state, Fixture};
use crate::remote::Remote;
use crate::settings::{self, Settings};
use crate::{actions, Pictures, RowButton, SettingsTab, Theme};
use i_slint_backend_testing::{self as testing, AccessibleRole, ElementHandle, ElementQuery};
use instatray_engine::{Quality, Site};
use instatray_shared::job::Filter;
use instatray_shared::message::Message;
use instatray_shared::ops::Op;
use instatray_shared::prefs::{key, Thumbnails};
use instatray_shared::query::Request;
use instatray_shared::replies::{self, AudioOutcome, AudioResult, Inspection};
use instatray_shared::wire::{self, Obj};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, Model, SharedString};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// Every request the window sent: (op, the whole request).
type Calls = Arc<Mutex<Vec<(Op, Obj)>>>;

/// One test's world: the language lock (texts are process-wide), Slint's testing platform on this thread, Spanish.
fn start() -> MutexGuard<'static, ()> {
    let guard = crate::LANG.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    testing::init_no_event_loop();
    crate::look::set_english(false);
    guard
}

/// A back that answers `answer` and records each request.
fn back(state: &Obj, answer: impl Fn(Op, &Obj) -> Option<Obj> + Send + Sync + 'static) -> (Arc<Remote>, Calls) {
    let calls = Calls::default();
    let seen = calls.clone();
    let remote = Remote::offline(
        state,
        Request::default(),
        Box::new(move |op, req| {
            seen.lock().unwrap().push((op, req.clone()));
            answer(op, req)
        }),
    );
    (remote, calls)
}

/// The requests a test's steps made (not the ones the window makes by itself while it shows).
fn ops(calls: &Calls) -> Vec<Op> {
    let background = [Op::State, Op::CheckFiles, Op::Thumbnail];
    calls.lock().unwrap().iter().map(|(op, _)| *op).filter(|op| !background.contains(op)).collect()
}

fn last(calls: &Calls, op: Op) -> Obj {
    calls.lock().unwrap().iter().rev().find(|(o, _)| *o == op).map_or_else(Obj::new, |(_, m)| m.clone())
}

/// A "set" of `key` to `value`.
fn set(key: &str, value: &str) -> (String, Option<String>) {
    (key.to_string(), Some(value.to_string()))
}

/// The key and value of the last "set".
fn last_set(calls: &Calls) -> (String, Option<String>) {
    wire::read_setting(&last(calls, Op::Set))
}

/// The sample rows of the previews: downloading yt:1, waiting ig:2, done tt:3, failed ytdl:Generic:4 and ig:5.
fn sample() -> Obj {
    fixture_state(&Request::default(), &Fixture::default())
}

fn id_of(remote: &Remote, key: &str) -> u64 {
    remote.id_by_key(key).expect(key)
}

// ---------------------------------------------------------------- input

fn settle() {
    testing::mock_elapsed_time(Duration::from_millis(20));
    slint::platform::update_timers_and_animations();
}

fn type_key(w: &slint::Window, text: impl Into<SharedString>) {
    chord_of(w, &[], text);
}

fn press(w: &slint::Window, key: Key) {
    type_key(w, key);
}

/// A key with a modifier held (`Key::Control` is ⌘ on macOS, as Slint reports it).
fn chord(w: &slint::Window, modifier: Key, text: impl Into<SharedString>) {
    chord_of(w, &[modifier], text);
}

fn chord_of(w: &slint::Window, modifiers: &[Key], text: impl Into<SharedString>) {
    crate::preview::chord(w, modifiers, text);
    settle();
}

fn tabs(w: &slint::Window, n: usize) {
    for _ in 0..n {
        press(w, Key::Tab);
    }
}

/// The element a screen reader would announce with this label (the first one).
fn labelled(ui: &impl ComponentHandle, label: &str) -> Option<ElementHandle> {
    ElementHandle::find_by_accessible_label(ui, label).next()
}

/// A right click on a row's text (its centre may be one of its buttons, which have no menu).
fn right_click(w: &slint::Window, e: &ElementHandle) {
    let (at, size) = (e.absolute_position(), e.size());
    let position = slint::LogicalPosition::new(at.x + 100.0, at.y + size.height / 2.0);
    let button = PointerEventButton::Right;
    w.dispatch_event(WindowEvent::PointerMoved { position });
    w.dispatch_event(WindowEvent::PointerPressed { position, button });
    w.dispatch_event(WindowEvent::PointerReleased { position, button });
    settle();
}

/// A click on the control with this label (a button, a tab, a menu entry: not the text inside it).
fn click(ui: &impl ComponentHandle, label: &str) {
    let mut found = ElementHandle::find_by_accessible_label(ui, label).collect::<Vec<_>>();
    found.sort_by_key(|e| e.accessible_role() == Some(AccessibleRole::Text));
    let target = found.first().unwrap_or_else(|| panic!("nothing labelled {label:?}"));
    target.mock_single_click(PointerEventButton::Left);
    settle();
}

// ---------------------------------------------------------------- the downloads window

fn downloads(state: &Obj) -> (Rc<Downloads>, Arc<Remote>, Calls) {
    downloads_with(state, |_, _| None)
}

fn downloads_with(
    state: &Obj,
    answer: impl Fn(Op, &Obj) -> Option<Obj> + Send + Sync + 'static,
) -> (Rc<Downloads>, Arc<Remote>, Calls) {
    downloads_hooked(state, answer, Hooks::default())
}

fn downloads_hooked(
    state: &Obj,
    answer: impl Fn(Op, &Obj) -> Option<Obj> + Send + Sync + 'static,
    hooks: Hooks,
) -> (Rc<Downloads>, Arc<Remote>, Calls) {
    let (remote, calls) = back(state, answer);
    let d = Downloads::new(&remote, hooks).expect("window");
    d.ui.window().set_size(slint::LogicalSize::new(720.0, 800.0)); // every sample row in sight
    d.show();
    settle();
    (d, remote, calls)
}

fn selected_rows(d: &Downloads) -> Vec<usize> {
    let rows = d.ui.get_rows();
    (0..rows.row_count()).filter(|&i| rows.row_data(i).is_some_and(|r| r.selected)).collect()
}

fn chip_on(d: &Downloads) -> usize {
    let chips = d.ui.get_chips();
    (0..chips.row_count()).find(|&i| chips.row_data(i).is_some_and(|c| c.on)).expect("one chip on")
}

/// The finished sample row tt:3 (with its file), as the back would say after "Borrar archivo": the file is gone.
fn file_gone(remote: &Remote, d: &Downloads, state: &Obj) {
    let mut s = wire::read_state(state);
    for j in &mut s.jobs {
        if let Some(mut row) = wire::read_job(j).filter(|r| r.link.key == "tt:3") {
            row.missing = true;
            *j = wire::job(&row);
        }
    }
    remote.apply_state(9, &wire::state(&s));
    d.reload();
}

#[test]
fn chips_follow_cmd_digits() {
    let _g = start();
    let (d, remote, _) = downloads(&sample());
    let w = d.ui.window();
    assert_eq!(chip_on(&d), 0);
    for (key, chip) in [("3", 2), ("5", 4), ("2", 1), ("9", 1), ("1", 0)] {
        chord(w, Key::Control, key);
        assert_eq!(chip_on(&d), chip, "⌘{key}");
        assert_eq!(remote.query().status, Filter::VALUES[chip], "the back is asked for chip {chip}");
    }
    downloads::forget();
}

#[test]
fn list_keyboard_selection() {
    let _g = start();
    let (d, _, _) = downloads(&sample());
    let w = d.ui.window();
    d.ui.invoke_focus_list();
    settle();
    let n = d.ui.get_rows().row_count();
    assert_eq!(n, 5);
    press(w, Key::DownArrow);
    assert_eq!(selected_rows(&d), [0], "↓ from nothing: the first row");
    press(w, Key::DownArrow);
    assert_eq!(selected_rows(&d), [1]);
    chord(w, Key::Shift, Key::DownArrow);
    assert_eq!(selected_rows(&d), [1, 2], "⇧↓ extends");
    press(w, Key::UpArrow);
    assert_eq!(selected_rows(&d), [1], "↑ alone selects one");
    press(w, Key::End);
    assert_eq!(selected_rows(&d), [n - 1]);
    chord(w, Key::Shift, Key::Home);
    assert_eq!(selected_rows(&d), (0..n).collect::<Vec<_>>(), "⇧Home: up to the first");
    press(w, Key::Home);
    assert_eq!(selected_rows(&d), [0]);
    chord(w, Key::Control, "a");
    assert_eq!(selected_rows(&d), (0..n).collect::<Vec<_>>(), "⌘A");
    downloads::forget();
}

#[test]
fn trash_deletes_the_file_then_the_row() {
    let _g = start();
    let state = sample();
    let (d, remote, calls) = downloads(&state);
    let w = d.ui.window();
    let done = id_of(&remote, "tt:3");
    let row =
        (0..d.ui.get_rows().row_count()).find(|&i| d.ui.get_rows().row_data(i).unwrap().title == "Baile viral #fyp");
    let row = row.expect("the finished row") as i32;

    // first click: "Borrar archivo", asked with No as the default
    d.ui.invoke_row_button(row, RowButton::Dismiss);
    settle();
    assert!(d.ui.state().get_sheet_open() && !d.ui.state().get_yes_default());
    press(w, Key::Return);
    assert!(!d.ui.state().get_sheet_open(), "Enter answers the default");
    d.ui.invoke_row_button(row, RowButton::Dismiss);
    settle();
    press(w, Key::Escape);
    assert!(!d.ui.state().get_sheet_open());
    assert!(!ops(&calls).contains(&Op::DeleteFiles), "No, twice: nothing deleted");
    d.ui.invoke_row_button(row, RowButton::Dismiss);
    settle();
    click(&d.ui, "Sí");
    assert_eq!(wire::read_job_ref(&last(&calls, Op::DeleteFiles)), Some(done));
    assert!(!ops(&calls).contains(&Op::Remove), "the row stays");

    // the file is gone: the next click takes the row off the list, Yes by default
    file_gone(&remote, &d, &state);
    d.ui.invoke_row_button(row, RowButton::Dismiss);
    settle();
    assert!(d.ui.state().get_sheet_open() && d.ui.state().get_yes_default());
    press(w, Key::Return);
    assert_eq!(wire::read_job_ref(&last(&calls, Op::Remove)), Some(done));
    downloads::forget();
}

#[test]
fn context_menu_opens_and_picks() {
    let _g = start();
    let (d, remote, calls) = downloads(&sample());
    let w = d.ui.window();
    let failed = id_of(&remote, "ig:5");
    let row = ElementQuery::from_root(&d.ui)
        .match_descendants()
        .match_accessible_role(AccessibleRole::ListItem)
        .match_predicate(|e| e.accessible_label().is_some_and(|l| l.starts_with("Un título")))
        .find_first()
        .expect("the failed row");
    right_click(w, &row);
    let entries: Vec<String> = d.ui.get_menu_entries().iter().map(|e| e.label.to_string()).collect();
    assert_eq!(
        entries[..4],
        ["Ver cookies", "Reintentar", "Borrar de la lista", "Abrir página"],
        "the row's own buttons first, then the page they left out"
    );
    assert!(labelled(&d.ui, "Copiar enlace").is_some(), "the menu shows");
    assert_eq!(selected_rows(&d).len(), 1, "the clicked row is selected");

    // the menu has the keyboard: ↓↓ to the second entry, Enter picks it
    press(w, Key::DownArrow);
    press(w, Key::DownArrow);
    press(w, Key::Return);
    assert_eq!(wire::read_job_ref(&last(&calls, Op::Retry)), Some(failed));
    assert!(labelled(&d.ui, "Copiar enlace").is_none(), "the menu closed");

    // again, a pick by pointer
    right_click(w, &row);
    click(&d.ui, "Copiar enlace");
    assert!(wire::read_text(&last(&calls, Op::Copy)).starts_with("https://"));

    // ⌘Enter on the list opens it for the selection; Esc closes it and asks nothing
    let before = ops(&calls).len();
    d.ui.invoke_focus_list();
    settle();
    chord(w, Key::Control, Key::Return);
    assert!(labelled(&d.ui, "Copiar enlace").is_some(), "⌘Enter opens the menu");
    press(w, Key::Escape);
    assert!(labelled(&d.ui, "Copiar enlace").is_none());
    assert_eq!(ops(&calls).len(), before);
    downloads::forget();
}

#[test]
fn requests_reach_the_back() {
    let _g = start();
    let nothing = |op, _: &Obj| matches!(op, Op::Submit | Op::SubmitCopied).then(|| wire::found(false));
    let (d, remote, calls) = downloads_with(&sample(), nothing);
    let w = d.ui.window();

    // Descargar: what is copied ("submitCopied"); nothing there → the sheet asks for a link, the cursor in its field
    d.ui.invoke_download();
    assert!(ops(&calls).contains(&Op::SubmitCopied));
    assert!(d.ui.get_link_sheet_open() && d.ui.get_link_message().is_empty());
    // a link typed in it, Enter: "submit"; nothing found → the sheet again, saying so, the text there to fix
    for c in "https://nada.example/x".chars() {
        type_key(w, c);
    }
    press(w, Key::Return);
    assert_eq!(wire::read_text(&last(&calls, Op::Submit)), "https://nada.example/x");
    assert!(d.ui.get_link_sheet_open());
    assert_eq!(d.ui.get_link_message(), "Ese enlace no tiene un video compatible");
    assert_eq!(d.ui.get_link_text(), "https://nada.example/x");
    // Esc: Cancelar, nothing sent, the text forgotten
    let sent = ops(&calls).len();
    press(w, Key::Escape);
    assert!(!d.ui.get_link_sheet_open() && d.ui.get_link_text().is_empty());
    assert_eq!(ops(&calls).len(), sent);
    // ⌘L: the sheet at once, the clipboard not looked at
    chord(w, Key::Control, "l");
    assert!(d.ui.get_link_sheet_open());
    assert_eq!(ops(&calls).len(), sent);
    press(w, Key::Escape);

    // a row's buttons: the waiting one goes first, the failed one is retried
    let rows: Vec<String> = d.ui.get_rows().iter().map(|r| r.title.to_string()).collect();
    let waiting = rows.iter().position(|t| t == "Reel de @fulano").unwrap() as i32;
    d.ui.invoke_row_button(waiting, RowButton::Primary);
    assert_eq!(wire::read_job_ref(&last(&calls, Op::Top)), Some(id_of(&remote, "ig:2")));
    // the footer: pause the queue (shown at once), then the watcher's switch is a "set"
    d.ui.invoke_footer_action(0);
    assert_eq!(last_set(&calls).0, key::PAUSED);
    d.ui.invoke_toggle_watch();
    assert_eq!(last_set(&calls), set(key::WATCHING, "false"));
    assert!(!d.ui.get_watching());
    downloads::forget();
}

#[test]
fn closing_the_window() {
    let _g = start();
    let closed = Rc::new(Cell::new(0));
    let c = closed.clone();
    let close: Rc<dyn Fn()> = Rc::new(move || c.set(c.get() + 1));
    let (d, _, _) = downloads_hooked(&sample(), |_, _| None, Hooks { close, ..Hooks::default() });
    d.ui.invoke_focus_window();
    chord(d.ui.window(), Key::Control, "w");
    assert_eq!(closed.get(), 1, "⌘W");
    d.ui.window().dispatch_event(WindowEvent::CloseRequested);
    assert_eq!(closed.get(), 2, "the red button");
    // what closing does then (front.rs close_window: hidden with frontAtStart, else the process ends) can't run
    // here; hiding stops the window
    d.hide();
    assert!(!d.ui.window().is_visible());
    downloads::forget();
}

#[test]
fn a_cookies_failure_opens_the_cookies_tab() {
    let _g = start();
    let asked = Rc::new(RefCell::new(Vec::new()));
    let a = asked.clone();
    let settings: Rc<dyn Fn(Option<SettingsTab>)> = Rc::new(move |tab| a.borrow_mut().push(tab));
    let (d, _, _) = downloads_hooked(&sample(), |_, _| None, Hooks { settings, ..Hooks::default() });
    click(&d.ui, "Ver cookies");
    assert_eq!(*asked.borrow(), [Some(SettingsTab::Cookies)], "the failed Instagram row");
    d.ui.invoke_open_settings();
    assert_eq!(asked.borrow().last(), Some(&None), "⚙ opens Ajustes where it was");
    downloads::forget();
}

#[test]
fn an_alert_says_what_only_the_user_can_fix() {
    let _g = start();
    let asked = Rc::new(RefCell::new(Vec::new()));
    let a = asked.clone();
    let settings: Rc<dyn Fn(Option<SettingsTab>)> = Rc::new(move |tab| a.borrow_mut().push(tab));
    let (d, _, _) = downloads_hooked(&sample(), |_, _| None, Hooks { settings, ..Hooks::default() });
    // the Instagram row wants a session; the 403 one is only on its row
    assert!(d.ui.get_has_alert());
    assert!(d.ui.get_alert_headline().starts_with("Instagram pide sesión"));
    assert!(d.ui.get_alert_help().starts_with("Abre Instagram en tu navegador"), "what to do, step by step");
    assert_eq!(d.ui.get_alert_action(), "Ver cookies");
    d.ui.invoke_alert_fix();
    assert_eq!(*asked.borrow(), [Some(SettingsTab::Cookies)]);
    d.ui.invoke_alert_dismiss();
    assert!(!d.ui.get_has_alert(), "✕ hides it");
    d.reload();
    assert!(!d.ui.get_has_alert(), "and it stays hidden for that download");
    downloads::forget();
}

#[test]
fn an_empty_list_asks_for_a_link_or_clears_the_filters() {
    let _g = start();
    let watching = fixture_state(&Request::default(), &Fixture { jobs: false, ..Fixture::default() });
    let (d, _, _) = downloads(&watching);
    assert!(d.ui.get_empty_invites());
    assert_eq!(d.ui.get_empty_text(), "Copia el enlace de un video y aparecerá aquí.");
    click(&d.ui, "Pegar enlace");
    assert!(d.ui.get_link_sheet_open(), "the button opens the link sheet");
    downloads::forget();

    // with the watcher off, copying does nothing: the text says to paste
    let paused = fixture_state(&Request::default(), &Fixture { jobs: false, watching: false, ..Fixture::default() });
    let (d, _, _) = downloads(&paused);
    assert_eq!(d.ui.get_empty_text(), "Pega el enlace de un video para descargarlo.");
    // another chip, or a search, has nothing to paste for
    d.ui.invoke_chip_clicked(4);
    settle();
    assert!(!d.ui.get_empty_invites());
    assert_eq!(d.ui.get_empty_text(), "No hay descargas fallidas.");
    // …but it can show everything again: chip Todas, no search
    assert!(d.ui.get_empty_clears());
    d.ui.set_search_text("pan".into());
    d.ui.invoke_search_edited();
    settle();
    assert_eq!(d.ui.get_empty_text(), "Nada coincide con la búsqueda.");
    click(&d.ui, "Limpiar filtros");
    settle();
    assert_eq!((chip_on(&d), d.ui.get_search_text().as_str()), (0, ""));
    assert!(d.ui.get_empty_invites() && !d.ui.get_empty_clears(), "nothing filters it any more");
    downloads::forget();
}

// ---------------------------------------------------------------- Ajustes

fn settings_window() -> (Rc<Settings>, Calls) {
    settings_closing(Rc::new(|| {}))
}

/// Ajustes, closing with `on_close`.
fn settings_closing(on_close: Rc<dyn Fn()>) -> (Rc<Settings>, Calls) {
    let state = fixture_state(&Request::default(), &Fixture { jobs: false, ..Fixture::default() });
    let (remote, calls) = back(&state, |op, _| match op {
        Op::MissingTools => Some(wire::tools(&[])),
        _ => None,
    });
    let s = Settings::new(&remote, vec![Site::INSTAGRAM, Site::YOUTUBE], on_close).expect("Ajustes");
    s.ui.window().set_size(slint::LogicalSize::new(640.0, 700.0));
    s.open();
    settle();
    (s, calls)
}

#[test]
fn settings_tabs() {
    let _g = start();
    let (s, _) = settings_window();
    let w = s.ui.window();
    assert_eq!(s.ui.get_page(), SettingsTab::General);
    for (key, page) in [("2", SettingsTab::Quality), ("3", SettingsTab::Cookies), ("1", SettingsTab::General)] {
        chord(w, Key::Control, key);
        assert_eq!(s.ui.get_page(), page, "⌘{key}");
    }
    chord(w, Key::Control, Key::Tab);
    assert_eq!(s.ui.get_page(), SettingsTab::Quality, "⌃Tab: the next tab");
    chord_of(w, &[Key::Control, Key::Shift], Key::Backtab);
    assert_eq!(s.ui.get_page(), SettingsTab::General, "⇧⌃Tab: the previous one");
    click(&s.ui, "Cookies");
    assert_eq!(s.ui.get_page(), SettingsTab::Cookies, "a click on the tab");
    click(&s.ui, "General");
    click(&s.ui, "Ver sitios");
    assert_eq!(s.ui.get_page(), SettingsTab::Cookies, "the General tab's cookie card leads there");
    settings::forget();
}

#[test]
fn choice_menu_by_keyboard() {
    let _g = start();
    let (s, calls) = settings_window();
    let w = s.ui.window();
    let open = |s: &Settings| labelled(&s.ui, "Oscuro").is_some();
    tabs(w, 2); // the tabs, then Tema
    assert!(!open(&s));
    press(w, Key::Return);
    assert!(open(&s), "Enter opens the menu");
    press(w, Key::DownArrow);
    press(w, Key::Escape);
    assert!(!open(&s), "Esc closes it");
    assert!(!ops(&calls).contains(&Op::Set), "…choosing nothing");
    press(w, Key::DownArrow);
    assert!(open(&s), "↓ opens it again: the focus came back to the menu's button");
    press(w, Key::UpArrow); // from Claro (checked) to Sistema
    press(w, Key::Return);
    assert!(!open(&s));
    assert_eq!(last_set(&calls), set(key::APPEARANCE, "system"));
    press(w, Key::Space);
    assert!(open(&s), "Space opens it too, from the same button");
    press(w, Key::Escape);
    settings::forget();
}

#[test]
fn theme_switch() {
    let _g = start();
    let (s, calls) = settings_window();
    assert!(!s.ui.global::<Theme>().get_dark());
    s.ui.invoke_theme_picked(2);
    settle();
    assert_eq!(last_set(&calls), set(key::APPEARANCE, "dark"));
    assert!(s.ui.global::<Theme>().get_dark(), "dark at once");
    assert_eq!(s.ui.get_theme_text(), "Oscuro");
    s.ui.invoke_theme_picked(1);
    settle();
    assert!(!s.ui.global::<Theme>().get_dark());
    settings::forget();
}

#[test]
fn language_switch_is_live() {
    let _g = start();
    let (s, calls) = settings_window();
    assert!(labelled(&s.ui, "Calidad").is_some());
    assert_eq!(s.ui.get_theme_text(), "Claro");
    s.ui.invoke_language_picked(2); // English
    settle();
    assert_eq!(last_set(&calls), set(key::LANGUAGE, "en"));
    assert_eq!(s.ui.get_theme_text(), "Light", "texts built in Rust");
    assert!(labelled(&s.ui, "Quality").is_some(), "@tr texts of the .slint");
    assert!(labelled(&s.ui, "Calidad").is_none());
    s.ui.invoke_language_picked(1); // Español
    settle();
    assert_eq!(s.ui.get_theme_text(), "Claro");
    assert!(labelled(&s.ui, "Calidad").is_some());
    settings::forget();
}

#[test]
fn language_switch_reaches_every_window() {
    let _g = start();
    let (d, remote, _) = downloads(&sample());
    let s = Settings::new(&remote, vec![Site::YOUTUBE], Rc::new(|| {})).expect("Ajustes");
    d.show_field_message("Ese enlace no tiene un video compatible");
    s.ui.invoke_language_picked(2); // English, applied by Ajustes first
    settle();
    d.reload(); // the state behind the change
    assert_eq!(d.ui.get_field_message(), "", "the downloads window drops what it wrote in Spanish too");
    s.ui.invoke_language_picked(1);
    settle();
    settings::forget();
    downloads::forget();
}

/// The install's progress line is the back's data, worded where it is shown: a language change words it again.
#[test]
fn install_progress_follows_the_language() {
    let _g = start();
    let state = fixture_state(&Request::default(), &Fixture { jobs: false, ..Fixture::default() });
    let line = Message::new("Instalando %s… (la cola espera)").arg("deno");
    let (remote, calls) = back(&state, move |op, _| match op {
        Op::MissingTools => Some(wire::tools(&[])),
        // a progress line and no end: the install is still running
        Op::InstallTools => Some(wire::progress(&line)),
        _ => None,
    });
    let s = Settings::new(&remote, vec![Site::YOUTUBE], Rc::new(|| {})).expect("Ajustes");
    s.open();
    settle();
    s.ui.invoke_install();
    settle();
    assert!(ops(&calls).contains(&Op::InstallTools));
    assert_eq!(s.ui.get_tools_text(), "Instalando deno… (la cola espera)");
    assert!(!s.ui.get_install_enabled(), "one install at a time");
    s.ui.invoke_language_picked(2); // English
    settle();
    s.reload(); // the state behind the change
    assert_eq!(s.ui.get_tools_text(), "Installing deno… (the queue waits)");
    s.ui.invoke_language_picked(1);
    settle();
    s.reload();
    assert_eq!(s.ui.get_tools_text(), "Instalando deno… (la cola espera)");
    settings::forget();
}

#[test]
fn settings_close_and_confirm() {
    let _g = start();
    let closed = Rc::new(Cell::new(0));
    let c = closed.clone();
    let (s, _) = settings_closing(Rc::new(move || c.set(c.get() + 1)));
    press(s.ui.window(), Key::Escape);
    assert_eq!(closed.get(), 1, "Esc closes Ajustes");
    chord(s.ui.window(), Key::Control, "w");
    assert_eq!(closed.get(), 2, "⌘W too");
    // with a question showing, ⌘W answers No and closes the window
    s.ui.open_sheet(crate::view::question("¿Sí?".into(), "", String::new()), false);
    settle();
    assert!(s.ui.state().get_sheet_open());
    chord(s.ui.window(), Key::Control, "w");
    assert!(!s.ui.state().get_sheet_open(), "answered No");
    assert_eq!(closed.get(), 3, "and closed");
    settings::forget();
}

// ---------------------------------------------------------------- Acciones

#[test]
fn actions_delete_file_asks_first() {
    let _g = start();
    let state = sample();
    // the front never touches the disk: a path is all it knows of the file
    let file = std::path::PathBuf::from("/v/a.mp4");
    let ins = Inspection {
        file: Some(file.clone()),
        exists: true,
        file_height: 1080,
        setting: Quality::P720,
        own_setting: false,
        planned_height: 720,
        original: false,
    };
    let audio = AudioResult {
        outcome: AudioOutcome::SAVED,
        file: Some(file.with_extension("m4a")),
        codec: "aac".into(),
        encoder: "copy".into(),
        tried: 1,
    };
    let (reply, sound) = (wire::inspection(&ins), wire::audio(&audio));
    let (remote, calls) = back(&state, move |op, _| match op {
        Op::Inspect => Some(reply.clone()),
        Op::ExtractAudio => Some(sound.clone()),
        _ => None,
    });
    let done = id_of(&remote, "tt:3");
    let closed = Rc::new(Cell::new(false));
    let c = closed.clone();
    let a =
        Actions::new(&remote, done, Rc::new(move || c.set(true)), Rc::new(|_| {})).expect("Acciones").expect("listed");
    a.ui.window().set_size(slint::LogicalSize::new(614.0, 700.0));
    a.open();
    settle();
    assert_eq!(wire::read_job_ref(&last(&calls, Op::Inspect)), Some(done));

    a.ui.invoke_extract();
    settle();
    assert_eq!(wire::read_job_ref(&last(&calls, Op::ExtractAudio)), Some(done));

    a.ui.invoke_delete_file();
    settle();
    assert!(a.ui.state().get_sheet_open() && !a.ui.state().get_yes_default(), "deleting a file: No by default");
    press(a.ui.window(), Key::Return);
    assert!(!a.ui.state().get_sheet_open());
    assert!(!ops(&calls).contains(&Op::DeleteFiles));
    assert!(!closed.get(), "Enter on the sheet answers it, the window stays");
    press(a.ui.window(), Key::Escape);
    assert!(closed.get(), "Esc closes Acciones");
    actions::forget();
}

// ---------------------------------------------------------------- the back answering an error

/// An error reply is never read as an answer: nothing is said that the back didn't say, and what waited for it can
/// be pressed again.
#[test]
fn pictures_are_asked_while_shown() {
    let _g = start();
    let tile = instatray_icon::render(64, instatray_icon::Palette::IDLE, instatray_icon::Mark::Bare, None);
    let png = instatray_icon::cover_png(&tile, replies::THUMB_W, replies::THUMB_H).unwrap();
    let answer = move |op: Op, _: &Obj| (op == Op::Thumbnail).then(|| wire::thumbnail(Some(&png)));
    let answer = Arc::new(answer);
    let a = answer.clone();
    let (d, remote, calls) = downloads_with(&sample(), move |op, req| a(op, req));
    settle();
    let asked = |calls: &Calls| calls.lock().unwrap().iter().filter(|(op, _)| *op == Op::Thumbnail).count();
    let done = id_of(&remote, "tt:3");
    assert_eq!(asked(&calls), 1, "only the finished row with a file");
    assert_eq!(wire::read_job_ref(&last(&calls, Op::Thumbnail)), Some(done));
    let with_picture = |d: &Downloads| {
        let rows = d.ui.get_rows();
        (0..rows.row_count()).filter(|&i| rows.row_data(i).is_some_and(|r| r.has_picture)).collect::<Vec<_>>()
    };
    assert_eq!(with_picture(&d), [2]);
    assert_eq!(d.ui.get_pictures(), Pictures::On);
    d.reload();
    settle();
    assert_eq!(asked(&calls), 1, "kept: not asked again");
    // hidden: the pictures go, nothing is asked
    d.hide();
    settle();
    assert_eq!(with_picture(&d), [0usize; 0]);
    assert_eq!(asked(&calls), 1);
    downloads::forget();
    // Miniaturas off: the tile alone, nothing asked
    let off = fixture_state(&Request::default(), &Fixture { thumbnails: Thumbnails::Off, ..Fixture::default() });
    let (d, _, calls) = downloads_with(&off, move |op, req| answer(op, req));
    settle();
    assert_eq!((d.ui.get_pictures(), asked(&calls)), (Pictures::Off, 0));
    assert_eq!(with_picture(&d), [0usize; 0]);
    downloads::forget();
}

#[test]
fn errors_are_not_answers() {
    let _g = start();
    let error = |_: Op, _: &Obj| Some(wire::error("unknown op"));
    let (d, _, _) = downloads_with(&sample(), error);
    d.ui.invoke_download();
    settle();
    assert!(!d.ui.get_link_sheet_open(), "not asked for a link: the back didn't say nothing was copied");
    d.ui.invoke_ask_link();
    d.ui.set_link_text("https://youtu.be/a".into());
    d.ui.invoke_link_answered(true);
    settle();
    assert!(!d.ui.get_link_sheet_open(), "closed, not \"no compatible video\"");
    downloads::forget();

    let state = fixture_state(&Request::default(), &Fixture { jobs: false, ..Fixture::default() });
    let (remote, _) = back(&state, error);
    let s = Settings::new(&remote, vec![Site::YOUTUBE], Rc::new(|| {})).expect("Ajustes");
    s.open();
    settle();
    assert_eq!(s.ui.get_tools_text(), "Revisando…", "not \"Todo instalado\"");
    assert_eq!(s.ui.get_cookies_summary(), "Buscando cookies…", "not \"ninguna\"");
    s.ui.invoke_clean();
    settle();
    assert!(s.ui.get_clean_enabled() && !s.ui.state().get_sheet_open(), "Limpiar can be pressed again");
    settings::forget();

    let there = Inspection {
        file: Some("/v/a.mp4".into()),
        exists: true,
        file_height: 1080,
        setting: Quality::P720,
        own_setting: false,
        planned_height: 720,
        original: false,
    };
    let reply = wire::inspection(&there);
    let (remote, calls) = back(&sample(), move |op, _| match op {
        Op::Inspect => Some(reply.clone()),
        _ => Some(wire::error("unknown op")),
    });
    let a = Actions::new(&remote, id_of(&remote, "tt:3"), Rc::new(|| {}), Rc::new(|_| {}))
        .expect("Acciones")
        .expect("listed");
    a.open();
    settle();
    assert!(a.ui.get_can_extract());
    a.ui.invoke_extract();
    settle();
    assert!(ops(&calls).contains(&Op::ExtractAudio));
    assert!(a.ui.get_can_extract(), "Extraer can be pressed again");
    actions::forget();
}

#[test]
fn actions_say_what_went_wrong_and_fix_it() {
    let _g = start();
    let (remote, calls) = back(&sample(), |op, _| (op == Op::Inspect).then(wire::end));
    let asked = Rc::new(RefCell::new(Vec::new()));
    let a2 = asked.clone();
    let settings: Rc<dyn Fn(Option<SettingsTab>)> = Rc::new(move |tab| a2.borrow_mut().push(tab));
    let login = id_of(&remote, "ig:5");
    let a = Actions::new(&remote, login, Rc::new(|| {}), settings).expect("Acciones").expect("listed");
    a.open();
    settle();
    assert!(a.ui.get_has_problem());
    assert!(a.ui.get_problem_help().starts_with("Abre Instagram en tu navegador"), "the steps, not only the reason");
    click(&a.ui, "Ver cookies");
    assert_eq!(*asked.borrow(), [Some(SettingsTab::Cookies)], "a session the site wants: Ajustes → Cookies");

    // any other failure: Reintentar, here
    assert!(a.set_job(id_of(&remote, "ytdl:Generic:4")));
    settle();
    assert_eq!(a.ui.get_problem_action(), "Reintentar");
    a.ui.invoke_fix_problem();
    settle();
    assert_eq!(wire::read_job_ref(&last(&calls, Op::Retry)), Some(id_of(&remote, "ytdl:Generic:4")));

    // nothing wrong, no card
    assert!(a.set_job(id_of(&remote, "tt:3")));
    settle();
    assert!(!a.ui.get_has_problem());
    actions::forget();
}
