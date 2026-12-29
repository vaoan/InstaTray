//! The Rust engine against the Java library's own answers: `tests/java_parity.tsv` holds inputs (base64) and what
//! core/src printed for them (links found, candidates, hosts, short keys, page videos, resolved URLs, qualities,
//! progress, cookie names, the site table, command lines, failure reasons, the tools' environment). The link and page
//! cases come from a fuzzer aimed at the Java patterns' lookarounds, `$` and `\s`, and at java.net.URI's resolution;
//! when the Java library changes, regenerate the answers with tests/JavaParity.java (how to run it is in its
//! comment). A module of the crate, not an integration test: failure classification is private.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::fetch::Request;
use crate::progress::Progress;
use crate::{cookies, failure, fetch, links, progress, Link, Quality, Site, Tools};

fn esc(s: Option<&str>) -> String {
    let Some(s) = s else { return "<null>".into() };
    let mut b = String::new();
    for c in s.encode_utf16() {
        if !(0x20..=0x7e).contains(&c) || c == u16::from(b'\\') || c == u16::from(b'|') {
            _ = write!(b, "\\u{c:04x}");
        } else {
            b.push(c as u8 as char);
        }
    }
    b
}
fn e(s: &str) -> String {
    esc(Some(s))
}
fn list(l: &[String]) -> String {
    let mut b = String::from("[");
    for s in l {
        b.push_str(&e(s));
        b.push(';');
    }
    b.push(']');
    b
}

fn b64(s: &str) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0;
    for c in s.bytes() {
        if c == b'=' {
            break;
        }
        let v = T.iter().position(|&t| t == c).unwrap() as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    String::from_utf8(out).unwrap()
}

fn answer(f: &[&str]) -> String {
    let x = b64(f[1]);
    let y = f.get(2).map(|s| b64(s));
    match f[0] {
        "text" => {
            let found: Vec<String> =
                links::find(&x).iter().map(|l| format!("{} {} {}", l.site.name(), l.key, l.url)).collect();
            format!(
                "find={} other={} html={} host={} base={} left={} cc={} up={} au={} abs={}",
                list(&found),
                list(&links::other_candidates(&x)),
                links::looks_like_html(&x),
                e(&links::host(&x)),
                e(&links::base_domain(&links::host(&x))),
                fetch::is_leftover(&x),
                fetch::is_cookie_copy(&x),
                esc(fetch::upload_date(&x).as_deref()),
                esc(fetch::author(&x).as_deref()),
                fetch::is_absolute_path(&x)
            )
        }
        "key" => format!(
            "short={} lib={}",
            e(&links::short_key(&x)),
            esc(Link::new(Site::OTHER, x.clone(), "u".into()).library_name().as_deref())
        ),
        "page" => {
            let pv = links::page_videos(&x);
            format!("media={} players={} page={}", list(&pv.media), list(&pv.players), esc(pv.page.as_deref()))
        }
        "resolve" => format!("r={}", esc(links::resolve_url(y.as_deref(), Some(&x)).as_deref())),
        "best" => {
            let v: Vec<String> = x.split('\n').map(String::from).collect();
            format!("b={}", list(&links::best_qualities(&v)))
        }
        "num" => {
            let d: f64 = x.parse().unwrap();
            format!(
                "speed={} eta={} pct={}",
                progress::format_speed(d),
                progress::format_eta(d as i64),
                progress::percent(d / 1000.0)
            )
        }
        "prog" => {
            let mut p = Progress::new();
            let mut b = String::new();
            for l in x.split('\n') {
                match p.yt_dlp(l) {
                    None => {
                        p.on_line(l);
                        match progress::gallery_dl(l) {
                            None => b.push('-'),
                            Some(g) => _ = write!(b, "{}/{}", progress::percent(g.fraction), g.speed),
                        }
                    }
                    Some(u) => _ = write!(b, "{}/{}/{}", progress::percent(u.fraction), u.speed, u.eta),
                }
                b.push(',');
            }
            e(&b)
        }
        "cookie" => {
            let mut b = String::new();
            for s in Site::values() {
                if s.matches_cookie_file(&x) {
                    b.push_str(s.name());
                    b.push(',');
                }
            }
            format!(
                "sites={} in={} isLine={}",
                b,
                cookies::line_in(&x, &["youtube.com", "x.com"]),
                cookies::is_cookie_line(&x)
            )
        }
        "site" => site_row(&x),
        "quality" => {
            let q = Quality::parse(&x);
            format!("q={} height={} label={} format={}", q.name(), q.height(), q.label(), e(&q.yt_dlp_format()))
        }
        "cmd" => command_lines(&x, y.as_deref().unwrap_or("")),
        "classify" => {
            let o: Vec<&str> = y.as_deref().unwrap_or("").split(' ').collect();
            let tail = x.split('\n').next_back().unwrap_or("");
            let site = Site::from_name(o[0]).expect("a site's name");
            let r = failure::classify(site, o[1].parse().expect("an exit code"), tail, &x, "T");
            format!("outcome={} reason={}", r.outcome.name(), e(&r.reason))
        }
        "env" => environment(&x),
        _ => "?".into(),
    }
}

