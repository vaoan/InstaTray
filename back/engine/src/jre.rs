//! What the Java library got from the JDK and the Rust port has to do the same way, or the two engines would read the
//! same text differently: java.util.regex's ASCII classes, `String.hashCode` (it is in history keys),
//! `trim`/`strip`/`isBlank`, `\R` and line splitting, `%.Nf` rounding, and `java.net.URI`'s parsing and resolution
//! (`uri`).

use regex::Regex;
use std::fmt::Write as _;
use std::io::{self, BufRead};

mod uri;

pub(crate) use uri::Uri;

/// Java's line terminators (`.` stops at them, `$` matches before a final one).
const LINE_TERMINATORS: &[char] = &['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}'];
/// The same, as a class's members.
const LINE_TERMINATOR_CLASS: &str = r"\n\r\x{85}\x{2028}\x{2029}";
/// Java's `\s` (without `UNICODE_CHARACTER_CLASS`), as class members.
const SPACE: &str = r"\t\n\x0B\x0C\r ";
const DIGIT: &str = "0-9";
const WORD: &str = "A-Za-z0-9_";

/// A java.util.regex pattern (the subset this crate uses: no lookaround, no backreferences) in the regex crate's
/// syntax, with Java's meaning: `\s` `\d` `\w` `\b` are ASCII, `.` stops at every Java line terminator and `$` also
/// matches before a final line terminator (which the match then takes in: only use `$` where group 0 isn't read).
fn translate(p: &str) -> String {
    let mut out = String::with_capacity(p.len() + 16);
    let mut in_class = false;
    let mut chars = p.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let Some(e) = chars.next() else {
                    out.push('\\');
                    break;
                };
                match (e, in_class) {
                    ('s', false) => _ = write!(out, "[{SPACE}]"),
                    ('S', false) => _ = write!(out, "[^{SPACE}]"),
                    ('d', false) => _ = write!(out, "[{DIGIT}]"),
                    ('D', false) => _ = write!(out, "[^{DIGIT}]"),
                    ('w', false) => _ = write!(out, "[{WORD}]"),
                    ('W', false) => _ = write!(out, "[^{WORD}]"),
                    ('b', false) => out.push_str(r"(?-u:\b)"),
                    ('B', false) => out.push_str(r"(?-u:\B)"),
                    ('s', true) => out.push_str(SPACE),
                    ('d', true) => out.push_str(DIGIT),
                    ('w', true) => out.push_str(WORD),
                    ('S' | 'D' | 'W', true) => panic!("negated class escape inside a class: {p}"),
                    _ => {
                        out.push('\\');
                        out.push(e);
                    }
                }
            }
            '[' if !in_class => {
                in_class = true;
                out.push('[');
                if chars.peek() == Some(&'^') {
                    out.push('^');
                    chars.next();
                }
            }
            '[' => out.push_str(r"\["), // a nested class in Java; this crate's patterns only escape it
            ']' if in_class => {
                in_class = false;
                out.push(']');
            }
            '.' if !in_class => _ = write!(out, "[^{LINE_TERMINATOR_CLASS}]"),
            // Java's `$` (no MULTILINE) also matches before a line terminator that ends the text
            '$' if !in_class => _ = write!(out, r"(?:\r\n|[{LINE_TERMINATOR_CLASS}])?$"),
            '&' if in_class => out.push_str(r"\&"), // "&&" is an operator in both; a lone "&" is literal in Java
            '~' if in_class => out.push_str(r"\~"),
            _ => out.push(c),
        }
    }
    out
}

/// A Java pattern, compiled.
pub(crate) fn re(p: &str) -> Regex {
    compile(p, "", "")
}

/// A Java pattern with `CASE_INSENSITIVE`.
pub(crate) fn re_i(p: &str) -> Regex {
    compile(p, "(?i)", "")
}

/// A Java pattern for `String.matches`: the whole text.
pub(crate) fn full(p: &str) -> Regex {
    compile(p, "^(?:", ")$")
}

/// The Java pattern `p` translated, between `before` and `after`, compiled; the patterns are the crate's own
/// constants, so a bad one is a bug (panic).
fn compile(p: &str, before: &str, after: &str) -> Regex {
    Regex::new(&format!("{before}{}{after}", translate(p))).unwrap_or_else(|e| panic!("bad pattern {p}: {e}"))
}

