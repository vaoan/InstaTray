//! The window's search, run by the back on its rows (PROTOCOL.md, "Filters"; the window's previews run it on
//! theirs, and word its summary line from `parse`). (Port of JobQuery.java.) One box of plain words, understood as
//! - a site name ("youtube", "tiktok", "x"…): only those sites (several = any of them);
//! - a time word: hoy/today, ayer/yesterday, semana/week (7 days), mes/month (30 days), año/year (365 days);
//! - borrados/borrado/missing: finished downloads whose file is gone;
//! - @name / @"two words": posted by an author whose name contains it (several = any of them);
//! - -word: rows that do NOT contain it; "two words": that exact phrase;
//! - anything else: must appear in the title, author, link (url and key), page, message (Spanish or translated), site
//!   name or file name (accents and case ignored).
//!
//! Combined with the status chip and the window's two menus (one site, one author: `Menus`), which also get their
//! choices from here (`QueryResult::sites` / `authors`).

use crate::job::{Filter, Row};
use crate::names;
use crate::time;
use instatray_engine::Site;
use regex::Regex;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Since {
    Today,
    Yesterday,
    Week,
    Month,
    Year,
}

channel_enum! {
    /// Order of the finished rows (what is downloading and waiting keeps the queue's order, on top). NEWEST and
    /// OLDEST: by when they were downloaded (else asked for).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
    #[expect(non_camel_case_types, reason = "SCREAMING names: what the channel and the files carry")]
    pub enum Sort {
        #[default]
        NEWEST,
        OLDEST,
        PUBLISHED_NEWEST,
        PUBLISHED_OLDEST,
        TITLE,
        SIZE,
    }
}

#[derive(Debug, Default)]
pub struct Parsed {
    pub sites: Vec<Site>,
    /// Folded parts of author names (@name).
    pub authors: Vec<String>,
    pub since: Option<Since>,
    pub missing: bool,
    pub words: Vec<String>,
    pub excluded: Vec<String>,
}

impl Parsed {
    pub fn is_empty(&self) -> bool {
        self.sites.is_empty()
            && self.authors.is_empty()
            && self.since.is_none()
            && !self.missing
            && self.words.is_empty()
            && self.excluded.is_empty()
    }
}

/// The window's menus under the search box: one site and one author (exact name), None / "" = all.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Menus {
    pub site: Option<Site>,
    pub author: String,
}

/// What the window chose: the chip, the search box, the order and the two menus (a state's "filter": the window
/// sends it with every state, `wire::filter`; the back reads it, `wire::read_filter`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub status: Filter,
    pub text: String,
    pub sort: Sort,
    pub menus: Menus,
}

/// Most authors a menu lists (the most frequent; the chosen one always): the search box reaches the rest (@name).
const MAX_AUTHORS: usize = 50;

/// The answer (a state's "filtered", `wire::filtered` / `wire::read_filtered`). shown: the ids of the rows to
/// list, in order; counts: per chip, with the search and menus applied; sites / authors: what each menu offers,
/// with how many rows each would show (the search, the other menu applied; the chip not), most first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QueryResult {
    pub shown: Vec<u64>,
    pub counts: HashMap<Filter, usize>,
    pub sites: Vec<(Site, usize)>,
    pub authors: Vec<(String, usize)>,
}

impl QueryResult {
    /// How many rows a chip would show.
    pub fn count(&self, f: Filter) -> usize {
        self.counts.get(&f).copied().unwrap_or(0)
    }
}

/// `ordered`: what is downloading and waiting (queue order), then the finished rows, newest first.
pub fn run(req: &Request, ordered: &[Row], now: i64) -> QueryResult {
    run_in(req, ordered, now, &time::local_zone())
}

