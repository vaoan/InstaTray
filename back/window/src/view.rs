//! What the downloads window shows for a row: its buttons, its grey status line, its bar; the chips' and footer's
//! labels and the search menus; the notice card's lines; Detalles' text and the row's menu.
//! Pure functions over the front's rows, tested headless.

use crate::{words, Bar, FooterItem, GlyphKind, MenuEntry, Tone};
use instatray_engine::{links, Site};
use instatray_shared::job::{
    Filter, JobState, Notice, NoticeKind, Row, Status, ALREADY_THERE, COOKIES_NEEDED, DISK_FULL, PIXIV_CONNECT,
    TOOL_MISSING, YOUTUBE_PART_MISSING,
};
use instatray_shared::lang::{self, key, t};
use instatray_shared::message::Message;
use instatray_shared::names;
use instatray_shared::query::Sort;
use instatray_shared::time;
use std::collections::HashSet;
use std::fmt::Write as _;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(non_camel_case_types, reason = "named like the back's enums (Status::DONE…)")]
pub enum Action {
    CANCEL,
    TOP,
    REMOVE,
    PLAY,
    REVEAL,
    OPEN_PAGE,
    RETRY,
    DELETE,
    DELETE_FILE,
    ACTIONS,
    /// Ajustes → Cookies: a failure the site's cookies would fix.
    COOKIES,
}

impl Action {
    /// Spanish key: what the rows' buttons, their menu and Acciones say.
    pub fn label(self) -> &'static str {
        match self {
            Action::CANCEL => key("Cancelar"),
            Action::TOP => key("Poner primero"),
            Action::REMOVE => key("Quitar"),
            Action::PLAY => key("Ver"),
            Action::REVEAL => reveal_label(cfg!(windows)),
            Action::OPEN_PAGE => key("Abrir página"),
            Action::RETRY => key("Reintentar"),
            Action::DELETE => key("Borrar de la lista"),
            Action::DELETE_FILE => key("Borrar archivo"),
            Action::ACTIONS => key("Acciones"),
            Action::COOKIES => key("Ver cookies"),
        }
    }

    pub fn text(self) -> String {
        t(self.label())
    }

    /// The button's icon (drawn by glyph.slint).
    pub fn glyph(self) -> GlyphKind {
        match self {
            Action::CANCEL | Action::REMOVE => GlyphKind::Cross,
            Action::TOP => GlyphKind::Up,
            Action::PLAY => GlyphKind::Play,
            Action::REVEAL => GlyphKind::Magnifier,
            Action::OPEN_PAGE => GlyphKind::Globe,
            Action::RETRY => GlyphKind::Retry,
            Action::DELETE | Action::DELETE_FILE => GlyphKind::Trash,
            Action::ACTIONS => GlyphKind::More,
            Action::COOKIES => GlyphKind::Gear,
        }
    }
}

/// "Mostrar en Finder" / "Mostrar en carpeta" ("Mostrar en el Explorador" was cut off in the button column).
fn reveal_label(windows: bool) -> &'static str {
    if windows {
        key("Mostrar en carpeta")
    } else {
        key("Mostrar en Finder")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(non_camel_case_types, reason = "named like the back's enums (Status::DONE…)")]
pub enum FooterAction {
    PAUSE,
    CANCEL_ALL,
    RETRY_ALL,
    DELETE_ALL_FAILED,
    REMOVE_ALL_DONE,
    DETAILS,
}

/// The chip's Spanish key.
pub fn filter_label(f: Filter) -> &'static str {
    match f {
        Filter::ALL => key("Todas"),
        Filter::DOWNLOADING => key("Descargando"),
        Filter::QUEUED => key("En cola"),
        Filter::DONE => key("Listas"),
        Filter::FAILED => key("Fallidas"),
    }
}

/// The sort menu's Spanish key.
pub fn sort_label(s: Sort) -> &'static str {
    match s {
        Sort::NEWEST => key("Descargadas hace poco"),
        Sort::OLDEST => key("Descargadas hace más"),
        Sort::PUBLISHED_NEWEST => key("Publicadas hace poco"),
        Sort::PUBLISHED_OLDEST => key("Publicadas hace más"),
        Sort::TITLE => key("Título (A–Z)"),
        Sort::SIZE => key("Más pesadas"),
    }
}

/// The blue button, or None for an empty slot.
pub fn primary(j: &Row) -> Option<Action> {
    match j.status {
        Status::DOWNLOADING => None,
        Status::QUEUED => Some(Action::TOP),
        Status::DONE if gone(j) => Some(Action::OPEN_PAGE),
        Status::DONE => Some(Action::PLAY),
        // the page wouldn't help: new cookies would, then Reintentar
        Status::FAILED if needs_cookies(j) => Some(Action::COOKIES),
        Status::FAILED | Status::CANCELLED => Some(Action::OPEN_PAGE),
    }
}

/// The plain button; every row has one, so the columns read as a complete grid.
pub fn secondary(j: &Row) -> Action {
    match j.status {
        Status::DOWNLOADING | Status::QUEUED => Action::OPEN_PAGE,
        Status::DONE if gone(j) => Action::RETRY, // like a failure
        Status::DONE => Action::REVEAL,
        Status::FAILED | Status::CANCELLED => Action::RETRY,
    }
}

/// The icon-only column, on every row: ✕ takes a job out of the queue; 🗑 on a finished one deletes its file first
/// (the row stays, as "gone"), and once there is no file takes it off the list (one button, two steps, each
/// confirmed).
pub fn dismiss(j: &Row) -> Action {
    match j.status {
        Status::DOWNLOADING => Action::CANCEL,
        Status::QUEUED => Action::REMOVE,
        _ if file_there(j) => Action::DELETE_FILE,
        _ => Action::DELETE,
    }
}

/// A download that ended without a file, or whose file is no longer where it was saved.
fn gone(j: &Row) -> bool {
    j.files.is_empty() || j.missing
}

