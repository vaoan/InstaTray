//! The Rust engine against the Java library's own answers: `java_parity.tsv` holds inputs (base64) and what
//! core/src printed for them (links found, candidates, hosts, short keys, page videos, resolved URLs, qualities,
//! progress, cookie names). The cases come from a fuzzer aimed at the Java patterns' lookarounds, `$` and `\s`, and
//! at java.net.URI's resolution; when the Java library changes, regenerate the answers with
//! JavaParity.java (next to this file; how to run it is in its comment).

use instatray_engine::{cookies, fetch, links, progress, Link, Progress, Site};
use std::fmt::Write as _;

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
                esc(fetch::upload_date(Some(&x)).as_deref()),
                esc(fetch::author(Some(&x)).as_deref()),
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
            for s in Site::ALL {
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
        _ => "?".into(),
    }
}

#[test]
fn same_answers_as_java() {
    let cases = include_str!("java_parity.tsv");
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
