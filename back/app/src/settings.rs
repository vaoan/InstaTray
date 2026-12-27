//! settings.properties in the app's state folder: read whole, saved one key at a time; the `Store` the back's
//! `Prefs` keep their choices in. Same file format as Java's Properties (the old Java back wrote it; launcher.sh
//! and the Windows scripts read "language=" from it), so a user's settings carry over.

pub use instatray_shared::prefs::Props;
use instatray_shared::prefs::Store;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The back's store: settings.properties.
pub struct Disk;

impl Store for Disk {
    fn load(&self) -> Props {
        load()
    }

    fn save(&self, key: &str, value: Option<&str>) {
        save(key, value);
    }
}

static LOCK: Mutex<()> = Mutex::new(());

pub fn file() -> PathBuf {
    crate::platform::state_dir().join("settings.properties")
}

pub fn load() -> Props {
    load_from(&file())
}

pub fn load_from(path: &Path) -> Props {
    std::fs::read(path).map(|b| parse(&String::from_utf8_lossy(&b))).unwrap_or_default()
}

/// value None: the setting is removed.
pub fn save(key: &str, value: Option<&str>) {
    save_to(&file(), key, value);
}

pub fn save_to(path: &Path, key: &str, value: Option<&str>) {
    let _guard = LOCK.lock().unwrap();
    let mut props = load_from(path);
    match value {
        Some(v) => props.insert(key.to_string(), v.to_string()),
        None => props.remove(key),
    };
    if let Err(e) = std::fs::write(path, store(&props)) {
        crate::log::write(format!("ERROR saving settings: {e}"));
    }
}

// ---------------------------------------------------------------- the .properties format

/// Java's Properties.load: "key=value" / "key: value" / "key value", # and ! comments, backslash line
/// continuations, \t \n \r \f \uXXXX escapes, escaped separators.
pub fn parse(text: &str) -> Props {
    let mut props = Props::new();
    let mut logical = String::new();
    let mut continuing = false;
    for raw in text.lines() {
        let line = if continuing { raw.trim_start() } else { raw.trim_start_matches([' ', '\t', '\u{c}']) };
        if !continuing && (line.is_empty() || line.starts_with('#') || line.starts_with('!')) {
            continue;
        }
        let trailing = line.chars().rev().take_while(|&c| c == '\\').count();
        if trailing % 2 == 1 {
            logical.push_str(&line[..line.len() - 1]);
            continuing = true;
            continue;
        }
        logical.push_str(line);
        continuing = false;
        let (k, v) = split_entry(&logical);
        props.insert(unescape(&k), unescape(&v));
        logical.clear();
    }
    if !logical.is_empty() {
        let (k, v) = split_entry(&logical);
        props.insert(unescape(&k), unescape(&v));
    }
    props
}

fn split_entry(line: &str) -> (String, String) {
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    let mut key = String::new();
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            key.push(c);
            key.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if c == '=' || c == ':' || c == ' ' || c == '\t' || c == '\u{c}' {
            break;
        }
        key.push(c);
        i += 1;
    }
    // the separator: blanks, then at most one = or :, then blanks
    while i < chars.len() && matches!(chars[i], ' ' | '\t' | '\u{c}') {
        i += 1;
    }
    if i < chars.len() && (chars[i] == '=' || chars[i] == ':') {
        i += 1;
    }
    while i < chars.len() && matches!(chars[i], ' ' | '\t' | '\u{c}') {
        i += 1;
    }
    (key, chars[i..].iter().collect())
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('f') => out.push('\u{c}'),
            Some('u') => {
                let hex: String = (0..4).filter_map(|_| it.next()).collect();
                let Ok(unit) = u16::from_str_radix(&hex, 16) else { continue };
                if (0xD800..0xDC00).contains(&unit) {
                    // a high surrogate: Java writes characters past U+FFFF as two \u escapes
                    let rest: String = it.clone().take(6).collect();
                    if let Some(low) = rest.strip_prefix("\\u").and_then(|h| u16::from_str_radix(h, 16).ok()) {
                        if let Some(Ok(ch)) = char::decode_utf16([unit, low]).next() {
                            out.push(ch);
                            for _ in 0..6 {
                                it.next();
                            }
                        }
                    }
                } else if let Some(ch) = char::from_u32(u32::from(unit)) {
                    out.push(ch);
                }
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// Java's Properties.store: a comment line, the date, then one escaped "key=value" per line (ISO-8859-1 with
/// \uXXXX for everything else, as Java writes it).
pub fn store(props: &Props) -> String {
    let mut out = String::from("#InstaTray settings\n");
    out.push('#');
    out.push_str(&crate::time::properties_stamp());
    out.push('\n');
    for (k, v) in props {
        out.push_str(&escape(k, true));
        out.push('=');
        out.push_str(&escape(v, false));
        out.push('\n');
    }
    out
}

fn escape(s: &str, key: bool) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        match c {
            ' ' if key || i == 0 => out.push_str("\\ "),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{c}' => out.push_str("\\f"),
            '=' | ':' | '#' | '!' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || (c as u32) > 0x7e => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    _ = write!(out, "\\u{unit:04X}");
                }
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_java_wrote() {
        let java = "#InstaTray settings\n#Sat Dec 26 02:50:08 GMT-05:00 2026\nappearance=system\n\
                    cookies.X=/Users/me/Downloads/x.com_cookies.txt\nvideosDir=/Volumes/Disco\\ externo/V\\u00EDdeos\n\
                    weird\\=key = a\\:b \\\n   continued\n! comment\n";
        let p = parse(java);
        assert_eq!(p["appearance"], "system");
        assert_eq!(p["cookies.X"], "/Users/me/Downloads/x.com_cookies.txt");
        assert_eq!(p["videosDir"], "/Volumes/Disco externo/Vídeos");
        assert_eq!(p["weird=key"], "a:b continued");
    }

    #[test]
    fn round_trip() {
        let mut p = Props::new();
        p.insert("videosDir".into(), "C:\\Users\\me\\Vídeos: 😀".into());
        p.insert("a key".into(), " lead".into());
        let text = store(&p);
        assert!(text.contains("videosDir=C\\:\\\\Users\\\\me\\\\V\\u00EDdeos\\: \\uD83D\\uDE00"), "{text}");
        assert_eq!(parse(&text), p);
    }

    #[test]
    fn save_one_key() {
        let dir = std::env::temp_dir().join(format!("instatray-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("settings.properties");
        save_to(&f, "language", Some("en"));
        save_to(&f, "fast", Some("true"));
        save_to(&f, "language", None);
        let p = load_from(&f);
        assert_eq!(p.len(), 1);
        assert_eq!(p["fast"], "true");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
