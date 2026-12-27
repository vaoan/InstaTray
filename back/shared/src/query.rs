//! The window's search, run by the back (PROTOCOL.md, "Filters"); the window words its summary line with
//! `summary_line`. (Port of JobQuery.java.) One box of plain words, understood as
//! - a site name ("youtube", "tiktok", "x"…): only those sites (several = any of them);
//! - a time word: hoy/today, ayer/yesterday, semana/week (7 days), mes/month (30 days), año/year (365 days);
//! - borrados/borrado/missing: finished downloads whose file is gone;
//! - @name / @"two words": posted by an author whose name contains it (several = any of them);
//! - -word: rows that do NOT contain it; "two words": that exact phrase;
//! - anything else: must appear in the title, link, file name, message or site (accents and case ignored).
//!
//! Combined with the status chip and the window's two menus (one site, one author: `Menus`), which also get their
//! choices from here (`Facets`).

use crate::job::{Filter, JobRef, JobState};
use crate::lang::{self, t};
use crate::names;
use crate::time;
use instatray_engine::Site;
use jiff::tz::TimeZone;
use regex::Regex;
use std::collections::HashMap;
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Since {
    All,
    Today,
    Yesterday,
    Week,
    Month,
    Year,
}

/// Order of the finished rows (what is downloading and waiting keeps the queue's order, on top).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(non_camel_case_types, clippy::upper_case_acronyms)]
pub enum Sort {
    NEWEST,
    OLDEST,
    PUBLISHED_NEWEST,
    PUBLISHED_OLDEST,
    TITLE,
    SIZE,
}

impl Sort {
    pub const VALUES: [Sort; 6] =
        [Sort::NEWEST, Sort::OLDEST, Sort::PUBLISHED_NEWEST, Sort::PUBLISHED_OLDEST, Sort::TITLE, Sort::SIZE];

    pub fn name(self) -> &'static str {
        match self {
            Sort::NEWEST => "NEWEST",
            Sort::OLDEST => "OLDEST",
            Sort::PUBLISHED_NEWEST => "PUBLISHED_NEWEST",
            Sort::PUBLISHED_OLDEST => "PUBLISHED_OLDEST",
            Sort::TITLE => "TITLE",
            Sort::SIZE => "SIZE",
        }
    }

    pub fn parse(s: &str) -> Sort {
        Sort::VALUES.into_iter().find(|o| o.name().eq_ignore_ascii_case(s)).unwrap_or(Sort::NEWEST)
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
#[derive(Debug, Default, Clone)]
pub struct Menus {
    pub site: Option<Site>,
    pub author: String,
}

/// Most authors a menu lists (the most frequent; the chosen one always): the search box reaches the rest (@name).
pub const MAX_AUTHORS: usize = 50;

/// shown: the rows to list, in order; counts: per chip, with the search and menus applied; sites / authors: what
/// each menu offers, with how many rows each would show (the search, the other menu applied; the chip not), most
/// first.
pub struct QueryResult {
    pub shown: Vec<JobRef>,
    pub counts: HashMap<Filter, usize>,
    pub sites: Vec<(Site, usize)>,
    pub authors: Vec<(String, usize)>,
}

/// A job as the search reads it: its fixed part and a snapshot of its state.
struct Row<'a> {
    job: &'a JobRef,
    s: JobState,
}

pub fn run(status: Filter, text: &str, sort: Sort, menus: &Menus, ordered: &[JobRef], now: i64) -> QueryResult {
    run_in(status, text, sort, menus, ordered, now, &time::local_zone())
}

