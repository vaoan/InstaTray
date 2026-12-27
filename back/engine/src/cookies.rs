//! Netscape cookie files (browser exports such as "`www.youtube.com_cookies.txt`") in a folder of the caller's choice:
//! which one belongs to a site, and writing a copy that holds only one site's cookies (a tool never gets a whole
//! browser's sessions, and the original is never rewritten). Cookie values are never logged or returned.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::jre;
use crate::link::Link;
use crate::links;
use crate::site::Site;

/// Cookies for a site: the newest *cookie*.txt in the folder whose name mentions the site; otherwise the newest
/// general export (e.g. cookies.txt, not named after another known site) that holds at least one of its cookies.
/// None when there is none (or the folder can't be read).
pub fn find(cookies_dir: &Path, site: Site) -> Option<PathBuf> {
    let files = cookie_files(cookies_dir)?;
    if let Some(p) = files.iter().find(|p| site.matches_cookie_file(&lower_name(p))) {
        return Some(p.clone());
    }
    general_export(&files, Site::values(), site.domains())
}

/// Cookies for a domain (catch-all sites): the newest *cookie*.txt whose name mentions the domain (nicovideo for
/// nicovideo.jp) and holds cookies for it; otherwise a general export (not named after one of the known sites)
/// that does. None when there is none.
pub fn for_domain(cookies_dir: &Path, domain: &str) -> Option<PathBuf> {
    let key = domain.split('.').next().unwrap_or("");
    let files = cookie_files(cookies_dir)?;
    let domains = [domain];
    if let Some(p) = files.iter().find(|p| lower_name(p).contains(key) && has_domain_cookies(p, &domains)) {
        return Some(p.clone());
    }
    general_export(&files, Site::named(), &domains)
}

/// The newest file not named after one of `sites` (a general export, e.g. cookies.txt) that holds cookies of these
/// domains.
fn general_export<S: AsRef<str>>(files: &[PathBuf], sites: &[Site], domains: &[S]) -> Option<PathBuf> {
    files
        .iter()
        .find(|p| {
            let name = lower_name(p);
            !sites.iter().any(|s| s.matches_cookie_file(&name)) && has_domain_cookies(p, domains)
        })
        .cloned()
}

/// The cookie file for a link: by site, or by the URL's registrable domain for catch-alls. None when none.
pub fn for_link(cookies_dir: &Path, link: &Link) -> Option<PathBuf> {
    if link.site.is_catch_all() {
        for_domain(cookies_dir, &domains_for(link)[0])
    } else {
        find(cookies_dir, link.site)
    }
}

/// The domains whose cookies a link's download may use: the site's, or the URL's registrable domain.
pub fn domains_for(link: &Link) -> Vec<String> {
    if link.site.is_catch_all() {
        vec![links::base_domain(&links::host(&link.url))]
    } else {
        link.site.domains().iter().map(ToString::to_string).collect()
    }
}

/// Writes a Netscape cookie file with only the site's cookies.
pub fn write_site(src: &Path, dst: &Path, site: Site) -> io::Result<()> {
    write_domain(src, dst, site.domains())
}

/// What `Files.write(path, lines)` ends each line with.
const LINE_SEPARATOR: &str = if cfg!(windows) { "\r\n" } else { "\n" };

/// Writes a Netscape cookie file with only the cookies of these domains (and their subdomains).
pub fn write_domain<S: AsRef<str>>(src: &Path, dst: &Path, domains: &[S]) -> io::Result<()> {
    let text = fs::read_to_string(src)?; // invalid UTF-8 fails, as Files.readAllLines does
    let mut out = String::from("# Netscape HTTP Cookie File");
    out.push_str(LINE_SEPARATOR);
    for line in jre::lines(&text) {
        if is_cookie_line(line) && line_in(line, domains) {
            out.push_str(line);
            out.push_str(LINE_SEPARATOR);
        }
    }
    fs::write(dst, out)
}

/// True if a Netscape cookie line belongs to one of the domains (or any subdomain).
pub fn line_in<S: AsRef<str>>(line: &str, domains: &[S]) -> bool {
    let mut domain = line.split('\t').next().unwrap_or("").to_lowercase();
    if let Some(rest) = domain.strip_prefix("#httponly_") {
        domain = rest.to_string();
    }
    if let Some(rest) = domain.strip_prefix('.') {
        domain = rest.to_string();
    }
    domains.iter().any(|d| is_domain_or_sub(&domain, d.as_ref()))
}