fn run_in(req: &Request, ordered: &[Row], now: i64, zone: &time::Zone) -> QueryResult {
    let (status, menus) = (req.status, &req.menus);
    let p = parse(&req.text);
    let mut counts: HashMap<Filter, usize> = Filter::VALUES.iter().map(|f| (*f, 0)).collect();
    let mut shown = Vec::new();
    let mut sites: Vec<(Site, usize)> = Vec::new();
    let mut authors: Vec<(String, usize)> = Vec::new();
    for row in ordered {
        if !matches(&p, row, now, zone) {
            continue;
        }
        let site_ok = menus.site.is_none_or(|s| s == row.link.site);
        let author_ok = menus.author.is_empty() || menus.author == row.author;
        if author_ok {
            tally(&mut sites, row.link.site);
        }
        if site_ok && row.has_author() {
            tally(&mut authors, row.author.clone());
        }
        if !site_ok || !author_ok {
            continue;
        }
        for f in Filter::VALUES {
            if f.matches(row.status) {
                *counts.get_mut(&f).unwrap() += 1;
            }
        }
        if status.matches(row.status) {
            shown.push(row);
        }
    }
    let shown = sorted(shown, req.sort);
    sites.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.label().cmp(b.0.label())));
    let authors = top_authors(authors, &menus.author);
    QueryResult { shown, counts, sites, authors }
}

/// The author menu's entries: the most frequent first (then by name), at most [`MAX_AUTHORS`], the one chosen kept
/// even when it isn't among them.
fn top_authors(mut authors: Vec<(String, usize)>, chosen: &str) -> Vec<(String, usize)> {
    authors.sort_by_cached_key(|(name, n)| (Reverse(*n), fold(name)));
    if let Some(i) = authors.iter().position(|(a, _)| a == chosen).filter(|i| *i >= MAX_AUTHORS) {
        let keep = authors.remove(i);
        authors.truncate(MAX_AUTHORS - 1);
        authors.push(keep);
    }
    authors.truncate(MAX_AUTHORS);
    authors
}

/// One more row for `item` in a menu's (item, count) list.
fn tally<T: PartialEq>(list: &mut Vec<(T, usize)>, item: T) {
    match list.iter_mut().find(|(i, _)| *i == item) {
        Some(e) => e.1 += 1,
        None => list.push((item, 1)),
    }
}

/// The unfinished rows first as they came (queue order), then the finished ones in the chosen order.
fn sorted(rows: Vec<&Row>, sort: Sort) -> Vec<u64> {
    let (mut finished, open): (Vec<&Row>, Vec<&Row>) = rows.into_iter().partition(|r| r.is_finished());
    // newest download first, then (stable sorts) by the chosen order: a tie keeps it. When it was downloaded,
    // else (failed rows, or saved by a version that didn't keep it) when it was asked for
    let downloaded = |r: &Row| if r.downloaded > 0 { r.downloaded } else { r.created };
    finished.sort_by_key(|r| Reverse(downloaded(r)));
    // a real publication date, else nothing: unknown dates ("" and NOT_SAID alike) last either way
    let published = |r: &Row| r.has_published().then(|| r.published.clone());
    match sort {
        Sort::NEWEST => {}
        Sort::OLDEST => finished.sort_by_key(|r| downloaded(r)),
        Sort::PUBLISHED_NEWEST => finished.sort_by_cached_key(|r| (!r.has_published(), Reverse(published(r)))),
        Sort::PUBLISHED_OLDEST => finished.sort_by_cached_key(|r| (!r.has_published(), published(r))),
        // untitled rows last
        Sort::TITLE => finished.sort_by_cached_key(|r| (r.title.trim().is_empty(), fold(r.title.trim()))),
        Sort::SIZE => finished.sort_by_key(|r| Reverse(r.bytes)),
    }
    open.into_iter().chain(finished).map(|r| r.id).collect()
}

fn token() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r#"(-?@?)"([^"]*)"?|(\S+)"#).unwrap())
}

pub fn parse(text: &str) -> Parsed {
    let mut p = Parsed::default();
    for m in token().captures_iter(text) {
        if let Some(phrase) = m.get(2) {
            // "a phrase", -"a phrase", or @"an author"
            let phrase = fold(phrase.as_str()).trim().to_string();
            let prefix = m.get(1).map_or("", |g| g.as_str());
            if prefix.ends_with('@') {
                if !phrase.is_empty() {
                    p.authors.push(phrase);
                }
                continue;
            }
            if !phrase.is_empty() {
                if prefix.is_empty() {
                    p.words.push(phrase);
                } else {
                    p.excluded.push(phrase);
                }
            }
            continue;
        }
        let raw = m.get(3).unwrap().as_str();
        if raw.chars().count() > 1 && raw.starts_with('-') {
            p.excluded.push(fold(&raw[1..]));
            continue;
        }
        if raw.chars().count() > 1 && raw.starts_with('@') {
            p.authors.push(fold(&raw[1..]));
            continue;
        }
        let w = fold(raw);
        if let Some(site) = site(&w) {
            if !p.sites.contains(&site) {
                p.sites.push(site);
            }
        } else if let Some(s) = since(&w) {
            p.since = Some(s);
        } else if w == "borrados" || w == "borrado" || w == "missing" {
            p.missing = true;
        } else if w != "-" {
            p.words.push(w);
        }
    }
    p
}

