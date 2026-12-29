//! The English tables (lang/en/*.tsv) against every Spanish literal of the sources, for the whole app (back,
//! shared, window): each literal has its line, each line is used, both sides have the same placeholders (a
//! Spanish text with two lines fails the build already: `lang_tables.rs`). The literals: the text given to t /
//! `lang::t` / `lang::f` / `lang::key` / `Message::new` (and a `Ui`'s `.status` in back/app and back/shared; `key` in the window), and @tr("…") in the
//! window's .slint files, each file read up to its `#[cfg(test)]` (tests write expected texts, not UI).
//!
//! Placeholders: one scheme everywhere (%s, %d, %%), filled by `lang::f`; a .slint @tr string never has any
//! (Slint's own `{}` would need its own table lines): texts with values are built in Rust and passed in.

use super::parse;
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

fn back() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The files with extension `ext` under `dir` and its subfolders, sorted.
fn files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())).flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(files(&p, ext));
        } else if p.extension().is_some_and(|e| e == ext) {
            out.push(p);
        }
    }
    out.sort();
    out
}

/// A Rust or Slint string literal's text: \n, \t, \" and \\ in one pass from left to right, so `\\n` stays a
/// backslash and an n. (A table cell escapes only \n and \t: `lang::unescape`.)
fn unescape_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(e @ ('"' | '\\')) => out.push(e),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// The calls whose first argument is a Spanish literal: back/app and back/shared (`t`, `lang::t/f/key`, `Message::new`,
/// a `Ui`'s `status`), the window (`key` instead of `status`), the .slint files (`@tr`).
const BACK_CALLS: &str = r"(?:(?:^|[^\w:])t|lang::(?:t|f|key)|Message::new|\.status)";
const WINDOW_CALLS: &str = r"(?:(?:^|[^\w:])t|lang::(?:t|f|key)|Message::new|[^\w:]key)";
const SLINT_CALLS: &str = "@tr";

/// `calls` followed by its literal (captured, escapes as written).
fn call(calls: &str) -> Regex {
    Regex::new(&format!(r#"{calls}\(\s*"((?:[^"\\]|\\.)*)""#)).unwrap()
}

/// (file, literal) for every translated literal of the app's sources.
fn literals() -> Vec<(String, String)> {
    let (back_call, window_call, slint_call) = (call(BACK_CALLS), call(WINDOW_CALLS), call(SLINT_CALLS));
    let roots = [
        ("app/src", "rs", &back_call),
        ("shared/src", "rs", &back_call),
        ("window/src", "rs", &window_call),
        ("window/ui", "slint", &slint_call),
    ];
    let mut out = Vec::new();
    for (dir, ext, call) in roots {
        for f in files(&back().join(dir), ext) {
            let code = std::fs::read_to_string(&f).unwrap();
            let code = code.split("#[cfg(test)]").next().unwrap_or_default();
            let name = f.strip_prefix(back()).unwrap_or(&f).display().to_string();
            out.extend(call.captures_iter(code).map(|c| (name.clone(), unescape_literal(&c[1]))));
        }
    }
    out
}

/// Spanish → English from every table (a Spanish text with two lines already failed the build: `lang_tables.rs`).
fn tables() -> HashMap<String, String> {
    let mut map = HashMap::new();
    for f in files(&back().join("../lang/en"), "tsv") {
        map.extend(parse(&std::fs::read_to_string(&f).unwrap()));
    }
    map
}

fn placeholders(s: &str) -> Vec<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"%(?:\d+\$)?[-#+ 0,(]*\d*(?:\.\d+)?[a-zA-Z%]").unwrap());
    re.find_iter(s).map(|m| m.as_str().to_string()).collect()
}

/// What `check` found wrong, by rule; empty = all good.
fn problems(table: &HashMap<String, String>, found: &[(String, String)]) -> BTreeMap<&'static str, Vec<String>> {
    let mut out = BTreeMap::new();
    let missing: Vec<String> =
        found.iter().filter(|(_, es)| !table.contains_key(es)).map(|(f, es)| format!("{f}: {es}")).collect();
    out.insert("no English line for", missing);
    let used: BTreeSet<&String> = found.iter().map(|(_, es)| es).collect();
    let mut unused: Vec<String> = table.keys().filter(|es| !used.contains(es)).cloned().collect();
    unused.sort();
    out.insert("unused English lines", unused);
    let mut bad: Vec<String> = table
        .iter()
        .filter(|(es, en)| placeholders(es) != placeholders(en))
        .map(|(es, en)| format!("{es} -> {en}"))
        .collect();
    bad.sort();
    out.insert("placeholders differ", bad);
    let braces = found
        .iter()
        .filter(|(f, es)| Path::new(f).extension().is_some_and(|e| e == "slint") && es.contains('{'))
        .map(|(f, es)| format!("{f}: {es}"))
        .collect();
    out.insert("@tr with Slint placeholders", braces);
    out.retain(|_, v| !v.is_empty());
    out
}

#[test]
fn every_text_has_one_english_line_and_every_line_is_used() {
    let table = tables();
    assert!(table.len() > 200, "lang/en has {} lines", table.len());
    let found = literals();
    assert!(found.len() > 200, "the scan found {} literals", found.len());
    for root in ["app/src", "shared/src", "window/src", "window/ui"] {
        assert!(found.iter().any(|(f, _)| f.starts_with(root)), "no literal found under {root}");
    }
    let report: Vec<String> =
        problems(&table, &found).into_iter().map(|(rule, list)| format!("{rule}:\n  {}", list.join("\n  "))).collect();
    assert!(report.is_empty(), "{}", report.join("\n"));
}

#[test]
fn the_rules_catch_what_they_should() {
    let table = parse("Hola\tHello\nSin usar\tUnused\nHay %d\tThere are %s\n");
    let found = [
        ("a.rs".to_string(), "Hola".to_string()),
        ("a.rs".to_string(), "Hay %d".to_string()),
        ("b.rs".to_string(), "Falta".to_string()),
        ("c.slint".to_string(), "{n} videos".to_string()),
    ];
    let p = problems(&table, &found);
    assert_eq!(p["no English line for"], ["b.rs: Falta", "c.slint: {n} videos"]);
    assert_eq!(p["unused English lines"], ["Sin usar"]);
    assert_eq!(p["placeholders differ"], ["Hay %d -> There are %s"]);
    assert_eq!(p["@tr with Slint placeholders"], ["c.slint: {n} videos"]);
    assert_eq!(unescape_literal(r#"a\"b\\nc\nd"#), "a\"b\\nc\nd");
    let caught: Vec<String> = call(BACK_CALLS)
        .captures_iter(r#"t("uno") x::t("no") Message::new( "dos") ui.status("tres") key("no")"#)
        .map(|c| c[1].to_string())
        .collect();
    assert_eq!(caught, ["uno", "dos", "tres"]);
}