/// `String.hashCode()`: over UTF-16 code units, wrapping.
fn hash_code(s: &str) -> i32 {
    s.encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

/// `Integer.toHexString(s.hashCode())`.
pub(crate) fn hex_hash(s: &str) -> String {
    format!("{:x}", hash_code(s) as u32)
}

/// `Character.isWhitespace`.
fn is_java_whitespace(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\x0B' | '\x0C' | '\r' | '\x1C'..='\x1F')
        || (c.is_whitespace() && !matches!(c, '\u{85}' | '\u{A0}' | '\u{2007}' | '\u{202F}'))
}

/// `String.strip()`.
pub(crate) fn strip(s: &str) -> &str {
    s.trim_matches(is_java_whitespace)
}

/// `String.trim()`: every char up to U+0020 at both ends.
pub(crate) fn trim(s: &str) -> &str {
    s.trim_matches(|c: char| c <= ' ')
}

/// `Files.deleteIfExists`: true when it deleted the file, false when there was none.
pub(crate) fn delete_if_exists(path: impl AsRef<std::path::Path>) -> io::Result<bool> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// `String.isBlank()`.
pub(crate) fn is_blank(s: &str) -> bool {
    s.chars().all(is_java_whitespace)
}

/// `String.lines()` / `BufferedReader.readLine`: split on "\r\n", "\r" or "\n"; no empty last line.
pub(crate) fn lines(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let (mut start, mut i) = (0, 0);
    while i < b.len() {
        if b[i] == b'\n' || b[i] == b'\r' {
            out.push(&s[start..i]);
            if b[i] == b'\r' && i + 1 < b.len() && b[i + 1] == b'\n' {
                i += 1;
            }
            start = i + 1;
        }
        i += 1;
    }
    if start < b.len() {
        out.push(&s[start..]);
    }
    out
}

/// `s.split("\\R")`: any Unicode line break; trailing empty strings dropped (as Java's split does).
pub(crate) fn split_r(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        // \R: the line terminators, and also vertical tab and form feed
        if is_line_terminator(c) || matches!(c, '\x0B' | '\x0C') {
            out.push(&s[start..i]);
            let mut end = i + c.len_utf8();
            if c == '\r' && it.peek().map(|&(_, n)| n) == Some('\n') {
                it.next();
                end += 1;
            }
            start = end;
        }
    }
    out.push(&s[start..]);
    if s.is_empty() {
        return out; // "".split(…) is [""]
    }
    while out.last() == Some(&"") {
        out.pop();
    }
    out
}

/// `String.format(Locale.ROOT, "%.Nf", x)`: Java rounds the shortest decimal form of the double half-up (2.5 → "3",
/// 0.15 → "0.2"), where Rust's formatter rounds the exact binary value to even.
pub(crate) fn format_fixed(x: f64, decimals: usize) -> String {
    if !x.is_finite() {
        return if x.is_nan() {
            "NaN".into()
        } else if x > 0.0 {
            "Infinity".into()
        } else {
            "-Infinity".into()
        };
    }
    let negative = x.is_sign_negative() && x != 0.0;
    let shortest = format!("{}", x.abs()); // never in exponent form
    let (int_part, frac_part) = match shortest.split_once('.') {
        Some((i, f)) => (i.to_string(), f.to_string()),
        None => (shortest.clone(), String::new()),
    };
    let mut digits: Vec<u8> = int_part.bytes().map(|b| b - b'0').collect();
    let int_len = digits.len();
    let frac: Vec<u8> = frac_part.bytes().map(|b| b - b'0').collect();
    digits.extend(frac.iter().take(decimals));
    while digits.len() < int_len + decimals {
        digits.push(0);
    }
    if frac.get(decimals).is_some_and(|&d| d >= 5) {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, 1);
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let int_digits = digits.len() - decimals;
    let mut s = String::new();
    if negative {
        s.push('-'); // also for a negative number that rounds to zero, as Java does
    }
    s.extend(digits[..int_digits].iter().map(|d| (b'0' + d) as char));
    if decimals > 0 {
        s.push('.');
        s.extend(digits[int_digits..].iter().map(|d| (b'0' + d) as char));
    }
    s
}

/// A Java line terminator (what `.` doesn't match).
pub(crate) fn is_line_terminator(c: char) -> bool {
    LINE_TERMINATORS.contains(&c)
}

/// The output of a tool as Java reads it, one piece at a time: a piece ends at "\n" or "\r". With `fold_crlf`
/// (`BufferedReader.readLine`) "\r\n" ends one piece; without (a reader going char by char) the "\n" after a "\r"
/// ends an empty one. UTF-8 never has these bytes inside a character, so splitting the bytes first and decoding each
/// piece is the same as decoding first.
pub(crate) struct Pieces {
    fold_crlf: bool,
    after_cr: bool,
}

impl Pieces {
    pub(crate) fn new(fold_crlf: bool) -> Pieces {
        Pieces { fold_crlf, after_cr: false }
    }

    /// The next piece, without its line end; None at the end of the stream.
    pub(crate) fn next(&mut self, r: &mut dyn BufRead) -> io::Result<Option<String>> {
        let mut bytes = Vec::new();
        loop {
            let buf = match r.fill_buf() {
                Ok(b) => b,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            };
            if buf.is_empty() {
                return Ok((!bytes.is_empty()).then(|| String::from_utf8_lossy(&bytes).into_owned()));
            }
            if self.after_cr && bytes.is_empty() && buf[0] == b'\n' {
                r.consume(1);
                self.after_cr = false;
                continue;
            }
            self.after_cr = false;
            if let Some(i) = buf.iter().position(|&b| b == b'\n' || b == b'\r') {
                bytes.extend_from_slice(&buf[..i]);
                self.after_cr = self.fold_crlf && buf[i] == b'\r';
                r.consume(i + 1);
                return Ok(Some(String::from_utf8_lossy(&bytes).into_owned()));
            }
            let n = buf.len();
            bytes.extend_from_slice(buf);
            r.consume(n);
        }
    }
}

