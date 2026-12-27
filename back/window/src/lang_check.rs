//! What test/LangTest.java does, for the window's sources: every Spanish literal given to t / `lang::t` / `lang::f` /
//! key / `Message::new` (Rust) or @tr (the .slint files) has its English line in lang/en/*.tsv with the same
//! placeholders, and the window's own tables (lang/en/window-*.tsv) have no unused lines.
//!
//! Placeholders: one scheme everywhere, Java's (%s, %d, %%). Rust fills them with `lang::f`; a .slint @tr string never
//! has any (Slint's own `{}` would need its own table lines), texts with values are built in Rust and passed in.

use regex::Regex;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

/// A string literal's text: \n, \t, \" and \\ in one pass from left to right, so `\\n` stays a backslash and an n.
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

/// (file, literal) for every translated literal of the window's sources.
fn literals() -> Vec<(String, String)> {
    let rust =
        Regex::new(r#"(?:(?:^|[^\w:])t|lang::(?:t|f|key)|Message::new|[^\w:]key)\(\s*"((?:[^"\\]|\\.)*)""#).unwrap();
    let slint = Regex::new(r#"@tr\(\s*"((?:[^"\\]|\\.)*)""#).unwrap();
    let mut out = Vec::new();
    for (dir, ext, re) in [("src", "rs", &rust), ("ui", "slint", &slint)] {
        let mut files: Vec<PathBuf> =
            std::fs::read_dir(root().join(dir)).unwrap().flatten().map(|e| e.path()).collect();
        files.sort();
        for f in files.iter().filter(|f| f.extension().is_some_and(|e| e == ext)) {
            let code = std::fs::read_to_string(f).unwrap();
            let code = code.split("#[cfg(test)]").next().unwrap(); // tests write expected texts, not UI
            for c in re.captures_iter(code) {
                out.push((f.file_name().unwrap().to_string_lossy().into_owned(), unescape_literal(&c[1])));
            }
        }
    }
    out
}

fn placeholders(s: &str) -> Vec<String> {
    let re = Regex::new(r"%(?:\d+\$)?[-#+ 0,(]*\d*(?:\.\d+)?[a-zA-Z%]").unwrap();
    re.find_iter(s).map(|m| m.as_str().to_string()).collect()
}

#[test]
fn every_text_translated() {
    let table = instatray_shared::lang::table();
    let found = literals();
    assert!(found.len() > 50, "the scan found {} literals", found.len());
    let missing: Vec<String> =
        found.iter().filter(|(_, es)| !table.contains_key(es)).map(|(f, es)| format!("{f}: {es}")).collect();
    assert!(missing.is_empty(), "no English line for:\n  {}", missing.join("\n  "));
    let braces: Vec<&String> = found
        .iter()
        .filter(|(f, es)| Path::new(f).extension().is_some_and(|e| e == "slint") && es.contains('{'))
        .map(|(_, es)| es)
        .collect();
    assert!(braces.is_empty(), "@tr with placeholders: {braces:?}");
    let bad: Vec<String> = table
        .iter()
        .filter(|(es, en)| placeholders(es) != placeholders(en))
        .map(|(es, en)| format!("{es} -> {en}"))
        .collect();
    assert!(bad.is_empty(), "placeholders differ:\n  {}", bad.join("\n  "));
}

#[test]
fn no_unused_window_lines() {
    let used: BTreeSet<String> = literals().into_iter().map(|(_, es)| es).collect();
    let dir = root().join("../../lang/en");
    for f in std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()) {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        if !name.starts_with("window-") {
            continue;
        }
        let lines: HashMap<String, String> = instatray_shared::lang::parse(&std::fs::read_to_string(&f).unwrap());
        let unused: Vec<&String> = lines.keys().filter(|k| !used.contains(*k)).collect();
        assert!(unused.is_empty(), "{name}: unused {unused:?}");
    }
}

#[test]
fn switches_both_halves() {
    let _l = crate::LANG.lock().unwrap();
    instatray_shared::lang::force(false);
    assert_eq!(instatray_shared::lang::t("Detalles"), "Detalles");
    instatray_shared::lang::force(true);
    assert_eq!(instatray_shared::lang::t("Detalles"), "Details");
    instatray_shared::lang::force(false);
    assert!(!instatray_shared::lang::english_for(instatray_shared::lang::Choice::System, "es"));
    assert!(instatray_shared::lang::english_for(instatray_shared::lang::Choice::System, "en"));
}
