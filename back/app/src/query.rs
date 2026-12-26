//! The window's search, run by the back (PROTOCOL.md, "Filters"). (Port of JobQuery.java.) One box of plain
//! words, understood as
//! - a site name ("youtube", "tiktok", "x"…): only those sites (several = any of them);
//! - a time word: hoy/today, ayer/yesterday, semana/week (7 days), mes/month (30 days), año/year (365 days);
//! - borrados/borrado/missing: finished downloads whose file is gone;
//! - -word: rows that do NOT contain it; "two words": that exact phrase;
//! - anything else: must appear in the title, link, file name, message or site (accents and case ignored).
//!
//! Combined with the status chip.

use crate::job::{Filter, JobRef, JobState};
use crate::lang::{self, t};
use crate::names;
use chrono::{Duration, Local, NaiveDate, TimeZone};
use instatray_engine::Site;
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
    pub since: Option<Since>,
    pub missing: bool,
    pub words: Vec<String>,
    pub excluded: Vec<String>,
}

impl Parsed {
    pub fn is_empty(&self) -> bool {
        self.sites.is_empty() && self.since.is_none() && !self.missing && self.words.is_empty() && self.excluded.is_empty()
    }
}

/// shown: the rows to list, in order; counts: per chip, with the search applied; summary: "" when no search.
pub struct QueryResult {
    pub shown: Vec<JobRef>,
    pub counts: HashMap<Filter, usize>,
    pub summary: String,
}

/// A job as the search reads it: its fixed part and a snapshot of its state.
struct Row<'a> {
    job: &'a JobRef,
    s: JobState,
}

pub fn run(status: Filter, text: &str, sort: Sort, ordered: &[JobRef], now: i64) -> QueryResult {
    run_in(status, text, sort, ordered, now, &Local)
}

pub fn run_in<Tz: TimeZone>(status: Filter, text: &str, sort: Sort, ordered: &[JobRef], now: i64, zone: &Tz) -> QueryResult {
    let p = parse(text);
    let mut counts: HashMap<Filter, usize> = Filter::VALUES.iter().map(|f| (*f, 0)).collect();
    let mut shown = Vec::new();
    for job in ordered {
        let row = Row { job, s: job.snapshot() };
        if !matches(&p, &row, now, zone) {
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
    let n = shown.len();
    let shown = sorted(shown, sort);
    let summary = if p.is_empty() { String::new() } else { summary(&p, n, ordered.len()) };
    QueryResult { shown, counts, summary }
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
        Sort::TITLE => a
            .s
            .title
            .trim()
            .is_empty()
            .cmp(&b.s.title.trim().is_empty())
            .then_with(|| fold(a.s.title.trim()).cmp(&fold(b.s.title.trim())))
            .then_with(|| newest(a, b)),
        Sort::SIZE => b.s.bytes.cmp(&a.s.bytes).then_with(|| newest(a, b)),
    });
    open.into_iter().chain(finished).map(|r| r.job.clone()).collect()
}

fn token() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r#"(-?)"([^"]*)"?|(\S+)"#).unwrap())
}

pub fn parse(text: &str) -> Parsed {
    let mut p = Parsed::default();
    for m in token().captures_iter(text) {
        if let Some(phrase) = m.get(2) {
            // "a phrase", or -"a phrase"
            let phrase = fold(phrase.as_str()).trim().to_string();
            if !phrase.is_empty() {
                if m.get(1).is_none_or(|g| g.as_str().is_empty()) {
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

fn matches<Tz: TimeZone>(p: &Parsed, r: &Row, now: i64, zone: &Tz) -> bool {
    if !p.sites.is_empty() && !p.sites.contains(&r.job.link.site) {
        return false;
    }
    if p.missing && !r.s.missing {
        return false;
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

/// [from, to) in epoch ms.
pub fn range<Tz: TimeZone>(s: Since, now: i64, zone: &Tz) -> (i64, i64) {
    const DAY: i64 = 24 * 3600 * 1000;
    let today: NaiveDate = zone.timestamp_millis_opt(now).single().map(|d| d.date_naive()).unwrap_or_default();
    let start = |d: NaiveDate| {
        zone.from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap()).earliest().map(|t| t.timestamp_millis()).unwrap_or(now)
    };
    match s {
        Since::All => (i64::MIN, i64::MAX),
        Since::Today => (start(today), i64::MAX),
        Since::Yesterday => (start(today - Duration::days(1)), start(today)),
        Since::Week => (now - 7 * DAY, i64::MAX),
        Since::Month => (now - 30 * DAY, i64::MAX),
        Since::Year => (now - 365 * DAY, i64::MAX),
    }
}

fn haystack(r: &Row) -> String {
    let j = r.job;
    let mut sb = format!(
        "{} {} {} {} {} {} {} {}",
        r.s.title,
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

/// "YouTube o TikTok · hoy · borrados · «pan» · sin «gato» — 3 de 120", in the current language.
pub fn summary(p: &Parsed, shown: usize, total: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !p.sites.is_empty() {
        let names: Vec<String> = p.sites.iter().map(|s| t(names::folder_name(*s))).collect();
        parts.push(names.join(&t(" o ")));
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
    format!("{} — {}", parts.join(" · "), lang::f("%d de %d", &[&shown, &total]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::job::{Job, Status};
    use chrono::FixedOffset;
    use instatray_engine::Link;

    const H: i64 = 3_600_000;
    const D: i64 = 24 * H;

    fn zone() -> FixedOffset {
        FixedOffset::west_opt(5 * 3600).unwrap() // America/Bogota: no summer time
    }

    fn now() -> i64 {
        zone().with_ymd_and_hms(2026, 12, 26, 15, 0, 0).unwrap().timestamp_millis()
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

    fn keys(jobs: &[JobRef]) -> Vec<String> {
        jobs.iter().map(|j| j.link.key.clone()).collect()
    }

    fn q(text: &str, f: Filter, all: &[JobRef]) -> Vec<String> {
        keys(&run_in(f, text, Sort::NEWEST, all, now(), &zone()).shown)
    }

    fn sort(s: Sort, all: &[JobRef]) -> Vec<String> {
        keys(&run_in(Filter::ALL, "", s, all, now(), &zone()).shown)
    }

    #[test]
    fn search() {
        let all = all();
        assert_eq!(q("", Filter::ALL, &all), keys(&all));
        assert_eq!(run_in(Filter::ALL, " ", Sort::NEWEST, &all, now(), &zone()).summary, "");
        assert_eq!(q("PAN", Filter::ALL, &all), ["yt:pan", "ig:2"]);
        assert_eq!(q("cómo", Filter::ALL, &all), ["yt:pan"]);
        assert_eq!(q("gato pan", Filter::ALL, &all), ["ig:2"]);
        assert_eq!(q("pan -gato", Filter::ALL, &all), ["yt:pan"]);
        assert_eq!(q("\"pan casero\"", Filter::ALL, &all), ["yt:pan"]);
        assert!(q("\"casero pan\"", Filter::ALL, &all).is_empty());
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

        let r = run_in(Filter::DONE, "pan", Sort::NEWEST, &all, now(), &zone());
        assert_eq!(r.counts[&Filter::ALL], 2);
        assert_eq!(r.counts[&Filter::FAILED], 1);
        assert_eq!(r.counts[&Filter::DONE], 1);
        assert!(r.summary.contains("«pan»") && r.summary.ends_with("1 de 6"), "{}", r.summary);
        let s2 = run_in(Filter::ALL, "youtube tiktok hoy -gato", Sort::NEWEST, &all, now(), &zone()).summary;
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
}
