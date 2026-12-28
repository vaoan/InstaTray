//! What the Java library got from the JDK and the Rust port has to do the same way, or the two engines would read the
//! same text differently: java.util.regex's ASCII classes, `String.hashCode` (it is in history keys),
//! `trim`/`strip`/`isBlank`, `\R` and line splitting, `%.Nf` rounding, and `java.net.URI`'s parsing and resolution.

use regex::Regex;
use std::fmt::Write as _;
use std::io::{self, BufRead};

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
pub(crate) fn translate(p: &str) -> String {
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
    Regex::new(&translate(p)).unwrap_or_else(|e| panic!("bad pattern {p}: {e}"))
}

/// A Java pattern with `CASE_INSENSITIVE`.
pub(crate) fn re_i(p: &str) -> Regex {
    Regex::new(&format!("(?i){}", translate(p))).unwrap_or_else(|e| panic!("bad pattern {p}: {e}"))
}

/// A Java pattern for `String.matches`: the whole text.
pub(crate) fn full(p: &str) -> Regex {
    Regex::new(&format!("^(?:{})$", translate(p))).unwrap_or_else(|e| panic!("bad pattern {p}: {e}"))
}

/// `String.hashCode()`: over UTF-16 code units, wrapping.
pub(crate) fn hash_code(s: &str) -> i32 {
    s.encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

/// `Integer.toHexString(s.hashCode())`.
pub(crate) fn hex_hash(s: &str) -> String {
    format!("{:x}", hash_code(s) as u32)
}

/// `Character.isWhitespace`.
pub(crate) fn is_java_whitespace(c: char) -> bool {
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

// ------------------------------------------------------------------------------------------------- java.net.URI

/// The parts of a parsed `java.net.URI` that resolution needs (strings as written).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Uri {
    scheme: Option<String>,
    /// Some for an opaque URI ("mailto:x"): everything between the scheme and the fragment.
    opaque: Option<String>,
    authority: Option<String>,
    path: String,
    query: Option<String>,
    fragment: Option<String>,
}

fn in_set(c: char, set: &str) -> bool {
    c.is_ascii_alphanumeric() || set.contains(c)
}

/// `java.net.URI`'s unreserved chars besides letters and digits (its "mark" set).
const UNRESERVED: &str = "-_.!~*'()";
const RESERVED: &str = ";/?:@&=+$,[]";

fn uric_set() -> String {
    format!("{RESERVED}{UNRESERVED}")
}

fn path_set() -> String {
    format!("{UNRESERVED}:@&=+$,;/")
}

fn reg_name_set() -> String {
    format!("{UNRESERVED}$,;:@&=+")
}

/// Java's `scan` with escapes allowed: index (in chars) of the first char that is neither in the set, an escape
/// pair nor a visible non-ASCII char; Err for a malformed escape.
fn scan_escaped(s: &[char], start: usize, end: usize, set: &str) -> Result<usize, ()> {
    let mut p = start;
    while p < end {
        let c = s[p];
        if (c as u32) < 128 && in_set(c, set) {
            p += 1;
        } else if c == '%' {
            if p + 3 <= end && s[p + 1].is_ascii_hexdigit() && s[p + 2].is_ascii_hexdigit() {
                p += 3;
            } else {
                return Err(());
            }
        } else if (c as u32) > 128 && !c.is_whitespace() && !c.is_control() {
            p += 1;
        } else {
            break;
        }
    }
    Ok(p)
}

fn all_in_set(s: &[char], start: usize, end: usize, set: &str) -> Result<(), ()> {
    if scan_escaped(s, start, end, set)? < end {
        Err(())
    } else {
        Ok(())
    }
}

fn find_stop(s: &[char], start: usize, end: usize, stop: &str) -> usize {
    (start..end).find(|&i| stop.contains(s[i])).unwrap_or(end)
}

fn sub(s: &[char], a: usize, b: usize) -> String {
    s[a..b].iter().collect()
}

impl Uri {
    /// `URI.create(text)`: None where Java throws.
    pub(crate) fn parse(text: &str) -> Option<Uri> {
        let s: Vec<char> = text.chars().collect();
        let n = s.len();
        let mut u = Uri::default();
        // scheme: a ':' before any of "/?#"
        let mut colon = None;
        for (i, &c) in s.iter().enumerate() {
            if "/?#".contains(c) {
                break;
            }
            if c == ':' {
                colon = Some(i);
                break;
            }
        }
        let mut p;
        if let Some(c) = colon {
            if c == 0 || !s[0].is_ascii_alphabetic() || !s[1..c].iter().all(|&ch| in_set(ch, "+-.")) {
                return None;
            }
            u.scheme = Some(sub(&s, 0, c));
            p = c + 1;
            if p < n && s[p] == '/' {
                p = u.hierarchical(&s, p)?;
            } else {
                let q = find_stop(&s, p, n, "#");
                if q <= p {
                    return None;
                }
                all_in_set(&s, p, q, &uric_set()).ok()?;
                u.opaque = Some(sub(&s, p, q));
                p = q;
            }
        } else {
            p = u.hierarchical(&s, 0)?;
        }
        if p < n && s[p] == '#' {
            all_in_set(&s, p + 1, n, &uric_set()).ok()?;
            u.fragment = Some(sub(&s, p + 1, n));
            p = n;
        }
        (p >= n).then_some(u)
    }

    fn hierarchical(&mut self, s: &[char], start: usize) -> Option<usize> {
        let n = s.len();
        let mut p = start;
        if p + 1 < n && s[p] == '/' && s[p + 1] == '/' {
            p += 2;
            let q = find_stop(s, p, n, "/?#");
            if q > p {
                self.authority = Some(authority(s, p, q)?);
                p = q;
            } else if q >= n {
                return None; // "//" and nothing else
            }
        }
        let q = find_stop(s, p, n, "?#");
        all_in_set(s, p, q, &path_set()).ok()?;
        self.path = sub(s, p, q);
        p = q;
        if p < n && s[p] == '?' {
            p += 1;
            let q = find_stop(s, p, n, "#");
            all_in_set(s, p, q, &uric_set()).ok()?;
            self.query = Some(sub(s, p, q));
            p = q;
        }
        Some(p)
    }

    /// `base.resolve(child)` (RFC 2396 as Java does it).
    pub(crate) fn resolve(&self, child: &Uri) -> Uri {
        if child.opaque.is_some() || self.opaque.is_some() {
            return child.clone();
        }
        if child.scheme.is_none()
            && child.authority.is_none()
            && child.path.is_empty()
            && child.fragment.is_some()
            && child.query.is_none()
        {
            if self.fragment.is_some() && child.fragment == self.fragment {
                return self.clone();
            }
            return Uri { fragment: child.fragment.clone(), ..self.clone() };
        }
        if child.scheme.is_some() {
            return child.clone();
        }
        let mut ru = Uri {
            scheme: self.scheme.clone(),
            query: child.query.clone(),
            fragment: child.fragment.clone(),
            ..Uri::default()
        };
        if child.authority.is_none() {
            ru.authority.clone_from(&self.authority);
            if child.path.starts_with('/') {
                ru.path.clone_from(&child.path);
            } else {
                ru.path = resolve_path(&self.path, &child.path, self.scheme.is_some());
            }
        } else {
            ru.authority.clone_from(&child.authority);
            ru.path.clone_from(&child.path);
        }
        ru
    }
}

impl std::fmt::Display for Uri {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(s) = &self.scheme {
            write!(f, "{s}:")?;
        }
        if let Some(o) = &self.opaque {
            f.write_str(o)?;
        } else {
            if let Some(a) = &self.authority {
                write!(f, "//{a}")?;
            }
            f.write_str(&self.path)?;
            if let Some(q) = &self.query {
                write!(f, "?{q}")?;
            }
        }
        if let Some(fr) = &self.fragment {
            write!(f, "#{fr}")?;
        }
        Ok(())
    }
}

