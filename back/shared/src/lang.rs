//! The interface language: Spanish or English, for the back (tray, notifications) and the window alike.
//! Code writes the Spanish text, which is also the key of its English line in lang/en/*.tsv (concatenated into
//! the binary by build.rs), so a missing translation shows Spanish instead of a blank. test/LangTest.java and the
//! window's `lang_check.rs` check every literal passed to t/f/key has its line, with the same placeholders.
//!
//! Ajustes "Idioma" (setting "language"): Sistema follows the system's first preferred language (Spanish only if
//! it is Spanish), or a fixed Español/English. Until `set()` is called the language is Spanish.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    System,
    Es,
    En,
}

impl Choice {
    /// What settings.properties keeps: "system", "es", "en".
    pub fn name(self) -> &'static str {
        match self {
            Choice::System => "system",
            Choice::Es => "es",
            Choice::En => "en",
        }
    }

    pub fn parse(s: &str) -> Choice {
        match s.to_ascii_lowercase().as_str() {
            "es" => Choice::Es,
            "en" => Choice::En,
            _ => Choice::System,
        }
    }
}

static EN_TSV: &str = include_str!(concat!(env!("OUT_DIR"), "/en.tsv"));
static ENGLISH: AtomicBool = AtomicBool::new(false);
type Listener = Box<dyn Fn() + Send + Sync>;
static LISTENERS: Mutex<Vec<Listener>> = Mutex::new(Vec::new());

struct Tables {
    en: HashMap<String, String>,
    es: HashMap<String, String>,
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let en = parse(EN_TSV);
        let mut es = HashMap::new();
        for (k, v) in &en {
            es.entry(v.clone()).or_insert_with(|| k.clone());
        }
        Tables { en, es }
    })
}

pub fn is_english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn english_for(c: Choice, system_language: &str) -> bool {
    c == Choice::En || (c == Choice::System && system_language != "es")
}

/// The system's first preferred language, "es", "en"… (macOS: AppleLanguages; Windows: the UI language).
pub fn system_language() -> String {
    sys_locale::get_locale().map(|l| l.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase()).unwrap_or_default()
}

/// Applies the Ajustes choice; listeners run if the language changed.
pub fn set(c: Choice) {
    force(english_for(c, &system_language()));
}

/// For tests.
pub fn force(english: bool) {
    if ENGLISH.swap(english, Ordering::Relaxed) == english {
        return;
    }
    for l in LISTENERS.lock().unwrap().iter() {
        l();
    }
}

pub fn add_listener(l: impl Fn() + Send + Sync + 'static) {
    LISTENERS.lock().unwrap().push(Box::new(l));
}

/// Marks a Spanish key translated later, where it is shown (`LangTest` finds it).
pub const fn key(es: &'static str) -> &'static str {
    es
}

/// The text in the current language. Also takes text saved earlier in the other language (a failure reason in
/// jobs.tsv), as long as it is a whole entry of the table.
pub fn t(es: &str) -> String {
    t_in(es, is_english())
}

/// `t()` in a given language (a `Message` worded for the search in Spanish too).
pub fn t_in(es: &str, english: bool) -> String {
    let t = tables();
    let map = if english { &t.en } else { &t.es };
    map.get(es).cloned().unwrap_or_else(|| es.to_string())
}

/// `t()` then the placeholders (%s, %d, %%) filled in order.
pub fn f(es: &str, args: &[&dyn std::fmt::Display]) -> String {
    format(&t(es), args)
}

pub fn format(template: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::new();
    let mut it = template.chars().peekable();
    let mut n = 0;
    while let Some(c) = it.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('%') | None => out.push('%'),
            Some('s' | 'd') => {
                if let Some(a) = args.get(n) {
                    out.push_str(&a.to_string());
                }
                n += 1;
            }
            Some(other) => {
                out.push('%');
                out.push(other);
            }
        }
    }
    out
}

/// "1.º" / "1st".
pub fn ordinal(n: i64) -> String {
    ordinal_in(n, is_english())
}

/// `ordinal()` in a given language.
pub fn ordinal_in(n: i64, english: bool) -> String {
    if !english {
        return format!("{n}.º");
    }
    let (m100, m10) = (n % 100, n % 10);
    let suffix = if (11..=13).contains(&m100) {
        "th"
    } else {
        match m10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        }
    };
    format!("{n}{suffix}")
}

/// Spanish → English, one "spanish<TAB>english" line each; \n and \t escaped; # comments.
pub fn parse(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in text.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((es, en)) = line.split_once('\t') {
            map.insert(unescape(es), unescape(en));
        }
    }
    map
}

fn unescape(s: &str) -> String {
    s.replace("\\n", "\n").replace("\\t", "\t")
}

pub fn table() -> &'static HashMap<String, String> {
    &tables().en
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_translates() {
        assert_eq!(format("%s de %d — 100%%", &[&"a", &3]), "a de 3 — 100%");
        assert!(
            english_for(Choice::System, "en") && !english_for(Choice::System, "es") && english_for(Choice::En, "es")
        );
        assert_eq!(Choice::parse("EN"), Choice::En);
        assert_eq!(Choice::parse("whatever"), Choice::System);
        assert!(table().contains_key("Salir del todo"));
    }

    #[test]
    fn ordinals_in_both_languages() {
        assert_eq!(ordinal_in(1, false), "1.º");
        let en: Vec<String> =
            [1, 2, 3, 4, 11, 12, 13, 21, 22, 23, 101, 111].iter().map(|&n| ordinal_in(n, true)).collect();
        assert_eq!(en, ["1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "23rd", "101st", "111th"]);
    }

    #[test]
    fn text_saved_in_either_language_converts() {
        let english = &table()["Salir del todo"];
        assert_eq!(t_in("Salir del todo", true), *english);
        assert_eq!(t_in(english, false), "Salir del todo");
        assert_eq!(t_in(english, true), *english);
        assert_eq!(t_in("no está en la tabla", true), "no está en la tabla");
    }

    #[test]
    fn table_lines_unescape_and_skip_comments() {
        let map = parse("# comment\n\nuno\\ndos\tone\\ntwo\ntres\\tx\tthree\\ty\nsin tabulador\n");
        assert_eq!(map.len(), 2);
        assert_eq!(map["uno\ndos"], "one\ntwo");
        assert_eq!(map["tres\tx"], "three\ty");
    }
}