/// Where Java's `$` (no MULTILINE) matches: the end, and before a line terminator that ends the text ("\r\n" too).
pub(crate) fn dollar_positions(s: &str) -> Vec<usize> {
    let mut out = vec![s.len()];
    if s.ends_with("\r\n") {
        out.push(s.len() - 2);
    } else if let Some(c) = s.chars().next_back() {
        if is_line_terminator(c) {
            out.push(s.len() - c.len_utf8());
        }
    }
    out
}

/// `s.replaceFirst("[?#].*$", "")`: drops the query and fragment.
pub(crate) fn cut_query(s: &str) -> String {
    let ends = dollar_positions(s);
    for (i, c) in s.char_indices().filter(|&(_, c)| c == '?' || c == '#') {
        let from = i + c.len_utf8();
        // greedy ".*": the farthest "$" reachable without crossing a line terminator
        let reach = s[from..].find(is_line_terminator).map_or(s.len(), |k| from + k);
        if let Some(&e) = ends.iter().filter(|&&e| e >= from && e <= reach).max() {
            return format!("{}{}", &s[..i], &s[e..]);
        }
    }
    s.to_string()
}

/// `s.replaceFirst("[set]+$", "")` for a set of chars: drops a trailing run of them.
pub(crate) fn strip_trailing_run(s: &str, set: impl Fn(char) -> bool) -> String {
    let ends = dollar_positions(s);
    for (i, _) in s.char_indices().filter(|&(_, c)| set(c)) {
        let run_end = s[i..].char_indices().find(|&(_, c)| !set(c)).map_or(s.len(), |(k, _)| i + k);
        if let Some(&e) = ends.iter().filter(|&&e| e > i && e <= run_end).max() {
            return format!("{}{}", &s[..i], &s[e..]);
        }
    }
    s.to_string()
}

/// `s.replaceFirst("^.*/", "")`: drops everything up to the last '/' before any line terminator.
pub(crate) fn cut_through_last_slash(s: &str) -> String {
    let line = s.find(is_line_terminator).map_or(s, |k| &s[..k]);
    match line.rfind('/') {
        Some(k) => s[k + 1..].to_string(),
        None => s.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translation_keeps_java_meaning() {
        assert!(re(r"^\s$").is_match("\x0B"));
        assert!(!re(r"^\s$").is_match("\u{A0}"));
        assert!(!re(r"^\d$").is_match("٣"));
        assert!(re(r"^[^\s<>]+$").is_match("héllo"));
        assert!(!re("^.$").is_match("\u{2028}"));
        assert!(re(r"a\b").is_match("a-"));
        assert!(re(r"^[\w:-]+$").is_match("data-src:x"));
    }

    #[test]
    fn java_strings() {
        assert_eq!(hash_code(""), 0);
        assert_eq!(hash_code("hello"), 99162322);
        assert_eq!(hex_hash("https://example.com/a"), format!("{:x}", hash_code("https://example.com/a") as u32));
        assert_eq!(strip("\u{A0} a \t"), "\u{A0} a");
        assert_eq!(trim("\x01 a \u{2003}"), "a \u{2003}");
        assert_eq!(lines("a\r\nb\rc\n\nd\n"), vec!["a", "b", "c", "", "d"]);
        assert_eq!(split_r("1\n2\r\n3\u{2028}4\n\n"), vec!["1", "2", "3", "4"]);
    }

    #[test]
    fn pieces_split_on_cr_and_lf() {
        // a reader going char by char (gallery-dl's redrawn progress): "\r\n" ends an empty piece after the "\r"
        let mut r = io::Cursor::new(" 10%\r 20%\r\nlast".as_bytes());
        let mut segments = Pieces::new(false);
        let got: Vec<Option<String>> = (0..4).map(|_| segments.next(&mut r).unwrap()).collect();
        assert_eq!(got, vec![Some(" 10%".into()), Some(" 20%".into()), Some(String::new()), Some("last".into())]);
        assert_eq!(segments.next(&mut r).unwrap(), None);
        // readLine: "\r\n" is one line end
        let mut r = io::Cursor::new("a\r\nb\rc".as_bytes());
        let mut lines = Pieces::new(true);
        let got: Vec<Option<String>> = (0..4).map(|_| lines.next(&mut r).unwrap()).collect();
        assert_eq!(got, vec![Some("a".into()), Some("b".into()), Some("c".into()), None]);
    }

    #[test]
    fn half_up_like_java() {
        assert_eq!(format_fixed(2.5, 0), "3");
        assert_eq!(format_fixed(0.15, 1), "0.2");
        assert_eq!(format_fixed(1.25, 1), "1.3");
        assert_eq!(format_fixed(9.96, 1), "10.0");
        assert_eq!(format_fixed(2.0, 1), "2.0");
        assert_eq!(format_fixed(1023.0, 0), "1023");
    }
}