/// An authority Java accepts: registry-name characters, or a server with an IPv6 literal in brackets.
fn authority(s: &[char], p: usize, q: usize) -> Option<String> {
    let reg = scan_escaped(s, p, q, &reg_name_set()).ok()?;
    if reg == q {
        return Some(sub(s, p, q));
    }
    // "[::1]", "user@[v6]:8080": brackets around hex digits, ':' and '.'
    let text = sub(s, p, q);
    let at = text.rfind('@').map_or(0, |i| i + 1);
    let (user, rest) = text.split_at(at);
    if !user.chars().all(|c| (c as u32) > 128 || in_set(c, &format!("{UNRESERVED};:&=+$,%@"))) {
        return None;
    }
    let close = rest.find(']')?;
    if !rest.starts_with('[') || close < 2 {
        return None;
    }
    let inside = &rest[1..close];
    let after = &rest[close + 1..];
    let ip_ok =
        inside.chars().all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.' || c == '%') && inside.contains(':');
    let port_ok = after.is_empty() || (after.starts_with(':') && after[1..].chars().all(|c| c.is_ascii_digit()));
    (ip_ok && port_ok).then_some(text)
}

fn resolve_path(base: &str, child: &str, absolute: bool) -> String {
    let i = base.rfind('/');
    let path = if child.is_empty() {
        i.map_or_else(String::new, |i| base[..=i].to_string())
    } else if i.is_some() || !absolute {
        format!("{}{}", i.map_or("", |i| &base[..=i]), child)
    } else {
        format!("/{child}")
    };
    normalize(&path)
}

/// Java's URI path normalization (removes "." and "seg/.." and collapses repeated slashes when it does anything).
fn normalize(ps: &str) -> String {
    let Some(ns) = needs_normalization(ps) else {
        return ps.to_string();
    };
    let mut path: Vec<char> = ps.chars().collect();
    let mut segs = vec![0i64; ns];
    split(&mut path, &mut segs);
    remove_dots(&path, &mut segs);
    maybe_add_leading_dot(&mut path, &mut segs);
    let len = join(&mut path, &segs);
    path[..len].iter().collect()
}

