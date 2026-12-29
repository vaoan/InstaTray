//! One reading of a pasted page (`links::page_videos`): what it plays itself (media), the players it embeds, and its
//! canonical address. Everything is collected in the order the page gives it, then resolved against the page's base
//! address; of a list of qualities of one video only the best stays.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::{Captures, NoExpand, Regex};

use crate::jre;
use crate::links::{self, PageVideos};

/// What ends a URL in a page's text (as a class's members): white space, quotes, angle brackets, parentheses.
const DELIMITERS: &str = r#"\s<>"'`()"#;
/// The extension of a video file or stream manifest, with its dot.
const VIDEO_FILE: &str = r"\.(?:mp4|m4v|mov|webm|m3u8|mpd)";

/// `pattern!(NAME, re | re_i | full, "java pattern")`: a pattern compiled on first use (`jre`), with the doc comments
/// written above it.
macro_rules! pattern {
    ($(#[$doc:meta])* $name:ident, $f:ident, $p:expr) => {
        $(#[$doc])*
        static $name: LazyLock<Regex> = LazyLock::new(|| jre::$f($p));
    };
}

pattern!(HTML_TAG, re_i, r"<(video|source|iframe|embed|meta|link|base)\b([^>]*)>");
pattern!(HTML_ATTR, re, r#"([\w:-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))"#);
pattern!(
    /// Java: `(?:https?:)?//[^D]+?\.(?:ext)(?:\?[^D]*)?(?=[D]|$)` with D = `DELIMITERS`. The lookahead becomes a
    /// consumed delimiter after group 1; no match can start with a delimiter, so the next search finds the same
    /// matches.
    MEDIA_URL,
    re_i,
    &format!(r"((?:https?:)?//[^{DELIMITERS}]+?{VIDEO_FILE}(?:\?[^{DELIMITERS}]*)?)(?:[{DELIMITERS}]|$)")
);
pattern!(JSON_VIDEO, re, r#""(contentUrl|embedUrl)"\s*:\s*"([^"]+)""#);
pattern!(
    /// Media paths relative to the page: "/media/clip.mp4", './v/index.m3u8'. Java's `/(?!/)[^D]+?` is `/[^D/][^D]*?`.
    RELATIVE_MEDIA,
    re_i,
    &format!(r#"["'](\.{{0,2}}/[^{DELIMITERS}/][^{DELIMITERS}]*?{VIDEO_FILE}(?:\?[^{DELIMITERS}]*)?)["']"#)
);
pattern!(
    /// Video attributes of any element: `data-video="…"`, `data-hls-src="…"`, `data-mp4="…"`.
    DATA_VIDEO_ATTR,
    re_i,
    r#"\sdata-(?:video|video-src|video-url|src-video|hls|hls-src|hls-url|dash|dash-src|mp4|stream|stream-url|stream-src)\s*=\s*(?:"([^"]*)"|'([^']*)')"#
);
pattern!(
    /// Player configs (JW Player, Clappr, custom ones): file: "…", hls: "…", videoUrl: "…".
    PLAYER_CONFIG_URL,
    re_i,
    r#"["']?(?:file|hls|hlsUrl|hls_url|dash|dashUrl|mp4|videoUrl|video_url|videoSrc|streamUrl|stream_url|manifestUrl|playbackUrl)["']?\s*:\s*["']((?:https?:)?/[^"'\s<>]+)["']"#
);
pattern!(
    /// Plyr players that wrap YouTube/Vimeo: `data-plyr-provider="youtube" data-plyr-embed-id="ID"` (either order).
    PLYR_EMBED,
    re_i,
    r#"<[^>]*?data-plyr-provider\s*=\s*["'](youtube|vimeo)["'][^>]*>|<[^>]*?data-plyr-embed-id[^>]*>"#
);
pattern!(PLYR_ATTRS, re_i, r#"data-plyr-(provider|embed-id)\s*=\s*["']([^"']+)["']"#);
pattern!(
    /// Quality lists of player configs: `sources: [{file: "…", label: "720p"}, …]` (Video.js, JW Player, Plyr).
    SOURCE_LIST, re_i, r#"["']?(?:sources|qualities|renditions|levels)["']?\s*:\s*\[([^\[\]]*)\]"#
);
pattern!(SOURCE_ENTRY, re, r"\{([^{}]*)\}");
pattern!(ENTRY_URL, re_i, r#"["']?(?:file|src|url)["']?\s*:\s*["']([^"']+)["']"#);
pattern!(ENTRY_QUALITY, re_i, r#"["']?(?:label|quality|res|height|size)["']?\s*:\s*["']?(\d{3,4})"#);
pattern!(
    /// Quality in a `<source>` attribute (Plyr size="720", res="1080", label="480p").
    ATTR_QUALITY, re, r"\d{3,4}"
);
pattern!(
    /// Files a page lists that are never video (JSON-LD contentUrl also names images, og:video can be a thumbnail).
    NOT_VIDEO,
    re_i,
    r"\.(?:jpe?g|png|gif|webp|avif|svg|ico|bmp|mp3|m4a|aac|ogg|wav|flac|css|js|json|pdf|vtt|srt)(?:[?#].*)?$"
);
pattern!(MANIFEST, full, r"(?i).*\.(?:m3u8|mpd)(?:\?.*)?");
pattern!(OG_VIDEO, full, r"og:video(?::url|:secure_url)?|twitter:player:stream");
pattern!(FULL_URL, full, r"(?i)(?:https?:)?//.+");
pattern!(ESCAPED_SLASH, re, r"(?i)\\u002f");
pattern!(ESCAPED_AMP, re, r"(?i)\\u0026");

/// A manifest holds every quality, so it beats any single one of a list.
const MANIFEST_RANK: i64 = 100000;

/// An address as the page wrote it (possibly relative), and whether the page plays it itself.
struct Found {
    media: bool,
    raw: String,
}

/// One entry of a quality list.
struct Source {
    raw: String,
    quality: i64,
}

/// A set that keeps the order things were added in (Java's `LinkedHashSet`).
#[derive(Default)]
struct Ordered {
    items: Vec<String>,
    seen: HashSet<String>,
}

impl Ordered {
    fn add(&mut self, s: String) {
        if self.seen.insert(s.clone()) {
            self.items.push(s);
        }
    }

    fn contains(&self, s: &str) -> bool {
        self.seen.contains(s)
    }

    fn remove_all(&mut self, other: &Ordered) {
        self.items.retain(|s| !other.seen.contains(s));
        self.seen.retain(|s| !other.seen.contains(s));
    }
}

#[derive(Default)]
struct PageScan {
    found: Vec<Found>,
    /// Each list names one video in several qualities.
    quality_lists: Vec<Vec<Source>>,
    /// The `<source>` tags with a quality of the `<video>` being read (an index into `quality_lists`).
    video_sources: Option<usize>,
    page: Option<String>,
    base: Option<String>,
}

fn each(pattern: &Regex, text: &str, mut take: impl FnMut(&Captures)) {
    for c in pattern.captures_iter(text) {
        take(&c);
    }
}

fn group(c: &Captures, i: usize) -> Option<String> {
    c.get(i).map(|m| m.as_str().to_string())
}

pub(crate) fn of(html: &str) -> PageVideos {
    // URLs inside scripts come JSON-escaped: "https:\/\/cdn\u002Fv.mp4"
    let text = html.replace("\\/", "/");
    let text = ESCAPED_SLASH.replace_all(&text, NoExpand("/")).into_owned();
    let text = ESCAPED_AMP.replace_all(&text, NoExpand("&")).into_owned();
    // configs inside attributes (Video.js data-setup) come with &quot; for quotes
    let json = text.replace("&quot;", "\"").replace("&#34;", "\"");
    let mut scan = PageScan::default();
    each(&HTML_TAG, &text, |m| {
        let tag = m.get(1).map_or_else(String::new, |g| g.as_str().to_lowercase());
        let attrs = attributes(m.get(2).map_or("", |g| g.as_str()));
        scan.tag(&tag, &attrs);
    });
    each(&DATA_VIDEO_ATTR, &text, |m| {
        let v = group(m, 1).or_else(|| group(m, 2)).unwrap_or_default();
        scan.media(v);
    });
    each(&PLYR_EMBED, &text, |m| scan.plyr(m.get(0).map_or("", |g| g.as_str())));
    each(&JSON_VIDEO, &json, |m| {
        let media = m.get(1).is_some_and(|g| g.as_str() == "contentUrl");
        scan.found.push(Found { media, raw: group(m, 2).unwrap_or_default() });
    });
    each(&SOURCE_LIST, &json, |m| scan.source_list(m.get(1).map_or("", |g| g.as_str())));
    each(&PLAYER_CONFIG_URL, &json, |m| scan.media(group(m, 1).unwrap_or_default()));
    each(&MEDIA_URL, &text, |m| scan.media(group(m, 1).unwrap_or_default()));
    each(&RELATIVE_MEDIA, &text, |m| scan.media(group(m, 1).unwrap_or_default()));
    scan.result()
}

fn attributes(in_tag: &str) -> HashMap<String, String> {
    let mut a = HashMap::new();
    for am in HTML_ATTR.captures_iter(in_tag) {
        let v = group(&am, 2).or_else(|| group(&am, 3)).or_else(|| group(&am, 4)).unwrap_or_default();
        a.entry(am[1].to_lowercase()).or_insert(v);
    }
    a
}

/// `a.getOrDefault("src", a.get("data-src"))`.
fn src(a: &HashMap<String, String>) -> Option<String> {
    a.get("src").or_else(|| a.get("data-src")).cloned()
}

impl PageScan {
    fn media(&mut self, raw: String) {
        self.found.push(Found { media: true, raw });
    }

    fn player(&mut self, raw: String) {
        self.found.push(Found { media: false, raw });
    }

    fn tag(&mut self, tag: &str, a: &HashMap<String, String>) {
        match tag {
            "base" => self.base = a.get("href").cloned(),
            "link" => {
                if a.get("rel").is_some_and(|r| r.eq_ignore_ascii_case("canonical")) {
                    self.page = a.get("href").cloned();
                }
            }
            "meta" => self.meta(a),
            "video" | "source" => self.video(tag, a),
            _ => {
                // iframe, embed
                if let Some(s) = src(a) {
                    self.player(s);
                }
            }
        }
    }

    fn meta(&mut self, a: &HashMap<String, String>) {
        let Some(content) = a.get("content").cloned() else {
            return;
        };
        let prop = a.get("property").or_else(|| a.get("name")).map_or_else(String::new, |p| p.to_lowercase());
        if prop == "og:url" && self.page.is_none() {
            self.page = Some(content);
        } else if OG_VIDEO.is_match(&prop) {
            self.media(content);
        } else if prop == "twitter:player" {
            self.player(content);
        }
    }

    fn video(&mut self, tag: &str, a: &HashMap<String, String>) {
        if tag == "video" {
            self.quality_lists.push(Vec::new());
            self.video_sources = Some(self.quality_lists.len() - 1);
        }
        let kind = a.get("type").map_or_else(String::new, |t| t.to_lowercase());
        if kind.starts_with("audio/") || kind.starts_with("image/") {
            return;
        }
        let Some(src) = src(a) else { return };
        let quality = ["size", "res", "label", "data-quality", "data-res", "height"]
            .iter()
            .find_map(|k| ATTR_QUALITY.find(a.get(*k)?))
            .map(|m| m.as_str().parse().unwrap_or(0)); // 3 or 4 ASCII digits: always a number
        match (tag, quality, self.video_sources) {
            ("source", Some(quality), Some(list)) => self.quality_lists[list].push(Source { raw: src, quality }),
            _ => self.media(src),
        }
    }

    fn plyr(&mut self, element: &str) {
        let mut a = HashMap::new();
        for pa in PLYR_ATTRS.captures_iter(element) {
            a.insert(pa[1].to_lowercase(), pa[2].to_string());
        }
        let provider = a.get("provider").map_or_else(String::new, |p| p.to_lowercase());
        let Some(id) = a.get("embed-id").cloned() else { return };
        if FULL_URL.is_match(&id) {
            self.player(id);
        } else if provider == "youtube" {
            self.player(format!("https://www.youtube.com/watch?v={id}"));
        } else if provider == "vimeo" {
            self.player(format!("https://vimeo.com/{id}"));
        }
    }

    fn source_list(&mut self, entries: &str) {
        let mut list = Vec::new();
        for e in SOURCE_ENTRY.captures_iter(entries) {
            let Some(u) = ENTRY_URL.captures(&e[1]) else { continue };
            let quality = ENTRY_QUALITY.captures(&e[1]).and_then(|q| q[1].parse().ok()).unwrap_or(0);
            list.push(Source { raw: u[1].to_string(), quality });
        }
        self.quality_lists.push(list);
    }

    fn result(self) -> PageVideos {
        let page_url = links::resolve_url(None, self.page.as_deref());
        let base_url = match &self.base {
            Some(b) => links::resolve_url(page_url.as_deref(), Some(b)),
            None => page_url.clone(),
        };
        let (mut best, mut worse) = (Ordered::default(), Ordered::default());
        for list in &self.quality_lists {
            keep_best(list, base_url.as_deref(), &mut best, &mut worse);
        }
        worse.remove_all(&best);
        let mut media = best;
        let mut players = Ordered::default();
        for f in &self.found {
            let Some(url) = links::resolve_url(base_url.as_deref(), Some(&f.raw)) else {
                continue;
            };
            if Some(&url) == page_url.as_ref() || worse.contains(&url) || NOT_VIDEO.is_match(&url) {
                continue;
            }
            if f.media {
                media.add(url);
            } else {
                players.add(url);
            }
        }
        players.remove_all(&media);
        PageVideos::new(links::best_qualities(&media.items), players.items, page_url)
    }
}

/// A quality list names one video: its best entry goes to `best`, the others to `worse`.
fn keep_best(list: &[Source], base_url: Option<&str>, best: &mut Ordered, worse: &mut Ordered) {
    let mut top: Option<String> = None;
    let mut top_rank = -1;
    for s in list {
        let Some(url) = links::resolve_url(base_url, Some(&s.raw)) else {
            continue;
        };
        if NOT_VIDEO.is_match(&url) {
            continue;
        }
        let rank = if MANIFEST.is_match(&url) { MANIFEST_RANK } else { s.quality };
        if let Some(t) = &top {
            worse.add(if rank > top_rank { t.clone() } else { url.clone() });
        }
        if rank > top_rank {
            top = Some(url);
            top_rank = rank;
        }
    }
    if let Some(t) = top {
        best.add(t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_configs_and_lists() {
        let html = r#"<html><head><base href="https://cdn.e.com/v/"><meta property="og:url" content="https://e.com/p">
            <meta property="og:video" content="https://e.com/thumb.jpg"></head><body>
            <div data-plyr-provider="youtube" data-plyr-embed-id="dQw4w9WgXcQ"></div>
            <script>var p = {sources: [{file: "low.mp4", label: "360p"}, {file: "hi.mp4", label: "1080p"}]};
            jwplayer().setup({file: "https:\/\/s.e.com\/x\/index.m3u8"});</script>
            <div data-hls-src="/live/a.m3u8"></div></body></html>"#;
        let pv = of(html);
        assert_eq!(pv.page.as_deref(), Some("https://e.com/p"));
        assert!(pv.media.contains(&"https://cdn.e.com/v/hi.mp4".to_string()), "{pv:?}");
        assert!(!pv.media.contains(&"https://cdn.e.com/v/low.mp4".to_string()), "{pv:?}");
        assert!(pv.media.contains(&"https://s.e.com/x/index.m3u8".to_string()), "{pv:?}");
        assert!(pv.media.contains(&"https://cdn.e.com/live/a.m3u8".to_string()), "{pv:?}");
        assert!(!pv.media.iter().any(|m| std::path::Path::new(m).extension().is_some_and(|e| e == "jpg")));
        assert_eq!(pv.players, vec!["https://www.youtube.com/watch?v=dQw4w9WgXcQ"]);
    }
}