/// A finished download whose file is still there: 🗑's first step ("Borrar archivo") and a row with a video picture
/// to ask the back for (Ajustes → Miniaturas).
pub fn file_there(j: &Row) -> bool {
    j.status == Status::DONE && !gone(j)
}

/// Failed because the site wants a session: new cookies, then a retry.
fn needs_cookies(j: &JobState) -> bool {
    j.status == Status::FAILED && j.message.template == COOKIES_NEEDED
}

/// How to get the cookies a `COOKIES_NEEDED` failure asks for; its arguments are that message's (the site, then
/// what the file's name must say).
const COOKIES_HOW: &str = key("Abre %s en tu navegador con tu sesión iniciada, exporta sus cookies a un archivo .txt (por ejemplo con la extensión «Get cookies.txt LOCALLY») y guárdalo en Descargas con «%s» en el nombre. Luego pulsa Reintentar.");

/// What fixes a problem: the button of Acciones' "Problema" card and of the alert over the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    /// Ajustes → Cookies.
    Cookies,
    /// Ajustes → General, where "Instalar o actualizar" is.
    Tools,
    Retry,
}

impl Fix {
    pub fn text(self) -> String {
        match self {
            Fix::Cookies => Action::COOKIES.text(),
            Fix::Tools => t("Abrir Ajustes"),
            Fix::Retry => Action::RETRY.text(),
        }
    }
}

/// What went wrong with a download and what to do about it: Acciones' "Problema" card, the row's tip, the alert.
#[derive(Debug, PartialEq)]
pub struct Problem {
    /// The reason, whole.
    pub what: String,
    /// What to do.
    pub help: String,
    /// The button that does it.
    pub fix: Fix,
    /// Only the user can fix it (a session, a tool, the disk…): the window says so over the list too. A passing
    /// failure (the network, the site) is only on its row.
    pub urgent: bool,
}

/// The problem of a failed row, or of a finished one whose file is gone; None for the others (a cancelled row
/// was the user's choice).
pub fn problem(j: &Row) -> Option<Problem> {
    let p = |what: String, help: String, fix, urgent| Some(Problem { what, help, fix, urgent });
    if j.status == Status::DONE && j.missing {
        let help = t("Se movió o se borró fuera de InstaTray. Reintentar lo baja otra vez.");
        return p(t("El video ya no está en la carpeta"), help, Fix::Retry, false);
    }
    if j.status != Status::FAILED {
        return None;
    }
    let what = if j.message.is_empty() { t("Falló") } else { j.message.text() };
    let template = j.message.template.as_str();
    match template {
        COOKIES_NEEDED => {
            let how = Message { template: COOKIES_HOW.into(), args: j.message.args.clone() };
            p(what, how.text(), Fix::Cookies, true)
        }
        TOOL_MISSING | YOUTUBE_PART_MISSING => {
            let help =
                t("Abre Ajustes y pulsa «Instalar o actualizar» (en Requisitos). Cuando termine, pulsa Reintentar.");
            p(what, help, Fix::Tools, true)
        }
        DISK_FULL => {
            let help =
                t("Libera espacio en el disco (borra lo que ya no quieras y vacía la Papelera) y pulsa Reintentar.");
            p(what, help, Fix::Retry, true)
        }
        PIXIV_CONNECT => {
            let help = t("Pulsa Reintentar: se abre la Terminal; sigue sus pasos para conectar tu cuenta de Pixiv (solo una vez).");
            p(what, help, Fix::Retry, true)
        }
        _ => {
            let help =
                t("Reintentar lo intenta de nuevo. Lo que dijo la herramienta está en Detalles, abajo a la derecha.");
            p(what, help, Fix::Retry, false)
        }
    }
}

/// The alert over the list: the newest urgent problem the user hasn't dismissed, said once for every download it
/// stopped (the same message).
#[derive(Debug, PartialEq)]
pub struct Alert {
    pub headline: String,
    pub help: String,
    pub fix: Fix,
    /// The downloads it is about (its ✕ dismisses them, "Reintentar" retries them all).
    pub rows: Vec<u64>,
}

/// `finished`: newest first; `dismissed`: rows whose alert was closed (a new failure brings it back).
pub fn alert(finished: &[&Row], dismissed: &HashSet<u64>) -> Option<Alert> {
    let urgent = |j: &&&Row| problem(j).is_some_and(|p| p.urgent);
    let first = finished.iter().filter(urgent).find(|j| !dismissed.contains(&j.id))?;
    let rows: Vec<u64> = finished
        .iter()
        .filter(urgent)
        .filter(|j| j.message == first.message && !dismissed.contains(&j.id))
        .map(|j| j.id)
        .collect();
    let p = problem(first)?;
    let headline = if rows.len() > 1 { lang::f("%s (%d descargas)", &[&p.what, &rows.len()]) } else { p.what };
    Some(Alert { headline, help: p.help, fix: p.fix, rows })
}

/// A menu entry (not a separator).
pub fn entry(label: &str, checked: bool) -> MenuEntry {
    MenuEntry { label: label.into(), checked, separator: false }
}

/// A pill menu of `values`, `current` checked: its text (the current one's label) and its entries.
pub fn choice<T: Copy + PartialEq>(values: &[T], current: T, label: impl Fn(T) -> String) -> (String, Vec<MenuEntry>) {
    let entries = values.iter().map(|v| entry(&label(*v), *v == current)).collect();
    (label(current), entries)
}

/// A menu's separator line.
fn separator() -> MenuEntry {
    MenuEntry { label: "".into(), checked: false, separator: true }
}

/// What the row's context menu's entries do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuCmd {
    Act(Action),
    CopyLink,
    Details,
    /// The line between groups: does nothing.
    Separator,
}