fn matches(p: &Parsed, r: &Row, now: i64, zone: &time::Zone) -> bool {
    if !p.sites.is_empty() && !p.sites.contains(&r.link.site) {
        return false;
    }
    if p.missing && !r.missing {
        return false;
    }
    if !p.authors.is_empty() {
        let author = fold(&r.author);
        if !r.has_author() || !p.authors.iter().any(|a| author.contains(a.as_str())) {
            return false;
        }
    }
    if let Some(s) = p.since {
        let (from, to) = range(s, now, zone);
        if r.created < from || r.created >= to {
            return false;
        }
    }
    if p.words.is_empty() && p.excluded.is_empty() {
        return true;
    }
    let hay = haystack(r);
    p.words.iter().all(|w| hay.contains(w.as_str())) && !p.excluded.iter().any(|w| hay.contains(w.as_str()))
}

/// [from, to) in epoch ms; hoy / ayer are local days of `zone`.
fn range(s: Since, now: i64, zone: &time::Zone) -> (i64, i64) {
    const DAY: i64 = 24 * 3600 * 1000;
    let (today, yesterday) = time::day_starts(now, zone);
    match s {
        Since::Today => (today, i64::MAX),
        Since::Yesterday => (yesterday, today),
        Since::Week => (now - 7 * DAY, i64::MAX),
        Since::Month => (now - 30 * DAY, i64::MAX),
        Since::Year => (now - 365 * DAY, i64::MAX),
    }
}

fn haystack(r: &Row) -> String {
    let mut sb = format!(
        "{} {} {} {} {} {} {} {} {}",
        r.title,
        if r.has_author() { r.author.as_str() } else { "" },
        r.link.url,
        r.link.key,
        r.page,
        r.message.text_in(false),
        r.message.text_in(true),
        r.link.site.label(),
        names::folder_name(r.link.site)
    );
    for f in &r.files {
        sb.push(' ');
        sb.push_str(&names::file_name(Path::new(f)));
    }
    fold(&sb)
}

fn site(folded: &str) -> Option<Site> {
    for s in Site::named() {
        if folded == fold(s.name()) || folded == compact(s.label()) || folded == compact(names::folder_name(*s)) {
            return Some(*s);
        }
    }
    if folded == "twitter" {
        return Some(Site::X);
    }
    None
}

fn since(w: &str) -> Option<Since> {
    match w {
        "hoy" | "today" => Some(Since::Today),
        "ayer" | "yesterday" => Some(Since::Yesterday),
        "semana" | "week" => Some(Since::Week),
        "mes" | "month" => Some(Since::Month),
        "ano" | "year" => Some(Since::Year), // "año" folded
        _ => None,
    }
}

/// Lower case without accents: "Canción" matches "cancion".
fn fold(s: &str) -> String {
    s.nfd().filter(|c| !unicode_normalization::char::is_combining_mark(*c)).collect::<String>().to_lowercase()
}