pub fn run_in(
    status: Filter,
    text: &str,
    sort: Sort,
    menus: &Menus,
    ordered: &[JobRef],
    now: i64,
    zone: &TimeZone,
) -> QueryResult {
    let p = parse(text);
    let mut counts: HashMap<Filter, usize> = Filter::VALUES.iter().map(|f| (*f, 0)).collect();
    let mut shown = Vec::new();
    let mut sites: Vec<(Site, usize)> = Vec::new();
    let mut authors: Vec<(String, usize)> = Vec::new();
    let tally = |list: &mut Vec<(String, usize)>, name: &str| match list.iter_mut().find(|(n, _)| n == name) {
        Some(e) => e.1 += 1,
        None => list.push((name.to_string(), 1)),
    };
    for job in ordered {
        let row = Row { job, s: job.snapshot() };
        if !matches(&p, &row, now, zone) {
            continue;
        }
        let site_ok = menus.site.is_none_or(|s| s == job.link.site);
        let author_ok = menus.author.is_empty() || menus.author == row.s.author;
        if author_ok {
            match sites.iter_mut().find(|(s, _)| *s == job.link.site) {
                Some(e) => e.1 += 1,
                None => sites.push((job.link.site, 1)),
            }
        }
        if site_ok && row.s.has_author() {
            tally(&mut authors, &row.s.author);
        }
        if !site_ok || !author_ok {
            continue;
        }
        for f in Filter::VALUES {
            if f.matches(row.s.status) {
                *counts.get_mut(&f).unwrap() += 1;
            }
        }
        if status.matches(row.s.status) {
            shown.push(row);
        }
    }
    let shown = sorted(shown, sort);
    sites.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.label().cmp(b.0.label())));
    authors.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| fold(&a.0).cmp(&fold(&b.0))));
    let chosen = authors.iter().position(|(a, _)| *a == menus.author);
    if let Some(i) = chosen.filter(|i| *i >= MAX_AUTHORS) {
        let keep = authors.remove(i);
        authors.truncate(MAX_AUTHORS - 1);
        authors.push(keep);
    }
    authors.truncate(MAX_AUTHORS);
    QueryResult { shown, counts, sites, authors }
}