/// The row's context menu: its buttons' actions (and Abrir página, when no button has it), Acciones…, then copying
/// the link and Detalles.
pub fn row_menu(j: &Row) -> Vec<(MenuCmd, MenuEntry)> {
    let mut acts: Vec<Action> = [primary(j), Some(secondary(j)), Some(dismiss(j))].into_iter().flatten().collect();
    if !acts.contains(&Action::OPEN_PAGE) {
        acts.push(Action::OPEN_PAGE);
    }
    let mut menu: Vec<(MenuCmd, MenuEntry)> =
        acts.into_iter().map(|a| (MenuCmd::Act(a), entry(&a.text(), false))).collect();
    menu.extend([
        (MenuCmd::Act(Action::ACTIONS), entry(&t("Acciones…"), false)),
        (MenuCmd::Separator, separator()),
        (MenuCmd::CopyLink, entry(&t("Copiar enlace"), false)),
        (MenuCmd::Details, entry(&t("Detalles"), false)),
    ]);
    menu
}

/// Detalles: the link, the status (and its reason), the files, then the tool's output (`out`, "" for none yet).
pub fn details_text(j: &Row, now: i64, out: &str) -> String {
    let mut text = format!("{}\n{}", j.link.url, j.status_text(now));
    if !j.message.is_empty() {
        _ = write!(text, " — {}", j.message.text());
    }
    if !j.files.is_empty() {
        _ = write!(text, "\n{}", lang::f("Archivo: %s", &[&j.files.join(", ")]));
    }
    let out =
        if out.is_empty() { t("(sin salida todavía, o de una sesión anterior)") } else { words::output_text(out) };
    _ = write!(text, "\n\n{out}");
    text
}

/// The most of a sheet's subject (a file name, a title) it shows.
const SUBJECT_CHARS: usize = 200;

/// A sheet's texts: the bold question, what it is about (a file name, a title: "" for none), the grey line under.
pub fn question(headline: String, subject: &str, detail: String) -> crate::Question {
    crate::Question {
        headline: headline.into(),
        subject: names::shorten(subject, SUBJECT_CHARS).into(),
        detail: detail.into(),
    }
}

/// The name of a job's (first) file, "" without one.
fn file_name(j: &Row) -> String {
    j.files.first().map_or_else(String::new, |f| names::file_name(std::path::Path::new(f)))
}

/// "Delete the file for good?" naming it; asked with No by default.
pub fn delete_file_question(j: &Row) -> crate::Question {
    question(
        t("¿Borrar el archivo para siempre?"),
        &file_name(j),
        t("No va a la Papelera. La descarga se queda en la lista."),
    )
}

/// "Take it off the list?" naming the download (or how many); the files stay.
pub fn remove_question(jobs: &[&Row]) -> crate::Question {
    if jobs.len() == 1 {
        question(t("¿Quitar de la lista de descargas?"), &title(jobs[0]), String::new())
    } else {
        question(lang::f("¿Quitar %d descargas de la lista?", &[&jobs.len()]), "", String::new())
    }
}

/// The place `delta` steps from `at` among `len` (chips, tabs): around past either end with `wrap`, else stopping
/// at the ends.
pub fn step(at: usize, delta: i32, len: usize, wrap: bool) -> usize {
    let (at, len) = (at as i64, len.max(1) as i64);
    let to = at + i64::from(delta);
    (if wrap { to.rem_euclid(len) } else { to.clamp(0, len - 1) }) as usize
}

/// ← / → on the chips: the filter `delta` chips away, stopping at the ends.
pub fn chip_step(now: Filter, delta: i32) -> Filter {
    let at = Filter::VALUES.iter().position(|f| *f == now).unwrap_or(0);
    Filter::VALUES[step(at, delta, Filter::VALUES.len(), false)]
}

/// Rows the Delete key may take out of the list: everything but the download in progress.
pub fn removable_by_key(j: &Row) -> bool {
    j.status != Status::DOWNLOADING
}

pub fn title(j: &Row) -> String {
    if j.title.trim().is_empty() {
        j.link.url.clone()
    } else {
        j.title.clone()
    }
}

/// The grey line, after its mark (✓ done, ✕ failed: drawn, not every system font has them). `queue_position`:
/// 1-based place among waiting jobs (QUEUED only); `tools_busy`: the queue is on hold while the download tools are
/// being installed or replaced.
pub fn subtitle(j: &Row, queue_position: usize, now: i64, tools_busy: bool) -> (GlyphKind, String) {
    let site = names::label(&j.link);
    let state = match j.status {
        Status::DOWNLOADING => j.progress_line(!lang::is_english()),
        Status::QUEUED if j.not_before > now => lang::f("reintento en %d s", &[&((j.not_before - now) / 1000).max(1)]),
        Status::QUEUED if tools_busy => t("actualizando herramientas…"),
        Status::QUEUED => lang::f("en cola (%s)", &[&words::ordinal(queue_position as i64)]),
        Status::DONE if j.missing => {
            return (GlyphKind::Cross, format!("{} · {}", t("El video ya no está en la carpeta"), ago(j.created, now)));
        }
        Status::DONE => {
            let done = if j.message.is(ALREADY_THERE) { t(ALREADY_THERE) } else { t("Listo") };
            let size = if j.bytes >= 0 { format!(" · {}", names::bytes(j.bytes as f64)) } else { String::new() };
            return (GlyphKind::Check, format!("{done} · {}{size}{}", ago(j.created, now), posted_by(j)));
        }
        // worded now, in the current language (a reason saved as words by an older version: if a whole entry)
        Status::FAILED => {
            return (GlyphKind::Cross, if j.message.is_empty() { t("Falló") } else { j.message.text() });
        }
        Status::CANCELLED => return (GlyphKind::None, t("Cancelado")),
    };
    (GlyphKind::None, format!("{site} · {state}"))
}

/// " · publicado 20/12/2026 por horse dentist", " · por …", " · publicado …" or "".
fn posted_by(j: &Row) -> String {
    match (j.has_published(), j.has_author()) {
        (true, true) => format!(" · {}", lang::f("publicado %s por %s", &[&published_date(&j.published), &j.author])),
        (true, false) => format!(" · {}", lang::f("publicado %s", &[&published_date(&j.published)])),
        (false, true) => format!(" · {}", lang::f("por %s", &[&j.author])),
        (false, false) => String::new(),
    }
}