fn compact(s: &str) -> String {
    fold(s).chars().filter(|c| !c.is_whitespace() && *c != '.').collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::job::{JobState, Status, NOT_SAID};
    use crate::time::{fixed_zone, local_ms, Zone};
    use instatray_engine::Link;

    const H: i64 = 3_600_000;
    const D: i64 = 24 * H;

    fn zone() -> Zone {
        fixed_zone(-5) // America/Bogota: no summer time
    }

    fn now() -> i64 {
        local_ms(&zone(), (2026, 12, 26), (15, 0))
    }

    fn job(site: Site, key: &str, at: i64, st: Status, title: &str) -> Row {
        static IDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Row {
            id: IDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            link: Link::new(site, key.into(), format!("https://example.com/{key}")),
            created: at,
            state: JobState { status: st, title: title.into(), ..JobState::default() },
        }
    }

    fn all() -> Vec<Row> {
        let n = now();
        let mut pan = job(Site::YOUTUBE, "yt:pan", n - 2 * H, Status::DONE, "Cómo hacer Pan casero");
        pan.published = "20261101".into();
        pan.bytes = 50;
        pan.files = vec!["/Users/me/Documents/Videos/pan_casero [abc].mp4".into()];
        let mut baile = job(Site::TIKTOK, "tt:1", n - 20 * H, Status::DONE, "Baile viral");
        baile.published = "20250105".into();
        baile.bytes = 900;
        let mut gato = job(Site::INSTAGRAM, "ig:2", n - 3 * D, Status::FAILED, "Gato y pan");
        gato.message = "Faltan las cookies de Instagram".into();
        let mut viejo = job(Site::X, "x:3", n - 40 * D, Status::DONE, "");
        viejo.missing = true;
        let cola = job(Site::YOUTUBE, "yt:q", n - D, Status::QUEUED, "En espera");
        let bajando = job(Site::TWITCH, "twvod:9", n, Status::DOWNLOADING, "Directo");
        vec![bajando, cola, pan, baile, gato, viejo]
    }

    #[test]
    fn days_are_local_days() {
        // now = 26 Dec 15:00 in Bogota (20:00 UTC): today starts at 05:00 UTC, yesterday 24 h before
        let midnight = now() - 15 * H;
        assert_eq!(range(Since::Today, now(), &zone()), (midnight, i64::MAX));
        assert_eq!(range(Since::Yesterday, now(), &zone()), (midnight - D, midnight));
        assert_eq!(range(Since::Week, now(), &zone()), (now() - 7 * D, i64::MAX));
        assert_eq!(range(Since::Month, now(), &zone()), (now() - 30 * D, i64::MAX));
        assert_eq!(range(Since::Year, now(), &zone()), (now() - 365 * D, i64::MAX));
        // the same instant is already the 27th in Tokyo
        let tokyo = fixed_zone(9);
        assert_eq!(range(Since::Today, now(), &tokyo).0, now() - 5 * H);
        assert_eq!(range(Since::Today, now(), &fixed_zone(0)).0, now() - 20 * H);
    }

    /// The keys of the rows with these ids, in that order.
    fn keys(ids: &[u64], all: &[Row]) -> Vec<String> {
        ids.iter().filter_map(|id| all.iter().find(|r| r.id == *id)).map(|r| r.link.key.clone()).collect()
    }

    fn req(status: Filter, text: &str, sort: Sort, menus: &Menus) -> Request {
        Request { status, text: text.into(), sort, menus: menus.clone() }
    }

    fn q(text: &str, f: Filter, all: &[Row]) -> Vec<String> {
        keys(&run_in(&req(f, text, Sort::NEWEST, &Menus::default()), all, now(), &zone()).shown, all)
    }

    fn sort(s: Sort, all: &[Row]) -> Vec<String> {
        keys(&run_in(&req(Filter::ALL, "", s, &Menus::default()), all, now(), &zone()).shown, all)
    }

    #[test]
    fn search() {
        let all = all();
        let every: Vec<u64> = all.iter().map(|r| r.id).collect();
        assert_eq!(q("", Filter::ALL, &all), keys(&every, &all));
        assert_eq!(q("PAN", Filter::ALL, &all), ["yt:pan", "ig:2"]);
        assert_eq!(q("cómo", Filter::ALL, &all), ["yt:pan"]);
        assert_eq!(q("gato pan", Filter::ALL, &all), ["ig:2"]);
        assert_eq!(q("pan -gato", Filter::ALL, &all), ["yt:pan"]);
        assert_eq!(q("\"pan casero\"", Filter::ALL, &all), ["yt:pan"]);
        assert_eq!(q("\"casero pan\"", Filter::ALL, &all), [] as [String; 0]);
        assert_eq!(q("youtube", Filter::ALL, &all), ["yt:q", "yt:pan"]);
        assert_eq!(q("youtube tiktok", Filter::ALL, &all), ["yt:q", "yt:pan", "tt:1"]);
        assert_eq!(q("twitter", Filter::ALL, &all), ["x:3"]);
        assert_eq!(q("hoy", Filter::ALL, &all), ["twvod:9", "yt:pan"]);
        assert_eq!(q("ayer", Filter::ALL, &all), ["yt:q", "tt:1"]);
        assert_eq!(q("semana", Filter::ALL, &all), ["twvod:9", "yt:q", "yt:pan", "tt:1", "ig:2"]);
        assert_eq!(q("week", Filter::ALL, &all), q("semana", Filter::ALL, &all));
        assert_eq!(q("borrados", Filter::ALL, &all), ["x:3"]);
        assert_eq!(q("cookies", Filter::ALL, &all), ["ig:2"]);
        assert_eq!(q("[abc]", Filter::ALL, &all), ["yt:pan"]);
        assert_eq!(q("pan", Filter::DONE, &all), ["yt:pan"]);
        assert_eq!(q("tiktok ayer baile", Filter::DONE, &all), ["tt:1"]);

        let r = run_in(&req(Filter::DONE, "pan", Sort::NEWEST, &Menus::default()), &all, now(), &zone());
        assert_eq!(r.count(Filter::ALL), 2);
        assert_eq!(r.count(Filter::FAILED), 1);
        assert_eq!(r.count(Filter::DONE), 1);
        assert_eq!(r.shown.len(), 1);
        let p = parse("youtube tiktok hoy -gato @x \"a b\" borrados");
        assert_eq!((p.sites, p.since, p.missing), (vec![Site::YOUTUBE, Site::TIKTOK], Some(Since::Today), true));
        assert_eq!(
            (p.excluded, p.authors, p.words),
            (vec!["gato".to_string()], vec!["x".to_string()], vec!["a b".to_string()])
        );
        assert!(parse(" - ").is_empty());
    }

    #[test]
    fn order() {
        let all = all();
        assert_eq!(sort(Sort::NEWEST, &all), ["twvod:9", "yt:q", "yt:pan", "tt:1", "ig:2", "x:3"]);
        assert_eq!(sort(Sort::OLDEST, &all), ["twvod:9", "yt:q", "x:3", "ig:2", "tt:1", "yt:pan"]);
        assert_eq!(sort(Sort::PUBLISHED_NEWEST, &all), ["twvod:9", "yt:q", "yt:pan", "tt:1", "ig:2", "x:3"]);
        assert_eq!(sort(Sort::PUBLISHED_OLDEST, &all), ["twvod:9", "yt:q", "tt:1", "yt:pan", "ig:2", "x:3"]);
        // a date the site doesn't give ("-") is as unknown as one not asked for yet (""): newest download first
        let mut said = all.clone();
        said.iter_mut().find(|r| r.link.key == "ig:2").unwrap().published = NOT_SAID.into();
        for s in [Sort::PUBLISHED_NEWEST, Sort::PUBLISHED_OLDEST] {
            assert_eq!(sort(s, &said)[4..], ["ig:2", "x:3"], "{s:?}");
        }
        assert_eq!(sort(Sort::TITLE, &all), ["twvod:9", "yt:q", "tt:1", "yt:pan", "ig:2", "x:3"]);
        assert_eq!(sort(Sort::SIZE, &all), ["twvod:9", "yt:q", "tt:1", "yt:pan", "ig:2", "x:3"]);
        assert_eq!(Sort::parse("TITLE"), Some(Sort::TITLE));
        assert_eq!(Sort::parse("nope"), None);
        // by when it was downloaded: the old request that finished an hour ago comes first (the others keep their
        // request time, as rows saved before the download time was kept do)
        let mut late = all.clone();
        late.iter_mut().find(|r| r.link.key == "x:3").unwrap().downloaded = now() - H;
        assert_eq!(sort(Sort::NEWEST, &late), ["twvod:9", "yt:q", "x:3", "yt:pan", "tt:1", "ig:2"]);
        assert_eq!(sort(Sort::OLDEST, &late), ["twvod:9", "yt:q", "ig:2", "tt:1", "yt:pan", "x:3"]);
    }

    #[test]
    fn authors_and_menus() {
        let mut all = vec![
            job(Site::X, "x:1", now() - H, Status::DONE, "uno"),
            job(Site::X, "x:2", now() - 2 * H, Status::DONE, "dos"),
            job(Site::YOUTUBE, "yt:3", now() - 3 * H, Status::DONE, "tres"),
            job(Site::YOUTUBE, "yt:4", now() - 4 * H, Status::FAILED, "cuatro"),
            job(Site::TIKTOK, "tt:5", now() - 5 * H, Status::DONE, "cinco"),
        ];
        for (j, a) in all.iter_mut().zip(["horse dentist", "Señor Gato", "horse dentist", "", "-"]) {
            j.author = a.to_string();
        }
        let go = |text: &str, menus: &Menus| run_in(&req(Filter::ALL, text, Sort::NEWEST, menus), &all, now(), &zone());
        let ids = |r: &QueryResult| keys(&r.shown, &all);
        // @name: part of the name, accents and case ignored; quotes for spaces; several = any
        assert_eq!(ids(&go("@horse", &Menus::default())), ["x:1", "yt:3"]);
        assert_eq!(ids(&go("@senor", &Menus::default())), ["x:2"]);
        assert_eq!(ids(&go("@\"horse dentist\" @gato", &Menus::default())), ["x:1", "x:2", "yt:3"]);
        // "-" and unknown authors never match an author, but plain words find authors too
        assert_eq!(ids(&go("@-", &Menus::default())), Vec::<String>::new());
        assert_eq!(ids(&go("dentist", &Menus::default())), ["x:1", "yt:3"]);

        let r = go("", &Menus::default());
        assert_eq!(r.sites, [(Site::X, 2), (Site::YOUTUBE, 2), (Site::TIKTOK, 1)]);
        assert_eq!(r.authors, [("horse dentist".to_string(), 2), ("Señor Gato".to_string(), 1)]);
        // each menu counts with the other one applied; the chip doesn't change them
        let x = Menus { site: Some(Site::X), author: String::new() };
        let r = go("", &x);
        assert_eq!(ids(&r), ["x:1", "x:2"]);
        assert_eq!(r.authors, [("horse dentist".to_string(), 1), ("Señor Gato".to_string(), 1)]);
        assert_eq!(r.sites.len(), 3);
        let horse = Menus { site: None, author: "horse dentist".into() };
        let r = go("", &horse);
        assert_eq!(ids(&r), ["x:1", "yt:3"]);
        assert_eq!(r.sites, [(Site::X, 1), (Site::YOUTUBE, 1)]);
        let done = run_in(&req(Filter::FAILED, "", Sort::NEWEST, &horse), &all, now(), &zone());
        assert_eq!(done.count(Filter::DONE), 2);
        assert_eq!(done.shown, Vec::<u64>::new());
    }

    #[test]
    fn the_author_menu_keeps_the_chosen_one() {
        let all: Vec<Row> = (0..MAX_AUTHORS + 5)
            .map(|i| {
                let mut j = job(Site::X, &format!("x:{i}"), now() - i as i64, Status::DONE, "t");
                // author 0 has the most rows, the last one the fewest
                j.author = format!("a{:03}", i.min(MAX_AUTHORS + 3));
                j
            })
            .collect();
        // a053 has 2 rows and goes first; a052 sorts 54th, past the cap
        let rare = format!("a{:03}", MAX_AUTHORS + 2);
        let chosen = Menus { site: None, author: rare.clone() };
        let r = run_in(&req(Filter::ALL, "", Sort::NEWEST, &chosen), &all, now(), &zone());
        assert_eq!(r.authors.len(), MAX_AUTHORS);
        assert_eq!(r.authors[0], (format!("a{:03}", MAX_AUTHORS + 3), 2));
        assert_eq!(r.authors[MAX_AUTHORS - 1], (rare, 1));
        let r = run_in(&Request::default(), &all, now(), &zone());
        assert!(
            r.authors.len() == MAX_AUTHORS && !r.authors.iter().any(|(a, _)| *a == format!("a{:03}", MAX_AUTHORS + 2))
        );
    }
}
