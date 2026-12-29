//! `java.net.URI`'s parsing and resolution (RFC 2396 as the JDK does it), ported line by line: `Links.resolveUrl`
//! resolves a page's relative video URLs with it, and the two engines must resolve them alike.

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