/// "20261220" -> "20/12/2026" (English: "Dec 20, 2026"); anything else as it is.
fn published_date(yyyymmdd: &str) -> String {
    let fmt = if lang::is_english() { "%b %-d, %Y" } else { "%d/%m/%Y" };
    time::format_day(yyyymmdd, fmt).unwrap_or_else(|| yyyymmdd.to_string())
}

fn ago(then: i64, now: i64) -> String {
    let min = (now - then) / 60_000;
    if min < 1 {
        return t("ahora");
    }
    if min < 60 {
        return lang::f("hace %d min", &[&min]);
    }
    if min < 24 * 60 {
        return lang::f("hace %d h", &[&(min / 60)]);
    }
    if min < 48 * 60 {
        return t("ayer");
    }
    time::format_local(then, if lang::is_english() { "%b %-d" } else { "%d/%m" })
}

/// Downloading rows always show a bar; before the tool reports a percentage it sweeps back and forth.
pub fn bar_mode(j: &Row) -> Bar {
    match (j.status, j.percent >= 0) {
        (Status::DOWNLOADING, true) => Bar::Determinate,
        (Status::DOWNLOADING, false) => Bar::Indeterminate,
        _ => Bar::None,
    }
}

/// How full a downloading row's bar is, 0..1 (0 before the first percentage).
pub fn fraction(j: &Row) -> f32 {
    j.percent.clamp(0, 100) as f32 / 100.0
}

pub fn tone(j: &Row) -> Tone {
    match j.status {
        Status::DONE if j.missing => Tone::Bad,
        Status::DONE => Tone::Ok,
        Status::FAILED => Tone::Bad,
        _ => Tone::Normal,
    }
}

pub fn footer(f: Filter) -> Vec<FooterAction> {
    use FooterAction::{CANCEL_ALL, DELETE_ALL_FAILED, DETAILS, PAUSE, REMOVE_ALL_DONE, RETRY_ALL};
    match f {
        Filter::ALL => vec![PAUSE, DETAILS],
        Filter::DOWNLOADING | Filter::QUEUED => vec![PAUSE, CANCEL_ALL, DETAILS],
        Filter::FAILED => vec![RETRY_ALL, DELETE_ALL_FAILED, DETAILS],
        Filter::DONE => vec![REMOVE_ALL_DONE, DETAILS],
    }
}

/// A footer action's label and mark (drawn: ▶ ⏸ ✕ ↻ 🗑 ▸ ▾ aren't in every system font): before the label, or
/// after it for Detalles' ▸ / ▾.
pub fn footer_item(a: FooterAction, paused: bool, details_open: bool) -> FooterItem {
    let (mark, label) = match a {
        FooterAction::PAUSE if paused => (GlyphKind::Play, t("Reanudar")),
        FooterAction::PAUSE => (GlyphKind::Pause, t("Pausar")),
        FooterAction::CANCEL_ALL => (GlyphKind::Cross, t("Cancelar todas")),
        FooterAction::RETRY_ALL => (GlyphKind::Retry, t("Reintentar todas")),
        FooterAction::DELETE_ALL_FAILED => (GlyphKind::Trash, t("Borrar todas")),
        FooterAction::REMOVE_ALL_DONE => (GlyphKind::Trash, t("Quitar todas de la lista")),
        FooterAction::DETAILS => {
            let chevron = if details_open { GlyphKind::Chevron } else { GlyphKind::ChevronRight };
            return FooterItem { label: t("Detalles").into(), mark: chevron, mark_after: true };
        }
    };
    FooterItem { label: label.into(), mark, mark_after: false }
}

/// The footer's line next to the watch switch.
pub fn watch_text(watching: bool) -> String {
    if watching {
        t("Vigilando portapapeles")
    } else {
        t("Portapapeles en pausa")
    }
}

/// What an empty list says (`narrowed`: a search or a menu leaves rows out); with the watcher off, copying does
/// nothing, so the text points at pasting.
pub fn empty_text(f: Filter, watching: bool, narrowed: bool) -> String {
    if narrowed {
        return t("Nada coincide con la búsqueda.");
    }
    match f {
        Filter::ALL if watching => t("Copia el enlace de un video y aparecerá aquí."),
        Filter::ALL => t("Pega el enlace de un video para descargarlo."),
        Filter::DOWNLOADING => t("No se está descargando nada."),
        Filter::QUEUED => t("No hay nada en cola."),
        Filter::DONE => t("Todavía no hay descargas listas."),
        Filter::FAILED => t("No hay descargas fallidas."),
    }
}

/// 1-based place of a row among the jobs waiting in the queue (0 when it isn't waiting).
pub fn queue_position(queue: &[&Row], id: u64) -> usize {
    let mut n = 0;
    for q in queue {
        if q.status == Status::QUEUED {
            n += 1;
        }
        if q.id == id {
            return n;
        }
    }
    0
}

// ---------------------------------------------------------------- the search's menus

/// A menu of what the back counted (most first) after "all" (`all`, labelled `all_label`); the chosen value stays
/// even at 0. (values in the menu's order, its entries, the chosen one's label)
fn count_menu<T: PartialEq + Clone>(
    all: &T,
    all_label: &str,
    chosen: &T,
    found: &[(T, usize)],
    name: impl Fn(&T) -> String,
) -> (Vec<T>, Vec<MenuEntry>, String) {
    let mut values = vec![all.clone()];
    values.extend(found.iter().map(|(v, _)| v.clone()));
    if !values.contains(chosen) {
        values.push(chosen.clone());
    }
    let label = |v: &T| {
        if v == all {
            all_label.to_string()
        } else {
            let n = found.iter().find(|(x, _)| x == v).map_or(0, |(_, n)| *n);
            format!("{} ({n})", name(v))
        }
    };
    let entries = values.iter().map(|v| entry(&label(v), v == chosen)).collect();
    let text = label(chosen);
    (values, entries, text)
}

