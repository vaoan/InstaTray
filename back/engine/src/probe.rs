//! Asks yt-dlp and gallery-dl (their Python packages, through each library's own interpreter) whether URLs no rule
//! knows are single videos/posts they can download: the catch-all sites `Site::OTHER`, `Site::OTHER_GALLERY` and
//! `Site::EMBED`. Answers are cached per URL (only complete ones).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufReader, Read};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use crate::cancel::Cancel;
use crate::jre;
use crate::link::Link;
use crate::links;
use crate::processes;
use crate::site::Site;

/// gallery-dl categories handled by OTHER_GALLERY: platforms where creators post their own work. Aggregators,
/// boorus, manga/doujin sites and file hosts that re-host others' work stay out on purpose.
pub const CREATOR_PLATFORMS: &[&str] = &[
    "500px",
    "artstation",
    "boosty",
    "cara",
    "cien",
    "fansly",
    "flickr",
    "foriio",
    "furaffinity",
    "inkbunny",
    "itaku",
    "lofter",
    "pexels",
    "pillowfort",
    "plurk",
    "poipiku",
    "postype",
    "skeb",
    "smugmug",
    "sofurry",
    "subscribestar",
    "vk",
    "vsco",
    "weasyl",
    "xfolio",
];

/// Asks yt-dlp which extractor takes each URL (the first suitable one, as yt-dlp itself picks). Accepted: working
/// extractors that return a single video, or "any" whose name doesn't say playlist/channel/etc. Prints
/// "ExtractorKey<TAB>id", "*" (only the Generic extractor would try it) or "-" per URL.
pub const YT_DLP_PROBE: &str = "import sys
from yt_dlp.extractor import gen_extractor_classes
ies = list(gen_extractor_classes())
lists = ('playlist', 'user', 'channel', 'tab', 'series', 'season', 'album', 'show', 'search', 'feed')
for url in sys.argv[1:]:
    ie = next((i for i in ies if i.suitable(url)), None)
    ok = (ie is not None and ie.ie_key() != 'Generic' and ie.working()
          and (ie._RETURN_TYPE == 'video'
               or ie._RETURN_TYPE == 'any' and not any(w in ie.ie_key().lower() for w in lists)))
    generic = ie is not None and ie.ie_key() == 'Generic'
    print(ie.ie_key() + '\\t' + str(ie.get_temp_id(url) or '') if ok else '*' if generic else '-', flush=True)
";

/// Asks gallery-dl whether each URL is a single post on one of the platforms in argv[1]. Prints category or "-".
pub const GALLERY_DL_PROBE: &str = "import sys
from gallery_dl import extractor
platforms = set(sys.argv[1].split(','))
posts = {'post', 'artwork', 'image', 'media', 'submission', 'work', 'article', 'video', 'wall-post'}
for url in sys.argv[2:]:
    try:
        ex = extractor.find(url)
    except Exception:
        ex = None
    ok = ex is not None and ex.category in platforms and ex.subcategory in posts
    print(ex.category if ok else '-', flush=True)
";

/// Longest a probe may take.
const PROBE_LIMIT: Duration = Duration::from_secs(20);

type PythonFor = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;
type Log = Box<dyn Fn(&str) + Send + Sync>;