/// `site` cases: the table's row of the site named `x`.
fn site_row(x: &str) -> String {
    let s = Site::from_name(x).expect("a site's name");
    let host = format!("m.{}", s.domains().first().unwrap_or(&"x"));
    let domains: Vec<String> = s.domains().iter().map(ToString::to_string).collect();
    format!(
        "engine={} label={} template={} domains={} catchAll={} named={} ownsHost={}",
        s.engine().name(),
        e(s.label()),
        esc(s.template()),
        list(&domains),
        s.is_catch_all(),
        Site::named().contains(&s),
        s.owns_host(&host)
    )
}

/// `env` cases: `x` = "yt-dlp|gallery-dl|ffmpeg" paths ("-" = missing); the inherited PATH is left out.
fn environment(x: &str) -> String {
    let o: Vec<&str> = x.split('|').collect();
    let tool = |i: usize| (o[i] != "-").then(|| o[i].to_string());
    let env = Fake { yt_dlp: tool(0), gallery_dl: tool(1), ffmpeg: tool(2) }.environment();
    let var = |k: &str| env.iter().find(|(n, _)| n == k).map_or("null", |(_, v)| v.as_str()).to_string();
    let inherited = std::env::var("PATH").unwrap_or_default();
    let mut path = var("PATH");
    if !inherited.is_empty() && path.ends_with(&inherited) {
        path.truncate(path.len() - inherited.len());
    }
    let path = path.replace(if cfg!(windows) { ";" } else { ":" }, ";");
    format!("dirs={} utf8={} io={}", e(&path), var("PYTHONUTF8"), var("PYTHONIOENCODING"))
}

/// Tools given as plain values (Java: an anonymous `Tools`).
struct Fake {
    yt_dlp: Option<String>,
    gallery_dl: Option<String>,
    ffmpeg: Option<String>,
}

impl Tools for Fake {
    fn yt_dlp(&self) -> Option<String> {
        self.yt_dlp.clone()
    }

    fn gallery_dl(&self) -> Option<String> {
        self.gallery_dl.clone()
    }

    fn ffmpeg(&self) -> Option<String> {
        self.ffmpeg.clone()
    }
}

/// `cmd` cases: `y` = "SITE QUALITY FRAGMENTS TAG(- = none) FFMPEG(0/1) COOKIES(0/1)", `x` = the URL.
fn command_lines(x: &str, y: &str) -> String {
    let o: Vec<&str> = y.split(' ').collect();
    let link = Link::new(Site::from_name(o[0]).expect("a site's name"), "k:1".into(), x.to_string());
    let tag = (o[3] != "-").then(|| o[3].to_string());
    let fragments = o[2].parse().expect("a count");
    let r = Request::new(link, PathBuf::from("out"), tag, None, None, Quality::parse(o[1]), fragments);
    let t = Fake {
        yt_dlp: Some("bin/yt-dlp".into()),
        gallery_dl: Some("bin/gallery-dl".into()),
        ffmpeg: (o[4] == "1").then(|| "bin/ffmpeg".into()),
    };
    let c = (o[5] == "1").then(|| Path::new("c.txt"));
    format!(
        "dl={} ph={} de={}",
        list(&fetch::command(&r, &t, c)),
        list(&fetch::planned_height_command(&r, &t, c)),
        list(&fetch::details_command(&r, &t, c))
    )
}

#[test]
fn same_answers_as_java() {
    let cases = include_str!("../tests/java_parity.tsv");
    let mut failures = Vec::new();
    let mut n = 0;
    for line in cases.lines().filter(|l| !l.is_empty()) {
        let (input, expected) = line.split_once("\t=\t").expect("input = expected");
        let f: Vec<&str> = input.split('\t').collect();
        let got = answer(&f);
        n += 1;
        if got != expected {
            failures.push(format!("{} {:?}\n  java: {expected}\n  rust: {got}", f[0], b64(f[1])));
        }
    }
    assert!(n > 1000, "{n} cases");
    assert!(failures.is_empty(), "{} of {n} differ:\n{}", failures.len(), failures.join("\n"));
}