/// The site menu: "Todos los sitios", then the sites the back counted.
pub fn site_menu(chosen: Option<Site>, found: &[(Site, usize)]) -> (Vec<Option<Site>>, Vec<MenuEntry>, String) {
    let found: Vec<(Option<Site>, usize)> = found.iter().map(|(s, n)| (Some(*s), *n)).collect();
    count_menu(&None, &t("Todos los sitios"), &chosen, &found, |s| s.map_or_else(String::new, names::display))
}

/// The author menu: "Todos los autores", then the authors the back counted.
pub fn author_menu(chosen: &str, found: &[(String, usize)]) -> (Vec<String>, Vec<MenuEntry>, String) {
    count_menu(&String::new(), &t("Todos los autores"), &chosen.to_string(), found, Clone::clone)
}

// ---------------------------------------------------------------- the notice card

/// The card's bold line.
pub fn headline(n: &Notice) -> String {
    let many = n.links.len() > 1;
    match n.kind {
        NoticeKind::ALREADY_DONE if many => lang::f("%d enlaces ya descargados", &[&n.links.len()]),
        NoticeKind::ALREADY_DONE => t("Ya lo habías descargado"),
        NoticeKind::COPIED_BEFORE if many => lang::f("%d enlaces copiados antes de abrir InstaTray", &[&n.links.len()]),
        NoticeKind::COPIED_BEFORE => t("Copiado antes de abrir InstaTray"),
    }
}

/// The card's button.
pub fn notice_action(kind: NoticeKind) -> String {
    match kind {
        NoticeKind::ALREADY_DONE => t("Bajar de nuevo"),
        NoticeKind::COPIED_BEFORE => t("Descargar"),
    }
}