pub struct Probe {
    python: PythonFor,
    environment: Vec<(String, String)>,
    log: Log,
    /// Library answers per URL; None = not supported. Only complete answers are cached.
    cache: Mutex<HashMap<String, Option<Link>>>,
    /// Unsupported URLs only yt-dlp's Generic extractor would try: EMBED links when asked for.
    generic_urls: Mutex<HashSet<String>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Probe {
    /// `python`: the Python interpreter that has a tool's package ("yt-dlp" or "gallery-dl" → its path, or None when
    /// missing); `shebang_python` reads it from a pip/Homebrew script. `environment`: variables put into the probes'
    /// environment (e.g. `Tools::environment`). `log`: receives a line when a probe fails.
    pub fn new(
        python: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
        environment: Vec<(String, String)>,
        log: impl Fn(&str) + Send + Sync + 'static,
    ) -> Probe {
        Probe {
            python: Box::new(python),
            environment,
            log: Box::new(log),
            cache: Mutex::new(HashMap::new()),
            generic_urls: Mutex::new(HashSet::new()),
        }
    }

    /// Catch-all links for the URLs: first whatever yt-dlp takes, then creator-platform posts gallery-dl takes; with
    /// `with_embeds`, also EMBED links for what only yt-dlp's Generic extractor would try. Blocks while the probes run
    /// (at most 20 s each); a cancel stops them (nothing is cached then).
    pub fn links(&self, urls: &[String], with_embeds: bool, cancel: &Cancel) -> Vec<Link> {
        let todo: Vec<String> = {
            let cache = lock(&self.cache);
            urls.iter().filter(|u| !cache.contains_key(*u)).cloned().collect()
        };
        if !todo.is_empty() {
            {
                let mut cache = lock(&self.cache);
                if cache.len() > 1000 {
                    cache.clear();
                    lock(&self.generic_urls).clear();
                }
            }
            let ytdl = self.run("yt-dlp", YT_DLP_PROBE, &[], &todo, cancel);
            let mut rest = Vec::new();
            for (i, url) in todo.iter().enumerate() {
                let r = ytdl.as_ref().map(|y| y[i].as_str()).unwrap_or("-");
                if r == "-" || r == "*" {
                    if r == "*" {
                        lock(&self.generic_urls).insert(url.clone());
                    }
                    rest.push(url.clone());
                    continue;
                }
                let f: Vec<&str> = r.splitn(2, '\t').collect();
                let id = match f.get(1) {
                    Some(id) if !jre::is_blank(id) => id.to_string(),
                    _ => jre::hex_hash(url),
                };
                let link = Link::new(Site::OTHER, format!("ytdl:{}:{id}", f[0]), url.clone());
                lock(&self.cache).insert(url.clone(), Some(link));
            }
            let gdl = if rest.is_empty() {
                Some(Vec::new())
            } else {
                self.run("gallery-dl", GALLERY_DL_PROBE, &[CREATOR_PLATFORMS.join(",")], &rest, cancel)
            };
            let gallery_link =
                |r: &str, url: &str| Link::new(Site::OTHER_GALLERY, format!("gdl:{r}:{url}"), url.to_string());
            if let (Some(gdl), Some(_)) = (&gdl, &ytdl) {
                let mut cache = lock(&self.cache);
                for (url, r) in rest.iter().zip(gdl) {
                    cache.insert(url.clone(), if r == "-" { None } else { Some(gallery_link(r, url)) });
                }
            }
            if let (Some(gdl), None) = (&gdl, &ytdl) {
                // yt-dlp couldn't answer: keep gallery-dl's hits, retry the rest later
                let mut cache = lock(&self.cache);
                for (url, r) in rest.iter().zip(gdl) {
                    if r != "-" {
                        cache.insert(url.clone(), Some(gallery_link(r, url)));
                    }
                }
            }
        }
        let cache = lock(&self.cache);
        let generic = lock(&self.generic_urls);
        let mut out = Vec::new();
        for u in urls {
            match cache.get(u) {
                Some(Some(l)) => out.push(l.clone()),
                Some(None) if with_embeds && generic.contains(u) => out.push(Link::new(
                    Site::EMBED,
                    format!("embed:{}:{}", links::host(u), jre::hex_hash(u)),
                    u.clone(),
                )),
                _ => {}
            }
        }
        out
    }

    /// Runs a probe script with the library's own Python; one output line per URL, or None if it failed.
    fn run(&self, tool: &str, script: &str, args: &[String], urls: &[String], cancel: &Cancel) -> Option<Vec<String>> {
        let py = (self.python)(tool)?;
        let mut argv = vec![py, "-I".to_string(), "-c".to_string(), script.to_string()];
        argv.extend(args.iter().cloned());
        argv.extend(urls.iter().cloned());
        let (child, stdout) = match processes::spawn_quiet(processes::command(&argv, &self.environment)) {
            Ok(s) => s,
            Err(e) => {
                (self.log)(&format!("Probe {tool} failed: {e}"));
                return None;
            }
        };
        let w = processes::watch(child, stdout, Some(PROBE_LIMIT), cancel, |o| {
            let mut r = BufReader::new(o);
            let mut lines = Vec::new();
            // readLine: "\n", "\r" or "\r\n" ends a line (an empty piece after "\r" is the "\n" of "\r\n")
            let mut after_cr = false;
            while let Some(l) = next_line(&mut r, &mut after_cr) {
                lines.push(jre::strip(&l).to_string());
            }
            lines
        });
        let exit = processes::exit_code(w.status);
        if w.stop.is_none() && exit == 0 && w.value.len() == urls.len() {
            return Some(w.value);
        }
        (self.log)(&format!("Probe {tool} failed (exit {exit}, {} answers)", w.value.len()));
        None
    }
}

/// `BufferedReader.readLine` over the probe's output.
fn next_line(r: &mut BufReader<&mut impl Read>, after_cr: &mut bool) -> Option<String> {
    use std::io::BufRead;
    let mut bytes = Vec::new();
    loop {
        let buf = r.fill_buf().ok()?;
        if buf.is_empty() {
            return (!bytes.is_empty()).then(|| String::from_utf8_lossy(&bytes).into_owned());
        }
        if *after_cr && bytes.is_empty() && buf[0] == b'\n' {
            r.consume(1);
            *after_cr = false;
            continue;
        }
        *after_cr = false;
        match buf.iter().position(|&b| b == b'\n' || b == b'\r') {
            Some(i) => {
                bytes.extend_from_slice(&buf[..i]);
                *after_cr = buf[i] == b'\r';
                r.consume(i + 1);
                return Some(String::from_utf8_lossy(&bytes).into_owned());
            }
            None => {
                let n = buf.len();
                bytes.extend_from_slice(buf);
                r.consume(n);
            }
        }
    }
}

/// The interpreter in a Python script's shebang (a Homebrew/pip tool's own venv), or None.
pub fn shebang_python(tool_path: Option<&str>) -> Option<String> {
    let real = fs::canonicalize(tool_path?).ok()?;
    let mut f = fs::File::open(real).ok()?;
    // Java's reader decodes a first block (8192 bytes) strictly: invalid UTF-8 in it fails the read
    let mut block = vec![0u8; 8192];
    let mut n = 0;
    while n < block.len() {
        match f.read(&mut block[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(_) => return None,
        }
    }
    block.truncate(n);
    let text = match std::str::from_utf8(&block) {
        Ok(t) => t,
        Err(e) if e.error_len().is_none() => std::str::from_utf8(&block[..e.valid_up_to()]).ok()?,
        Err(_) => return None,
    };
    let first = text.split(['\n', '\r']).next()?;
    let interpreter = jre::trim(first.strip_prefix("#!")?);
    processes::is_executable(Path::new(interpreter)).then(|| interpreter.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    // ProbeTest.java
    #[test]
    fn probe_test() {
        let tmp = TempDir::new("instatray-probe-test");
        let tool = tmp.path().join("yt-dlp");
        fs::write(&tool, "#!/bin/sh\necho hi\n").unwrap();
        let plain = tmp.path().join("plain");
        fs::write(&plain, "no shebang\n").unwrap();
        if cfg!(unix) {
            assert_eq!(shebang_python(tool.to_str()), Some("/bin/sh".to_string()));
        }
        assert_eq!(shebang_python(plain.to_str()), None);
        assert_eq!(shebang_python(None), None);

        let probe = Probe::new(|_| None, Vec::new(), |_| {});
        let urls = vec!["https://www.nicovideo.jp/watch/sm9".to_string()];
        assert_eq!(probe.links(&urls, true, &Cancel::new()), Vec::<Link>::new());
        assert!(CREATOR_PLATFORMS.contains(&"artstation") && !CREATOR_PLATFORMS.contains(&"kemono"));
    }

    /// A fake Python that answers like the scripts would: the cache, EMBED, the key's id and the URL hash.
    #[cfg(unix)]
    #[test]
    fn fake_libraries() {
        let tmp = TempDir::new("instatray-probe-fake");
        let py = crate::test_support::script(
            tmp.path(),
            "python",
            r#"shift 3
case "$1" in
  *,*) shift; for u in "$@"; do case "$u" in *artstation*) echo artstation;; *) echo -;; esac; done;;
  *) for u in "$@"; do case "$u" in *nico*) printf 'Niconico\tsm9\n';; *vid*) printf 'Vid\t\n';; *page*) echo '*';; *) echo -;; esac; done;;
esac
"#,
        );
        let py = py.to_string_lossy().to_string();
        let probe = Probe::new(move |_| Some(py.clone()), Vec::new(), |_| {});
        let urls: Vec<String> = [
            "https://nico.jp/watch/sm9",
            "https://vid.example/v/1",
            "https://www.artstation.com/artwork/x",
            "https://e.com/page",
            "https://e.com/none",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let got = probe.links(&urls, true, &Cancel::new());
        let keys: Vec<&str> = got.iter().map(|l| l.key.as_str()).collect();
        let vid_hash = jre::hex_hash("https://vid.example/v/1");
        let page_hash = jre::hex_hash("https://e.com/page");
        assert_eq!(
            keys,
            vec![
                "ytdl:Niconico:sm9".to_string(),
                format!("ytdl:Vid:{vid_hash}"),
                "gdl:artstation:https://www.artstation.com/artwork/x".to_string(),
                format!("embed:e.com:{page_hash}"),
            ]
        );
        assert_eq!(probe.links(&urls, false, &Cancel::new()).len(), 3);
        assert_eq!(got[2].site, Site::OTHER_GALLERY);
    }
}