fn needs_normalization(path: &str) -> Option<usize> {
    let p_: Vec<char> = path.chars().collect();
    let mut normal = true;
    let mut ns = 0;
    let end = p_.len() as i64 - 1;
    let mut p: i64 = 0;
    let at = |i: i64| p_[i as usize];
    while p <= end {
        if at(p) != '/' {
            break;
        }
        p += 1;
    }
    if p > 1 {
        normal = false;
    }
    while p <= end {
        if at(p) == '.' && (p == end || at(p + 1) == '/' || (at(p + 1) == '.' && (p + 1 == end || at(p + 2) == '/'))) {
            normal = false;
        }
        ns += 1;
        while p <= end {
            let c = at(p);
            p += 1;
            if c != '/' {
                continue;
            }
            while p <= end {
                if at(p) != '/' {
                    break;
                }
                normal = false;
                p += 1;
            }
            break;
        }
    }
    if normal {
        None
    } else {
        Some(ns)
    }
}

fn split(path: &mut [char], segs: &mut [i64]) {
    let end = path.len() as i64 - 1;
    let mut p: i64 = 0;
    let mut i = 0;
    while p <= end {
        if path[p as usize] != '/' {
            break;
        }
        path[p as usize] = '\0';
        p += 1;
    }
    while p <= end {
        segs[i] = p;
        i += 1;
        p += 1;
        while p <= end {
            let c = path[p as usize];
            p += 1;
            if c != '/' {
                continue;
            }
            path[(p - 1) as usize] = '\0';
            while p <= end {
                if path[p as usize] != '/' {
                    break;
                }
                path[p as usize] = '\0';
                p += 1;
            }
            break;
        }
    }
}

fn join(path: &mut [char], segs: &[i64]) -> usize {
    let end = path.len() as i64 - 1;
    let mut p: i64 = 0;
    if path[0] == '\0' {
        path[0] = '/';
        p = 1;
    }
    for &q0 in segs {
        let mut q = q0;
        if q == -1 {
            continue;
        }
        if p == q {
            while p <= end && path[p as usize] != '\0' {
                p += 1;
            }
            if p <= end {
                path[p as usize] = '/';
                p += 1;
            }
        } else if p < q {
            while q <= end && path[q as usize] != '\0' {
                path[p as usize] = path[q as usize];
                p += 1;
                q += 1;
            }
            if q <= end {
                path[p as usize] = '/';
                p += 1;
            }
        }
    }
    p as usize
}

fn remove_dots(path: &[char], segs: &mut [i64]) {
    let ns = segs.len();
    let end = path.len() as i64 - 1;
    let ch = |i: i64| {
        if i >= 0 && (i as usize) < path.len() {
            path[i as usize]
        } else {
            '\0'
        }
    };
    let mut i = 0;
    while i < ns {
        let mut dots = 0;
        loop {
            let p = segs[i];
            if p >= 0 && ch(p) == '.' {
                if p == end || ch(p + 1) == '\0' {
                    dots = 1;
                    break;
                } else if ch(p + 1) == '.' && (p + 1 == end || ch(p + 2) == '\0') {
                    dots = 2;
                    break;
                }
            }
            i += 1;
            if i >= ns {
                break;
            }
        }
        if i > ns || dots == 0 {
            break;
        }
        if dots == 1 {
            segs[i] = -1;
        } else {
            let mut j = i as i64 - 1;
            while j >= 0 && segs[j as usize] == -1 {
                j -= 1;
            }
            if j >= 0 {
                let q = segs[j as usize];
                if !(ch(q) == '.' && ch(q + 1) == '.' && ch(q + 2) == '\0') {
                    segs[i] = -1;
                    segs[j as usize] = -1;
                }
            }
        }
        i += 1;
    }
}

fn maybe_add_leading_dot(path: &mut [char], segs: &mut [i64]) {
    if path[0] == '\0' {
        return;
    }
    let ns = segs.len();
    let mut f = 0;
    while f < ns {
        if segs[f] >= 0 {
            break;
        }
        f += 1;
    }
    if f >= ns || f == 0 {
        return;
    }
    let mut p = segs[f] as usize;
    while p < path.len() && path[p] != ':' && path[p] != '\0' {
        p += 1;
    }
    if p >= path.len() || path[p] == '\0' {
        return;
    }
    path[0] = '.';
    path[1] = '\0';
    segs[0] = 0;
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
    fn half_up_like_java() {
        assert_eq!(format_fixed(2.5, 0), "3");
        assert_eq!(format_fixed(0.15, 1), "0.2");
        assert_eq!(format_fixed(1.25, 1), "1.3");
        assert_eq!(format_fixed(9.96, 1), "10.0");
        assert_eq!(format_fixed(2.0, 1), "2.0");
        assert_eq!(format_fixed(1023.0, 0), "1023");
    }
}