/// True if the host is the domain or one of its subdomains ("m.youtube.com" for "youtube.com", not
/// "notyoutube.com").
pub(crate) fn is_domain_or_sub(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// A cookie line (not a comment, except the "#HttpOnly_" prefix browsers use).
pub fn is_cookie_line(line: &str) -> bool {
    !jre::is_blank(line)
        && (!line.starts_with('#') || line.starts_with("#HttpOnly_"))
        && line.find('\t').is_some_and(|i| i > 0)
}

/// True if the file holds at least one cookie of these domains.
pub fn has_domain_cookies<S: AsRef<str>>(file: &Path, domains: &[S]) -> bool {
    match fs::read_to_string(file) {
        Ok(text) => jre::lines(&text).iter().any(|l| is_cookie_line(l) && line_in(l, domains)),
        Err(_) => false,
    }
}

/// The folder's *cookie*.txt files, newest first; None if it can't be listed.
fn cookie_files(dir: &Path) -> Option<Vec<PathBuf>> {
    let mut files: Vec<(i128, PathBuf)> = Vec::new();
    for entry in fs::read_dir(dir).ok()? {
        let Ok(entry) = entry else { continue };
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        // Java's glob "*.txt" ignores case on Windows only; then "cookie" in the lower-case name
        let lower = name.to_lowercase();
        #[expect(
            clippy::case_sensitive_file_extension_comparisons,
            reason = "Java's glob: case matters except on Windows"
        )]
        let txt = if cfg!(windows) { lower.ends_with(".txt") } else { name.ends_with(".txt") };
        if txt && lower.contains("cookie") {
            files.push((modified_time(&p), p));
        }
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.0)); // stable, newest first
    Some(files.into_iter().map(|(_, p)| p).collect())
}

fn lower_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Milliseconds since the epoch (Java compares `toMillis()`), 0 when unknown.
fn modified_time(p: &Path) -> i128 {
    fs::metadata(p).and_then(|m| m.modified()).map_or(0, |t| match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_millis() as i128,
        Err(e) => -(e.duration().as_millis() as i128),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::time::{Duration, SystemTime};

    const YT: &str = ".youtube.com\tTRUE\t/\tTRUE\t0\tSID\tyt-secret";
    const VIMEO: &str = "#HttpOnly_.vimeo.com\tTRUE\t/\tTRUE\t0\tvuid\tvimeo-secret";
    const NICO: &str = ".nicovideo.jp\tTRUE\t/\tTRUE\t0\tuser_session\tnico-secret";

    fn write(p: PathBuf, age: u64, lines: &[&str]) -> PathBuf {
        let mut text = String::new();
        for l in lines {
            text.push_str(l);
            text.push('\n');
        }
        fs::write(&p, text).unwrap();
        // higher = newer
        let t = SystemTime::UNIX_EPOCH + Duration::from_millis(1_700_000_000_000 + age * 1000);
        fs::File::options().write(true).open(&p).unwrap().set_modified(t).unwrap();
        p
    }

    fn read_lines(p: &Path) -> Vec<String> {
        jre::lines(&fs::read_to_string(p).unwrap()).iter().map(ToString::to_string).collect()
    }

    // CookiesTest.java
    #[test]
    fn cookies_test() {
        let tmp = TempDir::new("instatray-cookies-test");
        let dir = tmp.path();
        let yt = write(dir.join("www.youtube.com_cookies.txt"), 1, &[YT]);
        let general = write(dir.join("cookies.txt"), 2, &["# Netscape HTTP Cookie File", YT, VIMEO, NICO]);
        write(dir.join("netflix.com_cookies.txt"), 3, &[".netflix.com\tTRUE\t/\tTRUE\t0\tNID\tn"]);
        write(dir.join("notes.txt"), 4, &[VIMEO]);

        assert_eq!(find(dir, Site::YOUTUBE), Some(yt));
        assert_eq!(find(dir, Site::VIMEO), Some(general.clone()));
        assert_eq!(find(dir, Site::X), None); // netflix.com_… is not x.com
        assert_eq!(find(dir, Site::TIKTOK), None);
        assert_eq!(for_domain(dir, "nicovideo.jp"), Some(general.clone()));
        let nico = Link::new(Site::OTHER, "ytdl:Niconico:sm9".into(), "https://sp.nicovideo.jp/watch/sm9".into());
        assert_eq!(for_link(dir, &nico), Some(general.clone()));
        assert_eq!(find(&dir.join("nope"), Site::YOUTUBE), None);

        let out = dir.join("out.txt");
        write_site(&general, &out, Site::VIMEO).unwrap();
        assert_eq!(read_lines(&out), vec!["# Netscape HTTP Cookie File", VIMEO]);
        write_domain(&general, &out, &["youtube.com", "nicovideo.jp"]).unwrap();
        assert_eq!(read_lines(&out), vec!["# Netscape HTTP Cookie File", YT, NICO]);
        assert!(
            line_in("m.youtube.com\tFALSE\t/\tFALSE\t0\ta\tb", &["youtube.com"])
                && !line_in("notyoutube.com\tFALSE\t/\tFALSE\t0\ta\tb", &["youtube.com"])
        );
        assert!(Site::VIMEO.owns_cookie_line(VIMEO) && !Site::VIMEO.owns_cookie_line(YT));
    }
}