/// The card's grey line: "Site · title" when the earlier download's title is known (`title_of`: key → title), else
/// "Site · id"; with several links, their sites.
pub fn detail(n: &Notice, title_of: impl Fn(&str) -> Option<String>) -> String {
    if n.links.len() > 1 {
        let mut sites: Vec<String> = Vec::new();
        for l in &n.links {
            let s = names::label(l);
            if !sites.contains(&s) {
                sites.push(s);
            }
        }
        return sites.join(", ");
    }
    let l = &n.links[0];
    let shown = title_of(&l.key).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| links::short_key(&l.key));
    format!("{} · {shown}", names::label(l))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LANG;
    use instatray_engine::Link;
    use instatray_shared::job::JobState; // lang is process-wide: every test that switches it takes this one lock
    use instatray_shared::message::Message;
    const NOW: i64 = 1_800_000_000_000;

    fn job(status: Status) -> Row {
        let link =
            Link::new(Site::YOUTUBE, format!("yt:{}", status.name()), format!("https://youtu.be/{}", status.name()));
        Row { id: 0, link, created: NOW, state: JobState { status, ..JobState::default() } }
    }

    fn acts(j: &Row) -> String {
        format!("{:?}/{:?}/{:?}", primary(j), secondary(j), dismiss(j))
    }

    #[test]
    fn problems_say_what_to_do() {
        let _l = LANG.lock().unwrap();
        crate::look::set_english(false);
        assert_eq!(problem(&job(Status::DONE)), None);
        assert_eq!(problem(&job(Status::CANCELLED)), None, "the user's own choice");
        let mut login = job(Status::FAILED);
        login.message = Message::new(COOKIES_NEEDED).nested(Message::new("YouTube")).nested(Message::new("YouTube"));
        let p = problem(&login).unwrap();
        assert_eq!(p.what, "YouTube pide sesión: exporta cookies nuevas de YouTube a Descargas");
        assert!(p.help.starts_with("Abre YouTube en tu navegador"), "{}", p.help);
        assert!(p.help.contains("«YouTube» en el nombre"), "{}", p.help);
        assert_eq!((p.fix, p.urgent), (Fix::Cookies, true));
        let mut other = job(Status::FAILED);
        other.message = Message::new("HTTP Error 500");
        let p = problem(&other).unwrap();
        assert_eq!((p.what.as_str(), p.fix, p.urgent), ("HTTP Error 500", Fix::Retry, false), "a passing failure");
        let mut tool = job(Status::FAILED);
        tool.message = Message::new(TOOL_MISSING).arg("ffmpeg");
        let p = problem(&tool).unwrap();
        assert_eq!((p.fix, p.urgent), (Fix::Tools, true));
        assert!(p.help.contains("Instalar o actualizar"));
        for urgent in [DISK_FULL, PIXIV_CONNECT, YOUTUBE_PART_MISSING] {
            tool.message = Message::new(urgent);
            assert!(problem(&tool).unwrap().urgent, "{urgent}");
        }
        assert_eq!(problem(&job(Status::FAILED)).unwrap().what, "Falló");
        let mut gone = job(Status::DONE);
        gone.missing = true;
        assert_eq!(problem(&gone).unwrap().fix, Fix::Retry);
        crate::look::set_english(true);
        assert!(problem(&login).unwrap().help.starts_with("Open YouTube in your browser"));
        crate::look::set_english(false);
    }

    #[test]
    fn the_alert_says_the_newest_urgent_problem_once() {
        let _l = LANG.lock().unwrap();
        crate::look::set_english(false);
        let failed = |id, m: Message| {
            let mut j = job(Status::FAILED);
            j.id = id;
            j.message = m;
            j
        };
        let login = || Message::new(COOKIES_NEEDED).nested(Message::new("YouTube")).nested(Message::new("YouTube"));
        let rows = [
            failed(1, Message::new("HTTP Error 500")),
            failed(2, login()),
            failed(3, Message::new(DISK_FULL)),
            failed(4, login()),
        ];
        let refs: Vec<&Row> = rows.iter().collect();
        let none = HashSet::new();
        let a = alert(&refs, &none).unwrap();
        assert_eq!(a.rows, [2, 4], "the newest urgent one, with every row it stopped");
        assert_eq!(a.headline, "YouTube pide sesión: exporta cookies nuevas de YouTube a Descargas (2 descargas)");
        assert_eq!(a.fix, Fix::Cookies);
        let a = alert(&refs, &HashSet::from([2, 4])).unwrap();
        assert_eq!((a.rows, a.fix), (vec![3], Fix::Retry), "dismissed: the next one");
        assert_eq!(a.headline, "El disco está lleno: libera espacio y reintenta");
        assert_eq!(alert(&refs, &HashSet::from([2, 3, 4])), None, "a passing failure gets no alert");
    }

    #[test]
    fn buttons_per_status() {
        let mut done = job(Status::DONE);
        done.files = vec!["/v/a.mp4".into()];
        assert_eq!(acts(&job(Status::DOWNLOADING)), "None/OPEN_PAGE/CANCEL");
        assert_eq!(acts(&job(Status::QUEUED)), "Some(TOP)/OPEN_PAGE/REMOVE");
        assert_eq!(acts(&done), "Some(PLAY)/REVEAL/DELETE_FILE");
        assert_eq!(acts(&job(Status::FAILED)), "Some(OPEN_PAGE)/RETRY/DELETE");
        assert_eq!(acts(&job(Status::CANCELLED)), "Some(OPEN_PAGE)/RETRY/DELETE");
        // a session the site wants: new cookies would fix it, the page wouldn't
        let mut login = job(Status::FAILED);
        login.message = Message::new(COOKIES_NEEDED).arg("YouTube").arg("YouTube");
        assert_eq!(acts(&login), "Some(COOKIES)/RETRY/DELETE");
        login.status = Status::CANCELLED;
        assert_eq!(acts(&login), "Some(OPEN_PAGE)/RETRY/DELETE", "cancelled by hand: nothing to fix");
        assert_eq!(acts(&job(Status::DONE)), "Some(OPEN_PAGE)/RETRY/DELETE", "done without files offers the page");
        // every row fills the plain and the icon column (only the downloading row lends the blue one to its bar)
        for st in Status::VALUES {
            assert_eq!(primary(&job(st)).is_some(), st != Status::DOWNLOADING, "{st:?}");
        }
        assert!(!removable_by_key(&job(Status::DOWNLOADING)));
        assert!(removable_by_key(&done) && removable_by_key(&job(Status::QUEUED)));
        assert!(Filter::FAILED.matches(Status::CANCELLED));

        // a finished download whose file is gone looks like a failure, with Reintentar
        let mut gone = job(Status::DONE);
        gone.files = vec!["/v/gone.mp4".into()];
        gone.missing = true;
        assert_eq!(primary(&gone), Some(Action::OPEN_PAGE));
        assert_eq!(secondary(&gone), Action::RETRY);
        assert_eq!(tone(&gone), Tone::Bad);
        // 🗑: first the file (the row stays, gone), then the row
        assert_eq!(dismiss(&done), Action::DELETE_FILE);
        assert_eq!(dismiss(&gone), Action::DELETE);
        assert!(!file_there(&gone));
        gone.missing = false;
        assert!(file_there(&gone));
        assert!(!file_there(&job(Status::DONE)) && !file_there(&job(Status::FAILED)));
        assert_eq!((primary(&gone), secondary(&gone), tone(&gone)), (Some(Action::PLAY), Action::REVEAL, Tone::Ok));
    }

    #[test]
    fn texts() {
        let _l = LANG.lock().unwrap();
        crate::look::set_english(false);
        let mut done = job(Status::DONE);
        assert_eq!(title(&done), "https://youtu.be/DONE");
        done.title = "Pan casero".into();
        assert_eq!(title(&done), "Pan casero");

        let mut dl = job(Status::DOWNLOADING);
        dl.percent = 45;
        dl.speed = "2.1 MB/s".into();
        dl.eta = "0:12".into();
        assert_eq!(subtitle(&dl, 0, NOW, false).1, "YouTube · 45 % · 2.1 MB/s · quedan 0:12");
        assert_eq!(subtitle(&job(Status::DOWNLOADING), 0, NOW, false).1, "YouTube · preparando…");
        let mut q = job(Status::QUEUED);
        assert_eq!(subtitle(&q, 2, NOW, false).1, "YouTube · en cola (2.º)");
        q.not_before = NOW + 12_000;
        assert_eq!(subtitle(&q, 2, NOW, false).1, "YouTube · reintento en 12 s");
        assert_eq!(subtitle(&q, 2, NOW, true).1, "YouTube · reintento en 12 s", "the retry wins over tools busy");
        assert_eq!(subtitle(&job(Status::QUEUED), 1, NOW, true).1, "YouTube · actualizando herramientas…");
        assert_eq!(subtitle(&job(Status::DOWNLOADING), 0, NOW, true).1, "YouTube · preparando…");

        let mut d = job(Status::DONE);
        d.created = NOW - 5 * 60_000;
        d.bytes = 12_582_912;
        assert_eq!(subtitle(&d, 0, NOW, false), (GlyphKind::Check, "Listo · hace 5 min · 12.0 MB".to_string()));
        d.bytes = -1;
        assert_eq!(subtitle(&d, 0, NOW, false).1, "Listo · hace 5 min");
        d.message = ALREADY_THERE.into();
        assert_eq!(subtitle(&d, 0, NOW, false).1, "Ya estaba en la carpeta · hace 5 min");
        d.message = Message::default();
        d.created = NOW - 20_000;
        assert_eq!(subtitle(&d, 0, NOW, false).1, "Listo · ahora");
        d.created = NOW - 3 * 3_600_000;
        assert_eq!(subtitle(&d, 0, NOW, false).1, "Listo · hace 3 h");
        d.published = "20261220".into();
        d.author = "horse dentist".into();
        assert_eq!(posted_by(&d), " · publicado 20/12/2026 por horse dentist");
        d.author = "-".into();
        assert_eq!(posted_by(&d), " · publicado 20/12/2026");
        d.published = "-".into();
        assert_eq!(posted_by(&d), "");

        let mut f = job(Status::FAILED);
        assert_eq!(subtitle(&f, 0, NOW, false), (GlyphKind::Cross, "Falló".to_string()));
        f.message = "No deja bajar este video fuera de su página".into();
        assert_eq!(subtitle(&f, 0, NOW, false).1, "No deja bajar este video fuera de su página");
        // a message with arguments is worded at display time, in the language of the moment
        f.message =
            Message::new("%s (tras %d reintentos)").nested(Message::new("No existe, se borró o es privado")).arg(2);
        assert_eq!(subtitle(&f, 0, NOW, false).1, "No existe, se borró o es privado (tras 2 reintentos)");
        crate::look::set_english(true);
        assert_eq!(subtitle(&f, 0, NOW, false).1, "It doesn't exist, was deleted or is private (after 2 retries)");
        crate::look::set_english(false);
        assert_eq!(subtitle(&job(Status::CANCELLED), 0, NOW, false).1, "Cancelado");
        let mut gone = job(Status::DONE);
        gone.missing = true;
        assert_eq!(subtitle(&gone, 0, NOW, false).0, GlyphKind::Cross);
        assert!(subtitle(&gone, 0, NOW, false).1.starts_with("El video ya no está"));

        let tones: Vec<Tone> = [Status::QUEUED, Status::DOWNLOADING, Status::DONE, Status::FAILED, Status::CANCELLED]
            .iter()
            .map(|s| tone(&job(*s)))
            .collect();
        assert_eq!(tones, [Tone::Normal, Tone::Normal, Tone::Ok, Tone::Bad, Tone::Normal]);

        // notices about links the watcher did not download
        let la = Link::new(Site::X, "x:1".into(), "https://x.com/a/status/1".into());
        let lb = Link::new(Site::X, "x:2".into(), "https://x.com/b/status/2".into());
        let done1 = Notice { kind: NoticeKind::ALREADY_DONE, links: vec![la.clone()] };
        let done2 = Notice { kind: NoticeKind::ALREADY_DONE, links: vec![la.clone(), lb.clone()] };
        let before1 = Notice { kind: NoticeKind::COPIED_BEFORE, links: vec![la.clone()] };
        let before2 = Notice { kind: NoticeKind::COPIED_BEFORE, links: vec![la.clone(), lb] };
        assert_eq!(notice_action(done1.kind), "Bajar de nuevo");
        assert_eq!(headline(&done1), "Ya lo habías descargado");
        assert_eq!(headline(&before1), "Copiado antes de abrir InstaTray");
        assert_eq!(headline(&done2), "2 enlaces ya descargados");
        assert_eq!(headline(&before2), "2 enlaces copiados antes de abrir InstaTray");
        assert_eq!(detail(&done1, |_| Some("Mi video".into())), "X · Mi video");
        assert_eq!(detail(&done1, |_| None), "X · 1");
        assert_eq!(detail(&done2, |_| Some("t".into())), "X");
        assert_eq!(notice_action(before1.kind), "Descargar");

        // English: labels, ordinal, relative time, dates
        crate::look::set_english(true);
        assert_eq!(Action::TOP.text(), "Move to top");
        assert_eq!(t(filter_label(Filter::FAILED)), "Failed");
        assert!(subtitle(&job(Status::QUEUED), 2, NOW, false).1.ends_with("queued (2nd)"));
        let mut d_en = job(Status::DONE);
        d_en.created = NOW - 5 * 60_000;
        assert!(subtitle(&d_en, 0, NOW, false).1.contains("Done · 5 min ago"));
        assert_eq!(subtitle(&job(Status::QUEUED), 1, NOW, true).1, "YouTube · updating tools…");
        assert_eq!(headline(&done1), "You already downloaded it");
        assert_eq!(notice_action(done1.kind), "Download again");
        assert_eq!(published_date("20261220"), "Dec 20, 2026");
        assert_eq!(t(sort_label(Sort::NEWEST)), "Downloaded recently");
        crate::look::set_english(false);
        assert_eq!(Action::TOP.text(), "Poner primero");
        assert_eq!(published_date("x"), "x");
    }

    #[test]
    fn footer_texts() {
        use FooterAction::{CANCEL_ALL, DELETE_ALL_FAILED, DETAILS, PAUSE, REMOVE_ALL_DONE, RETRY_ALL};
        let _l = LANG.lock().unwrap();
        crate::look::set_english(false);
        assert_eq!(footer(Filter::ALL), [PAUSE, DETAILS]);
        assert_eq!(footer(Filter::DOWNLOADING), [PAUSE, CANCEL_ALL, DETAILS]);
        assert_eq!(footer(Filter::QUEUED), [PAUSE, CANCEL_ALL, DETAILS]);
        assert_eq!(footer(Filter::FAILED), [RETRY_ALL, DELETE_ALL_FAILED, DETAILS]);
        assert_eq!(footer(Filter::DONE), [REMOVE_ALL_DONE, DETAILS]);
        assert_eq!(empty_text(Filter::ALL, true, false), "Copia el enlace de un video y aparecerá aquí.");
        assert_eq!(empty_text(Filter::ALL, false, false), "Pega el enlace de un video para descargarlo.");
        assert_eq!(Action::COOKIES.text(), "Ver cookies");
        assert_eq!(empty_text(Filter::FAILED, true, false), "No hay descargas fallidas.");
        assert_eq!(empty_text(Filter::FAILED, true, true), "Nada coincide con la búsqueda.", "a search says so");
        assert_eq!(
            (watch_text(true), watch_text(false)),
            ("Vigilando portapapeles".into(), "Portapapeles en pausa".into())
        );
        let resume = footer_item(PAUSE, true, false);
        assert_eq!((resume.label.as_str(), resume.mark, resume.mark_after), ("Reanudar", GlyphKind::Play, false));
        assert_eq!(footer_item(PAUSE, false, false).mark, GlyphKind::Pause);
        // Detalles' ▸ / ▾ after its label
        crate::look::set_english(true);
        let details = footer_item(DETAILS, false, false);
        assert_eq!(
            (details.label.as_str(), details.mark, details.mark_after),
            ("Details", GlyphKind::ChevronRight, true)
        );
        assert_eq!(footer_item(DETAILS, false, true).mark, GlyphKind::Chevron);
        crate::look::set_english(false);
    }

    #[test]
    fn dates() {
        let _l = LANG.lock().unwrap();
        crate::look::set_english(false);
        assert_eq!(published_date("20261220"), "20/12/2026");
        assert_eq!(published_date("20260305"), "05/03/2026");
        assert_eq!((published_date(""), published_date("-")), (String::new(), "-".to_string()));
        // older than two days: the local date (NOW - 10 days is 5 Jan around the world, UTC-8 to UTC+15)
        assert_eq!(ago(NOW - 10 * 24 * 3_600_000, NOW), "05/01");
        crate::look::set_english(true);
        assert_eq!(published_date("20260305"), "Mar 5, 2026");
        assert_eq!(ago(NOW - 10 * 24 * 3_600_000, NOW), "Jan 5");
        assert_eq!(ago(NOW - 30 * 3_600_000, NOW), "yesterday");
        crate::look::set_english(false);
    }

    #[test]
    fn bars() {
        let mut known = job(Status::DOWNLOADING);
        known.percent = 10;
        assert_eq!(bar_mode(&known), Bar::Determinate);
        assert_eq!(bar_mode(&job(Status::DOWNLOADING)), Bar::Indeterminate);
        assert_eq!(bar_mode(&job(Status::QUEUED)), Bar::None);
        assert_eq!(bar_mode(&job(Status::DONE)), Bar::None);
        assert!(fraction(&job(Status::DOWNLOADING)).abs() < f32::EPSILON, "no percentage yet: empty");
        known.percent = 45;
        assert!((fraction(&known) - 0.45).abs() < f32::EPSILON);
    }

    #[test]
    fn pictures_only_of_files_there() {
        let mut done = job(Status::DONE);
        assert!(!file_there(&done), "no file");
        done.files = vec!["/v/a.mp4".into()];
        assert!(file_there(&done));
        done.missing = true;
        assert!(!file_there(&done));
        let mut failed = job(Status::FAILED);
        failed.files = vec!["/v/a.mp4".into()];
        assert!(!file_there(&failed));
    }

    #[test]
    fn menus_offer_what_the_back_counted() {
        let _l = LANG.lock().unwrap();
        crate::look::set_english(false);
        let (values, entries, text) = site_menu(Some(Site::X), &[(Site::YOUTUBE, 3)]);
        assert_eq!(values, [None, Some(Site::YOUTUBE), Some(Site::X)], "the chosen one stays even at 0");
        assert_eq!(text, "X (0)");
        assert!(entries[2].checked && !entries[0].checked);
        assert_eq!(entries[1].label, "YouTube (3)");
        let (values, entries, text) = author_menu("", &[("ana".into(), 2)]);
        assert_eq!(values, ["", "ana"]);
        assert_eq!((text.as_str(), entries[1].label.as_str()), ("Todos los autores", "ana (2)"));
    }

    #[test]
    fn queue_positions() {
        let (mut a, mut b, mut c) = (job(Status::DOWNLOADING), job(Status::QUEUED), job(Status::QUEUED));
        (a.id, b.id, c.id) = (1, 2, 3);
        let q = [&a, &b, &c];
        assert_eq!((queue_position(&q, 2), queue_position(&q, 3), queue_position(&q, 9)), (1, 2, 0));
    }

    #[test]
    fn details_and_menu() {
        use Action::{ACTIONS, DELETE, OPEN_PAGE, RETRY};
        let _l = LANG.lock().unwrap();
        crate::look::set_english(false);
        let mut f = job(Status::FAILED);
        f.message = "Falló".into();
        f.files = vec!["/v/a.mp4".into(), "/v/b.mp4".into()];
        let text = details_text(&f, NOW, "");
        assert!(text.starts_with("https://youtu.be/FAILED\n"), "{text}");
        assert!(text.contains(" — Falló\nArchivo: /v/a.mp4, /v/b.mp4\n\n(sin salida todavía"), "{text}");
        assert!(details_text(&job(Status::DONE), NOW, "[download] 100%").ends_with("\n\n[download] 100%"));

        let menu = row_menu(&f);
        let cmds: Vec<MenuCmd> = menu.iter().map(|(c, _)| *c).collect();
        assert_eq!(
            cmds,
            [
                MenuCmd::Act(OPEN_PAGE),
                MenuCmd::Act(RETRY),
                MenuCmd::Act(DELETE),
                MenuCmd::Act(ACTIONS),
                MenuCmd::Separator,
                MenuCmd::CopyLink,
                MenuCmd::Details
            ]
        );
        assert!(menu[4].1.separator && !menu[0].1.separator);
        assert_eq!((menu[0].1.label.as_str(), menu[3].1.label.as_str()), ("Abrir página", "Acciones…"));
        assert_eq!(row_menu(&job(Status::DOWNLOADING)).len(), 6, "no blue button while downloading");
    }

    #[test]
    fn choices() {
        let (text, entries) = choice(&[1, 2, 3], 2, |n| format!("{n} s"));
        assert_eq!(text, "2 s");
        let shown: Vec<(&str, bool)> = entries.iter().map(|e| (e.label.as_str(), e.checked)).collect();
        assert_eq!(shown, [("1 s", false), ("2 s", true), ("3 s", false)]);
    }

    #[test]
    fn steps() {
        assert_eq!((step(0, 1, 3, true), step(2, 1, 3, true), step(0, -1, 3, true)), (1, 0, 2), "around");
        assert_eq!((step(0, -1, 3, false), step(2, 1, 3, false), step(1, 5, 3, false)), (0, 2, 2), "stops");
    }

    #[test]
    fn chips_step_with_the_arrows() {
        assert_eq!(chip_step(Filter::ALL, 1), Filter::DOWNLOADING);
        assert_eq!(chip_step(Filter::ALL, -1), Filter::ALL);
        assert_eq!(chip_step(Filter::FAILED, 1), Filter::FAILED);
        assert_eq!(chip_step(Filter::DONE, -2), Filter::DOWNLOADING);
    }
}