/// The unfinished rows first as they came (queue order), then the finished ones in the chosen order.
fn sorted(rows: Vec<Row>, sort: Sort) -> Vec<JobRef> {
    let (mut finished, open): (Vec<Row>, Vec<Row>) = rows.into_iter().partition(|r| r.s.is_finished());
    let newest = |a: &Row, b: &Row| b.job.created_at.cmp(&a.job.created_at);
    finished.sort_by(|a, b| match sort {
        Sort::NEWEST => newest(a, b),
        Sort::OLDEST => a.job.created_at.cmp(&b.job.created_at),
        // unknown publication dates last either way, newest download first among them
        Sort::PUBLISHED_NEWEST => (!a.s.has_published())
            .cmp(&!b.s.has_published())
            .then_with(|| b.s.published.cmp(&a.s.published))
            .then_with(|| newest(a, b)),
        Sort::PUBLISHED_OLDEST => (!a.s.has_published())
            .cmp(&!b.s.has_published())
            .then_with(|| a.s.published.cmp(&b.s.published))
            .then_with(|| newest(a, b)),
        Sort::TITLE => {
            a.s.title
                .trim()
                .is_empty()
                .cmp(&b.s.title.trim().is_empty())
                .then_with(|| fold(a.s.title.trim()).cmp(&fold(b.s.title.trim())))
                .then_with(|| newest(a, b))
        }
        Sort::SIZE => b.s.bytes.cmp(&a.s.bytes).then_with(|| newest(a, b)),
    });
    open.into_iter().chain(finished).map(|r| r.job.clone()).collect()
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

fn matches(p: &Parsed, r: &Row, now: i64, zone: &TimeZone) -> bool {
    if !p.sites.is_empty() && !p.sites.contains(&r.job.link.site) {
        return false;
    }
    if p.missing && !r.s.missing {
        return false;
    }
    if !p.authors.is_empty() {
        let author = fold(&r.s.author);
        if !r.s.has_author() || !p.authors.iter().any(|a| author.contains(a.as_str())) {
            return false;
        }
    }
    if let Some(s) = p.since {
        let (from, to) = range(s, now, zone);
        if r.job.created_at < from || r.job.created_at >= to {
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
pub fn range(s: Since, now: i64, zone: &TimeZone) -> (i64, i64) {
    const DAY: i64 = 24 * 3600 * 1000;
    let today = time::date_in(now, zone);
    let start = |d| time::start_of_day(d, zone).unwrap_or(now);
    match s {
        Since::All => (i64::MIN, i64::MAX),
        Since::Today => (start(today), i64::MAX),
        Since::Yesterday => (start(today.yesterday().unwrap_or(today)), start(today)),
        Since::Week => (now - 7 * DAY, i64::MAX),
        Since::Month => (now - 30 * DAY, i64::MAX),
        Since::Year => (now - 365 * DAY, i64::MAX),
    }
}

fn haystack(r: &Row) -> String {
    let j = r.job;
    let mut sb = format!(
        "{} {} {} {} {} {} {} {} {}",
        r.s.title,
        if r.s.has_author() { r.s.author.as_str() } else { "" },
        j.link.url,
        j.link.key,
        r.s.page,
        r.s.message,
        t(&r.s.message),
        j.link.site.label(),
        names::folder_name(j.link.site)
    );
    for f in &r.s.files {
        let name = f.rsplit(['/', '\\']).next().unwrap_or(f);
        sb.push(' ');
        sb.push_str(name);
    }
    fold(&sb)
}

pub fn site(folded: &str) -> Option<Site> {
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
pub fn fold(s: &str) -> String {
    s.nfd().filter(|c| !unicode_normalization::char::is_combining_mark(*c)).collect::<String>().to_lowercase()
}

fn compact(s: &str) -> String {
    fold(s).chars().filter(|c| !c.is_whitespace() && *c != '.').collect()
}

/// The line the window shows over the list while searching or with a menu chosen ("" otherwise): what the search
/// asks for and how many rows of the total it shows (shown: the rows the chip lists).
pub fn summary_line(text: &str, menus: &Menus, shown: usize, total: usize) -> String {
    let p = parse(text);
    if p.is_empty() && menus.site.is_none() && menus.author.is_empty() {
        String::new()
    } else {
        summary(&p, shown, total)
    }
}

/// "YouTube o TikTok · hoy · borrados · «pan» · sin «gato» — 3 de 120", in the current language.
fn summary(p: &Parsed, shown: usize, total: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !p.sites.is_empty() {
        let names: Vec<String> = p.sites.iter().map(|s| t(names::folder_name(*s))).collect();
        parts.push(names.join(&t(" o ")));
    }
    for a in &p.authors {
        parts.push(format!("@{a}"));
    }
    match p.since {
        Some(Since::Today) => parts.push(t("hoy")),
        Some(Since::Yesterday) => parts.push(t("ayer")),
        Some(Since::Week) => parts.push(t("últimos 7 días")),
        Some(Since::Month) => parts.push(t("últimos 30 días")),
        Some(Since::Year) => parts.push(t("último año")),
        _ => {}
    }
    if p.missing {
        parts.push(t("video borrado"));
    }
    for w in &p.words {
        parts.push(format!("«{w}»"));
    }
    for w in &p.excluded {
        parts.push(lang::f("sin «%s»", &[w]));
    }
    let count = lang::f("%d de %d", &[&shown, &total]);
    if parts.is_empty() {
        count // only the menus: they show what they chose
    } else {
        format!("{} — {count}", parts.join(" · "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::job::{Job, Status};
    use instatray_engine::Link;
    use jiff::{civil::date, tz};

    const H: i64 = 3_600_000;
    const D: i64 = 24 * H;

    fn zone() -> TimeZone {
        TimeZone::fixed(tz::offset(-5)) // America/Bogota: no summer time
    }

    fn now() -> i64 {
        date(2026, 12, 26).at(15, 0, 0, 0).to_zoned_datetime(zone()).unwrap().timestamp().as_millisecond()
    }

    fn job(site: Site, key: &str, at: i64, st: Status, title: &str) -> JobRef {
        let j = Job::new(Link::new(site, key.into(), format!("https://example.com/{key}")), at);
        {
            let mut s = j.state();
            s.status = st;
            s.title = title.into();
        }
        j
    }

    fn all() -> Vec<JobRef> {
        let n = now();
        let pan = job(Site::YOUTUBE, "yt:pan", n - 2 * H, Status::DONE, "Cómo hacer Pan casero");
        {
            let mut s = pan.state();
            s.published = "20261101".into();
            s.bytes = 50;
            s.files = vec!["/Users/me/Documents/Videos/pan_casero [abc].mp4".into()];
        }
        let baile = job(Site::TIKTOK, "tt:1", n - 20 * H, Status::DONE, "Baile viral");
        {
            let mut s = baile.state();
            s.published = "20250105".into();
            s.bytes = 900;
        }
        let gato = job(Site::INSTAGRAM, "ig:2", n - 3 * D, Status::FAILED, "Gato y pan");
        gato.state().message = "Faltan las cookies de Instagram".into();
        let viejo = job(Site::X, "x:3", n - 40 * D, Status::DONE, "");
        viejo.state().missing = true;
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
        assert_eq!(range(Since::All, now(), &zone()), (i64::MIN, i64::MAX));
        // the same instant is already the 27th in Tokyo
        let tokyo = TimeZone::fixed(tz::offset(9));
        assert_eq!(range(Since::Today, now(), &tokyo).0, now() - 5 * H);
        assert_eq!(range(Since::Today, now(), &TimeZone::UTC).0, now() - 20 * H);
    }

    fn keys(jobs: &[JobRef]) -> Vec<String> {
        jobs.iter().map(|j| j.link.key.clone()).collect()
    }

    fn q(text: &str, f: Filter, all: &[JobRef]) -> Vec<String> {
        keys(&run_in(f, text, Sort::NEWEST, &Menus::default(), all, now(), &zone()).shown)
    }

    fn sort(s: Sort, all: &[JobRef]) -> Vec<String> {
        keys(&run_in(Filter::ALL, "", s, &Menus::default(), all, now(), &zone()).shown)
    }

    #[test]
    fn search() {
        let all = all();
        assert_eq!(q("", Filter::ALL, &all), keys(&all));
        assert_eq!(summary_line(" ", &Menus::default(), 6, 6), "");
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

        let r = run_in(Filter::DONE, "pan", Sort::NEWEST, &Menus::default(), &all, now(), &zone());
        assert_eq!(r.counts[&Filter::ALL], 2);
        assert_eq!(r.counts[&Filter::FAILED], 1);
        assert_eq!(r.counts[&Filter::DONE], 1);
        let s1 = summary_line("pan", &Menus::default(), r.shown.len(), all.len());
        assert!(s1.contains("«pan»") && s1.ends_with("1 de 6"), "{s1}");
        let s2 = summary_line("youtube tiktok hoy -gato", &Menus::default(), 2, all.len());
        assert!(s2.starts_with("YouTube o TikTok · hoy · sin «gato»"), "{s2}");
    }

    #[test]
    fn order() {
        let all = all();
        assert_eq!(sort(Sort::NEWEST, &all), ["twvod:9", "yt:q", "yt:pan", "tt:1", "ig:2", "x:3"]);
        assert_eq!(sort(Sort::OLDEST, &all), ["twvod:9", "yt:q", "x:3", "ig:2", "tt:1", "yt:pan"]);
        assert_eq!(sort(Sort::PUBLISHED_NEWEST, &all), ["twvod:9", "yt:q", "yt:pan", "tt:1", "ig:2", "x:3"]);
        assert_eq!(sort(Sort::PUBLISHED_OLDEST, &all), ["twvod:9", "yt:q", "tt:1", "yt:pan", "ig:2", "x:3"]);
        assert_eq!(sort(Sort::TITLE, &all), ["twvod:9", "yt:q", "tt:1", "yt:pan", "ig:2", "x:3"]);
        assert_eq!(sort(Sort::SIZE, &all), ["twvod:9", "yt:q", "tt:1", "yt:pan", "ig:2", "x:3"]);
        assert_eq!(Sort::parse("title"), Sort::TITLE);
        assert_eq!(Sort::parse("nope"), Sort::NEWEST);
    }

    #[test]
    fn authors_and_menus() {
        let rows = [
            job(Site::X, "x:1", now() - H, Status::DONE, "uno"),
            job(Site::X, "x:2", now() - 2 * H, Status::DONE, "dos"),
            job(Site::YOUTUBE, "yt:3", now() - 3 * H, Status::DONE, "tres"),
            job(Site::YOUTUBE, "yt:4", now() - 4 * H, Status::FAILED, "cuatro"),
            job(Site::TIKTOK, "tt:5", now() - 5 * H, Status::DONE, "cinco"),
        ];
        for (j, a) in rows.iter().zip(["horse dentist", "Señor Gato", "horse dentist", "", "-"]) {
            j.state().author = a.to_string();
        }
        let all: Vec<JobRef> = rows.to_vec();
        let go = |text: &str, menus: &Menus| run_in(Filter::ALL, text, Sort::NEWEST, menus, &all, now(), &zone());
        let ids = |r: &QueryResult| keys(&r.shown);
        // @name: part of the name, accents and case ignored; quotes for spaces; several = any
        assert_eq!(ids(&go("@horse", &Menus::default())), ["x:1", "yt:3"]);
        assert_eq!(ids(&go("@senor", &Menus::default())), ["x:2"]);
        assert_eq!(ids(&go("@\"horse dentist\" @gato", &Menus::default())), ["x:1", "x:2", "yt:3"]);
        assert!(summary_line("@horse youtube", &Menus::default(), 1, 5).starts_with("YouTube · @horse"));
        // "-" and unknown authors never match an author, but plain words find authors too
        assert_eq!(ids(&go("@-", &Menus::default())), Vec::<String>::new());
        assert_eq!(ids(&go("dentist", &Menus::default())), ["x:1", "yt:3"]);

        let r = go("", &Menus::default());
        assert_eq!(r.sites, [(Site::X, 2), (Site::YOUTUBE, 2), (Site::TIKTOK, 1)]);
        assert_eq!(r.authors, [("horse dentist".to_string(), 2), ("Señor Gato".to_string(), 1)]);
        assert_eq!(summary_line("", &Menus::default(), r.shown.len(), all.len()), "");
        // each menu counts with the other one applied; the chip doesn't change them
        let x = Menus { site: Some(Site::X), author: String::new() };
        let r = go("", &x);
        assert_eq!(ids(&r), ["x:1", "x:2"]);
        assert_eq!(r.authors, [("horse dentist".to_string(), 1), ("Señor Gato".to_string(), 1)]);
        assert_eq!(r.sites.len(), 3);
        let line = summary_line("", &x, r.shown.len(), all.len());
        assert!(line.ends_with("2 de 5") && !line.contains('—'), "{line}");
        let horse = Menus { site: None, author: "horse dentist".into() };
        let r = go("", &horse);
        assert_eq!(ids(&r), ["x:1", "yt:3"]);
        assert_eq!(r.sites, [(Site::X, 1), (Site::YOUTUBE, 1)]);
        let done = run_in(Filter::FAILED, "", Sort::NEWEST, &horse, &all, now(), &zone());
        assert_eq!(done.counts[&Filter::DONE], 2);
        assert!(done.shown.is_empty());
    }

    #[test]
    fn the_author_menu_keeps_the_chosen_one() {
        let all: Vec<JobRef> = (0..MAX_AUTHORS + 5)
            .map(|i| {
                let j = job(Site::X, &format!("x:{i}"), now() - i as i64, Status::DONE, "t");
                // author 0 has the most rows, the last one the fewest
                j.state().author = format!("a{:03}", i.min(MAX_AUTHORS + 3));
                j
            })
            .collect();
        // a053 has 2 rows and goes first; a052 sorts 54th, past the cap
        let rare = format!("a{:03}", MAX_AUTHORS + 2);
        let r =
            run_in(Filter::ALL, "", Sort::NEWEST, &Menus { site: None, author: rare.clone() }, &all, now(), &zone());
        assert_eq!(r.authors.len(), MAX_AUTHORS);
        assert_eq!(r.authors[0], (format!("a{:03}", MAX_AUTHORS + 3), 2));
        assert_eq!(r.authors[MAX_AUTHORS - 1], (rare, 1));
        let r = run_in(Filter::ALL, "", Sort::NEWEST, &Menus::default(), &all, now(), &zone());
        assert!(
            r.authors.len() == MAX_AUTHORS && !r.authors.iter().any(|(a, _)| *a == format!("a{:03}", MAX_AUTHORS + 2))
        );
    }
}
