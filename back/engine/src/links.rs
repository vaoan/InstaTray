//! Finding supported links in text: single video/post URLs of the named sites (`find`), other URLs worth asking the
//! libraries about (`other_candidates`, then `Probe`), and the videos of a pasted page's HTML (`page_videos`).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::{Captures, Regex};

use crate::jre::{self, Uri};
use crate::link::Link;
use crate::page_scan;
use crate::site::Site;

/// One match of a rule: the matched text and its groups (None = the group took no part).
pub(crate) struct M {
    groups: Vec<Option<String>>,
}

impl M {
    /// Group i as Java's string concatenation shows it ("null" when it took no part).
    fn g(&self, i: usize) -> &str {
        self.groups.get(i).and_then(|g| g.as_deref()).unwrap_or("null")
    }

    fn opt(&self, i: usize) -> Option<&str> {
        self.groups.get(i).and_then(|g| g.as_deref())
    }
}

/// How a supported link is recognized: only URLs of a single video/post are matched, never profiles, channels or
/// live pages, so copying a profile can't start hundreds of downloads.
pub(crate) struct LinkRule {
    pub(crate) site: Site,
    pattern: Regex,
    /// The history key (site prefix + id) used to skip repeats.
    key: fn(&M) -> String,
    /// The clean URL handed to the tool (tracking parameters dropped).
    url: fn(&M) -> String,
    /// The Java pattern's lookarounds, which the regex crate lacks: where the match really ends, or None when Java's
    /// pattern doesn't match at this start (each check is argued next to its rule).
    check: Option<fn(&str, &Captures) -> Option<usize>>,
}

impl LinkRule {
    /// Every match in the text, as `Matcher.find()` loops over it.
    fn matches(&self, text: &str, mut each: impl FnMut(M) -> bool) {
        let mut pos = 0;
        while pos <= text.len() {
            let Some(c) = self.pattern.captures_at(text, pos) else {
                break;
            };
            let whole = c.get(0).expect("group 0");
            let end = match self.check {
                None => Some(whole.end()),
                Some(check) => check(text, &c),
            };
            match end {
                Some(e) => {
                    let mut groups: Vec<Option<String>> = c.iter().map(|g| g.map(|g| g.as_str().to_string())).collect();
                    groups[0] = Some(text[whole.start()..e].to_string());
                    if !each(M { groups }) {
                        return;
                    }
                    pos = if e > whole.start() { e } else { e + next_len(text, e) };
                }
                None => pos = whole.start() + next_len(text, whole.start()),
            }
        }
    }

    fn found_in(&self, text: &str) -> bool {
        let mut found = false;
        self.matches(text, |_| {
            found = true;
            false
        });
        found
    }
}

fn next_len(text: &str, at: usize) -> usize {
    text[at..].chars().next().map_or(1, char::len_utf8)
}

/// Any subdomain: www., m., old., co. …
const SUB: &str = r"(?:[a-z0-9-]+\.)*";

fn rule(site: Site, regex: &str, key: fn(&M) -> String, url: fn(&M) -> String) -> LinkRule {
    LinkRule { site, pattern: jre::re_i(regex), key, url, check: None }
}

fn checked(
    site: Site,
    regex: &str,
    key: fn(&M) -> String,
    url: fn(&M) -> String,
    check: fn(&str, &Captures) -> Option<usize>,
) -> LinkRule {
    LinkRule { check: Some(check), ..rule(site, regex, key, url) }
}

/// The matched URL without query string or fragment.
fn clean(m: &M) -> String {
    jre::cut_query(m.g(0))
}

fn char_at(text: &str, at: usize) -> Option<char> {
    text.get(at..).and_then(|t| t.chars().next())
}

/// Java's `(?![A-Za-z0-9/])` (the rules are case-insensitive).
fn alnum_or_slash_at(text: &str, at: usize) -> bool {
    char_at(text, at).is_some_and(|c| c.is_ascii_alphanumeric() || c == '/')
}

/// Java's `(?!(?:w1|w2|…)\b)` at `at`, case-insensitive: true when one of the words starts there as a whole word.
fn word_at(text: &str, at: usize, words: &[&str]) -> bool {
    let rest = &text[at..];
    words.iter().any(|w| {
        rest.len() >= w.len()
            && rest.is_char_boundary(w.len())
            && rest[..w.len()].eq_ignore_ascii_case(w)
            && !char_at(rest, w.len()).is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// Instagram's `(?:(?!share/)[A-Za-z0-9_.]+/)?`: the user segment can't be "share". The segment runs to the next
/// '/', so the only other way, skipping it, needs "reel/", "p/"… where "share/" is: no match at this start.
fn not_share(_: &str, c: &Captures) -> Option<usize> {
    match c.get(1) {
        Some(user) if user.as_str().eq_ignore_ascii_case("share") => None,
        _ => Some(c.get(0)?.end()),
    }
}

const STREAMABLE_PAGES: &[&str] = &[
    "login",
    "signup",
    "upload",
    "settings",
    "pricing",
    "about",
    "privacy",
    "terms",
    "blog",
    "careers",
    "documents",
    "document",
];

/// Streamable's `(?!(?:login|…)\b)([a-z0-9]{4,10})(?![a-z0-9/])`: the id is the whole alphanumeric run (a shorter
/// one is followed by an alphanumeric) and no site page; dropping the optional "e/" leaves a 1-char id: no match.
fn streamable_id(text: &str, c: &Captures) -> Option<usize> {
    let id = c.get(1)?;
    if word_at(text, id.start(), STREAMABLE_PAGES) || alnum_or_slash_at(text, id.end()) {
        return None;
    }
    Some(id.end())
}

const IMGUR_PAGES: &[&str] =
    &["upload", "signin", "register", "user", "search", "hot", "new", "top", "about", "privacy", "rules"];

/// Imgur's `(?!(?:upload|…)\b)([A-Za-z0-9]{5,8})(?:\.(?:mp4|gifv|webm))?(?![A-Za-z0-9/])`: the id is the whole run;
/// Java tries with the extension first, then without (the lookahead then sees the '.', which passes).
fn imgur_id(text: &str, c: &Captures) -> Option<usize> {
    let id = c.get(1)?;
    if word_at(text, id.start(), IMGUR_PAGES) || alnum_or_slash_at(text, id.end()) {
        return None;
    }
    match c.get(2) {
        Some(ext) if !alnum_or_slash_at(text, ext.end()) => Some(ext.end()),
        _ => Some(id.end()),
    }
}

pub(crate) static RULES: LazyLock<Vec<LinkRule>> = LazyLock::new(|| {
    vec![
        // Instagram reel / post / tv, with or without the user in the path, and kk/dd/ig mirrors
        // ("share" is not a user: /share/reel/<id> carries a share id, not the post's)
        checked(
            Site::INSTAGRAM,
            &format!(r"https?://{SUB}(?:kk|dd|ig)?instagram\.com/(?:([A-Za-z0-9_.]+)/)?(reels?|p|tv)/([A-Za-z0-9_-]+)"),
            |m| format!("ig:{}", m.g(3)),
            |m| format!("https://www.instagram.com/{}/{}/", m.g(2).to_lowercase().replace("reels", "reel"), m.g(3)),
            not_share,
        ),
        // Instagram share links (the app's "Compartir"): /share/<id>, /share/reel/<id>, /share/p/<id>. They
        // redirect to the post; yt-dlp follows them, so the link goes as it is.
        rule(
            Site::INSTAGRAM,
            &format!(r"https?://{SUB}instagram\.com/share/(?:(?:reels?|p|tv|v)/)?([A-Za-z0-9_-]+)"),
            |m| format!("ig:s:{}", m.g(1)),
            clean,
        ),
        // YouTube watch / shorts / live (finished) / embed, youtu.be
        rule(
            Site::YOUTUBE,
            &format!(
                r"https?://(?:{SUB}youtube\.com/(?:watch\?(?:\S*?&)?v=|shorts/|live/|embed/)|youtu\.be/)([A-Za-z0-9_-]{{11}})"
            ),
            |m| format!("yt:{}", m.g(1)),
            |m| format!("https://www.youtube.com/watch?v={}", m.g(1)),
        ),
        // TikTok video page and short links
        rule(
            Site::TIKTOK,
            &format!(r"https?://{SUB}tiktok\.com/@([A-Za-z0-9_.-]+)/video/(\d+)"),
            |m| format!("tt:{}", m.g(2)),
            |m| format!("https://www.tiktok.com/@{}/video/{}", m.g(1), m.g(2)),
        ),
        rule(
            Site::TIKTOK,
            r"https?://(?:vm|vt)\.tiktok\.com/([A-Za-z0-9]+)",
            |m| format!("tt:short:{}", m.g(1)),
            |m| format!("{}/", clean(m)),
        ),
        rule(
            Site::TIKTOK,
            &format!(r"https?://{SUB}tiktok\.com/t/([A-Za-z0-9]+)"),
            |m| format!("tt:short:{}", m.g(1)),
            |m| format!("{}/", clean(m)),
        ),
        // X / Twitter and fxtwitter / vxtwitter / fixupx mirrors
        rule(
            Site::X,
            &format!(
                r"https?://{SUB}(?:x|twitter|fxtwitter|vxtwitter|fixupx|fixvx)\.com/([A-Za-z0-9_]+)/status(?:es)?/(\d+)"
            ),
            |m| format!("x:{}", m.g(2)),
            |m| format!("https://x.com/{}/status/{}", m.g(1), m.g(2)),
        ),
        // Twitch clips and past broadcasts (bare channel URLs are live and ignored on purpose)
        rule(
            Site::TWITCH,
            &format!(r"https?://(?:clips\.twitch\.tv/|{SUB}twitch\.tv/[A-Za-z0-9_]+/clip/)([A-Za-z0-9_-]+)"),
            |m| format!("twclip:{}", m.g(1)),
            |m| format!("https://clips.twitch.tv/{}", m.g(1)),
        ),
        rule(
            Site::TWITCH,
            &format!(r"https?://{SUB}twitch\.tv/videos/(\d+)"),
            |m| format!("twvod:{}", m.g(1)),
            |m| format!("https://www.twitch.tv/videos/{}", m.g(1)),
        ),
        // Reddit post, share link (/s/), redd.it and v.redd.it
        rule(
            Site::REDDIT,
            &format!(r"https?://{SUB}reddit\.com/r/([A-Za-z0-9_]+)/comments/([a-z0-9]+)"),
            |m| format!("rd:{}", m.g(2)),
            |m| format!("https://www.reddit.com/r/{}/comments/{}/", m.g(1), m.g(2)),
        ),
        rule(
            Site::REDDIT,
            &format!(r"https?://{SUB}reddit\.com/r/[A-Za-z0-9_]+/s/([A-Za-z0-9]+)"),
            |m| format!("rd:s:{}", m.g(1)),
            clean,
        ),
        rule(Site::REDDIT, r"https?://v\.redd\.it/([a-z0-9]+)", |m| format!("rd:v:{}", m.g(1)), clean),
        rule(Site::REDDIT, r"https?://redd\.it/([a-z0-9]+)", |m| format!("rd:{}", m.g(1)), clean),
        // Facebook watch, reel, /videos/, share links and fb.watch
        rule(
            Site::FACEBOOK,
            &format!(r"https?://{SUB}facebook\.com/watch/?\?(?:\S*?&)?v=(\d+)"),
            |m| format!("fb:{}", m.g(1)),
            |m| format!("https://www.facebook.com/watch/?v={}", m.g(1)),
        ),
        rule(
            Site::FACEBOOK,
            &format!(r"https?://{SUB}facebook\.com/reel/(\d+)"),
            |m| format!("fb:{}", m.g(1)),
            |m| format!("https://www.facebook.com/reel/{}", m.g(1)),
        ),
        rule(
            Site::FACEBOOK,
            &format!(r"https?://{SUB}facebook\.com/[A-Za-z0-9.]+/videos/(?:[^/\s?#]+/)?(\d+)"),
            |m| format!("fb:{}", m.g(1)),
            clean,
        ),
        rule(
            Site::FACEBOOK,
            &format!(r"https?://{SUB}facebook\.com/share/[vr]/([A-Za-z0-9]+)"),
            |m| format!("fb:s:{}", m.g(1)),
            clean,
        ),
        rule(Site::FACEBOOK, r"https?://fb\.watch/([A-Za-z0-9_-]+)", |m| format!("fb:w:{}", m.g(1)), clean),
        // Pinterest pin (any country domain) and pin.it short links
        rule(
            Site::PINTEREST,
            &format!(r"https?://{SUB}pinterest\.[a-z]{{2,3}}(?:\.[a-z]{{2}})?/pin/(\d+)"),
            |m| format!("pin:{}", m.g(1)),
            |m| format!("https://www.pinterest.com/pin/{}/", m.g(1)),
        ),
        rule(Site::PINTEREST, r"https?://pin\.it/([A-Za-z0-9]+)", |m| format!("pin:s:{}", m.g(1)), clean),
        // Bluesky post
        rule(
            Site::BLUESKY,
            r"https?://bsky\.app/profile/([^/\s]+)/post/([a-z0-9]+)",
            |m| format!("bsky:{}", m.g(2)),
            |m| format!("https://bsky.app/profile/{}/post/{}", m.g(1), m.g(2)),
        ),
        // Kick clips (path or ?clip=) and past broadcasts; channel pages are live and ignored
        rule(
            Site::KICK,
            &format!(r"https?://{SUB}kick\.com/([A-Za-z0-9_-]+)(?:/clips/|\?clip=)(clip_[A-Za-z0-9]+)"),
            |m| format!("kick:{}", m.g(2)),
            |m| format!("https://kick.com/{}/clips/{}", m.g(1), m.g(2)),
        ),
        rule(
            Site::KICK,
            &format!(r"https?://{SUB}kick\.com/(?:video|[A-Za-z0-9_-]+/videos)/([0-9a-f-]{{36}})"),
            |m| format!("kick:{}", m.g(1)),
            clean,
        ),
        // Vimeo video (optional private hash) and player embeds
        rule(
            Site::VIMEO,
            r"https?://(?:www\.|player\.)?vimeo\.com/(?:video/)?(\d{5,})(?:/([0-9a-f]{6,}))?",
            |m| format!("vimeo:{}", m.g(1)),
            |m| match m.opt(2) {
                Some(hash) => format!("https://vimeo.com/{}/{hash}", m.g(1)),
                None => format!("https://vimeo.com/{}", m.g(1)),
            },
        ),
        // Dailymotion video and dai.ly
        rule(
            Site::DAILYMOTION,
            &format!(r"https?://(?:{SUB}dailymotion\.com/video/|dai\.ly/)([a-z0-9]+)"),
            |m| format!("dm:{}", m.g(1)),
            |m| format!("https://www.dailymotion.com/video/{}", m.g(1)),
        ),
        // Rumble video page and embed
        rule(
            Site::RUMBLE,
            &format!(r"https?://{SUB}rumble\.com/(v[a-z0-9]+)-[^\s?#]*\.html"),
            |m| format!("rumble:{}", m.g(1)),
            clean,
        ),
        rule(
            Site::RUMBLE,
            &format!(r"https?://{SUB}rumble\.com/embed/(v[a-z0-9]+)"),
            |m| format!("rumble:{}", m.g(1)),
            |m| format!("https://rumble.com/embed/{}/", m.g(1)),
        ),
        // Streamable video (short id; site pages like /login are excluded)
        checked(
            Site::STREAMABLE,
            &format!(r"https?://{SUB}streamable\.com/(?:[eo]/)?([a-z0-9]{{4,10}})"),
            |m| format!("streamable:{}", m.g(1)),
            |m| format!("https://streamable.com/{}", m.g(1)),
            streamable_id,
        ),
        // Imgur post, gallery, album or direct video file
        checked(
            Site::IMGUR,
            r"https?://(?:i\.)?imgur\.com/(?:(?:gallery|a|t/[a-z0-9_]+)/)?([A-Za-z0-9]{5,8})(\.(?:mp4|gifv|webm))?",
            |m| format!("imgur:{}", m.g(1)),
            clean,
            imgur_id,
        ),
        // 9GAG post
        rule(
            Site::NINEGAG,
            &format!(r"https?://{SUB}9gag\.com/gag/([A-Za-z0-9]+)"),
            |m| format!("9gag:{}", m.g(1)),
            |m| format!("https://9gag.com/gag/{}", m.g(1)),
        ),
        // Tumblr post: blog.tumblr.com/post/ID or tumblr.com/blog/ID
        rule(
            Site::TUMBLR,
            r"https?://([a-z0-9-]+)\.tumblr\.com/post/(\d+)",
            |m| format!("tumblr:{}", m.g(2)),
            |m| format!("https://{}.tumblr.com/post/{}", m.g(1), m.g(2)),
        ),
        rule(
            Site::TUMBLR,
            r"https?://(?:www\.)?tumblr\.com/([a-z0-9-]+)/(\d+)",
            |m| format!("tumblr:{}", m.g(2)),
            |m| format!("https://{}.tumblr.com/post/{}", m.g(1), m.g(2)),
        ),
        // LinkedIn post (the only URL form yt-dlp supports)
        rule(
            Site::LINKEDIN,
            &format!(r"https?://{SUB}linkedin\.com/posts/[^\s?#/]*?-(\d{{15,}})-[A-Za-z0-9_-]{{2,}}"),
            |m| format!("li:{}", m.g(1)),
            clean,
        ),
        // Snapchat public Spotlight
        rule(
            Site::SNAPCHAT,
            &format!(r"https?://{SUB}snapchat\.com/spotlight/([A-Za-z0-9_-]+)"),
            |m| format!("snap:{}", m.g(1)),
            clean,
        ),
        // Bilibili video (BV / av ids) and b23.tv short links
        rule(
            Site::BILIBILI,
            &format!(r"https?://{SUB}bilibili\.com/video/(BV[A-Za-z0-9]+|av\d+)"),
            |m| format!("bili:{}", m.g(1)),
            |m| format!("https://www.bilibili.com/video/{}/", m.g(1)),
        ),
        rule(Site::BILIBILI, r"https?://b23\.tv/([A-Za-z0-9]+)", |m| format!("bili:s:{}", m.g(1)), clean),
        // Newgrounds movie
        rule(
            Site::NEWGROUNDS,
            &format!(r"https?://{SUB}newgrounds\.com/portal/view/(\d+)"),
            |m| format!("ng:{}", m.g(1)),
            |m| format!("https://www.newgrounds.com/portal/view/{}", m.g(1)),
        ),
        // Iwara video
        rule(
            Site::IWARA,
            &format!(r"https?://{SUB}iwara\.tv/video/([A-Za-z0-9]+)"),
            |m| format!("iwara:{}", m.g(1)),
            |m| format!("https://www.iwara.tv/video/{}", m.g(1)),
        ),
        // Patreon post (only what the account in the cookies can see)
        rule(
            Site::PATREON,
            &format!(r"https?://{SUB}patreon\.com/posts/(?:[A-Za-z0-9-]*-)?(\d+)"),
            |m| format!("patreon:{}", m.g(1)),
            clean,
        ),
        // Weibo post (desktop and mobile)
        rule(Site::WEIBO, r"https?://(?:www\.)?weibo\.com/\d+/([A-Za-z0-9]+)", |m| format!("weibo:{}", m.g(1)), clean),
        rule(Site::WEIBO, r"https?://m\.weibo\.cn/(?:detail|status)/(\d+)", |m| format!("weibo:{}", m.g(1)), clean),
        // Pixiv artwork (ugoira animations are converted to mp4)
        rule(
            Site::PIXIV,
            &format!(r"https?://{SUB}pixiv\.net/(?:[a-z]{{2}}/)?(?:artworks|i)/(\d+)"),
            |m| format!("px:{}", m.g(1)),
            |m| format!("https://www.pixiv.net/artworks/{}", m.g(1)),
        ),
        rule(
            Site::PIXIV,
            &format!(r"https?://{SUB}pixiv\.net/member_illust\.php\?\S*?illust_id=(\d+)"),
            |m| format!("px:{}", m.g(1)),
            |m| format!("https://www.pixiv.net/artworks/{}", m.g(1)),
        ),
        // pixiv FANBOX post (creator.fanbox.cc or fanbox.cc/@creator)
        rule(
            Site::FANBOX,
            r"https?://(?:[a-z0-9-]+\.fanbox\.cc|(?:www\.)?fanbox\.cc/@[a-z0-9_-]+)/posts/(\d+)",
            |m| format!("fanbox:{}", m.g(1)),
            clean,
        ),
        // Fantia post
        rule(
            Site::FANTIA,
            r"https?://(?:www\.)?fantia\.jp/posts/(\d+)",
            |m| format!("fantia:{}", m.g(1)),
            |m| format!("https://fantia.jp/posts/{}", m.g(1)),
        ),
        // DeviantArt deviation (slug ends with the numeric id)
        rule(
            Site::DEVIANTART,
            r"https?://(?:www\.)?deviantart\.com/[A-Za-z0-9_-]+/art/[A-Za-z0-9_-]*?(\d{6,})",
            |m| format!("da:{}", m.g(1)),
            clean,
        ),
        // Misskey note
        rule(Site::MISSKEY, r"https?://misskey\.io/notes/([a-z0-9]+)", |m| format!("mk:{}", m.g(1)), clean),
        // Mastodon status on the instances gallery-dl knows
        rule(
            Site::MASTODON,
            r"https?://(mastodon\.social|pawoo\.net)/@[A-Za-z0-9_]+/(\d+)",
            |m| format!("masto:{}:{}", m.g(1), m.g(2)),
            clean,
        ),
    ]
});

/// Most unknown URLs returned per text by `other_candidates`.
pub const MAX_CANDIDATES: usize = 5;
static ANY_URL: LazyLock<Regex> = LazyLock::new(|| jre::re_i(r#"https?://[^\s<>"'`]+"#));
static URL_HOST: LazyLock<Regex> = LazyLock::new(|| jre::re_i(r"^https?://(?:[^@/?#]*@)?([^/?#:]+)"));

/// Every link of a named site in the text, once each (by key), in rule order.
pub fn find(text: &str) -> Vec<Link> {
    let mut links = Vec::new();
    let mut seen = HashSet::new();
    for r in RULES.iter() {
        r.matches(text, |m| {
            let key = (r.key)(&m);
            if seen.insert(key.clone()) {
                links.push(Link::new(r.site, key, (r.url)(&m)));
            }
            true
        });
    }
    links
}

/// URLs in the text that no rule matched and that don't belong to a known site (their profiles, channels and live
/// pages must stay ignored), skipping bare home pages. These are the ones worth asking the libraries about.
pub fn other_candidates(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for m in ANY_URL.find_iter(text) {
        if out.len() >= MAX_CANDIDATES {
            break;
        }
        let url = jre::strip_trailing_run(m.as_str(), |c| ".,;:!?)]}>".contains(c));
        let host = host(&url);
        if host.is_empty() || out.contains(&url) {
            continue;
        }
        if RULES.iter().any(|r| r.found_in(&url)) {
            continue;
        }
        if Site::named().iter().any(|s| s.owns_host(&host)) {
            continue;
        }
        if is_home_page(m.as_str(), &url, &host) {
            continue;
        }
        out.push(url);
    }
    out
}

/// Java: `url.substring(m.group().indexOf(host) + host.length()).replaceAll("[/?#]", "").isEmpty()`, in UTF-16
/// units. (indexOf is -1 when the URL's host has capitals, since `host` is lower-case: then the text from
/// `host.length() - 1` is looked at instead.)
fn is_home_page(matched: &str, url: &str, host: &str) -> bool {
    let m16: Vec<u16> = matched.encode_utf16().collect();
    let h16: Vec<u16> = host.encode_utf16().collect();
    let index = m16.windows(h16.len()).position(|w| w == h16.as_slice()).map_or(-1, |i| i as i64);
    let start = (index + h16.len() as i64).max(0) as usize;
    let u16s: Vec<u16> = url.encode_utf16().collect();
    let rest = u16s.get(start..).unwrap_or(&[]);
    rest.iter().all(|&c| c == '/' as u16 || c == '?' as u16 || c == '#' as u16)
}

/// The short id shown to people: "dQw4w9WgXcQ" for "yt:dQw4w9WgXcQ", the post's last path segment for gdl keys.
pub fn short_key(key: &str) -> String {
    if key.starts_with("ytdl:") || key.starts_with("embed:") {
        // (Java throws when such a key has fewer than 3 parts; here: what follows the prefix)
        let parts: Vec<&str> = key.splitn(3, ':').collect();
        return parts.get(2).or(parts.get(1)).unwrap_or(&"").to_string();
    }
    if key.starts_with("gdl:") {
        // last path segment of the post URL
        let parts: Vec<&str> = key.splitn(3, ':').collect();
        let url = parts.get(2).or(parts.get(1)).unwrap_or(&"");
        let no_query = jre::cut_query(url);
        let no_slash = jre::strip_trailing_run(&no_query, |c| c == '/');
        return jre::cut_through_last_slash(&no_slash);
    }
    match key.find(':') {
        Some(i) => key[i + 1..].to_string(),
        None => key.to_string(),
    }
}

/// Video URLs found in a pasted page (its HTML source, or the HTML flavor of a rich copy), best first.
/// `media`: what the page itself plays (video/source tags, og:video, JSON-LD contentUrl, .mp4/.m3u8/.mpd URLs);
/// `players`: embedded players (iframes, JSON-LD embedUrl); `page`: canonical URL or None.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PageVideos {
    pub media: Vec<String>,
    pub players: Vec<String>,
    pub page: Option<String>,
}

impl PageVideos {
    pub fn new(media: Vec<String>, players: Vec<String>, page: Option<String>) -> PageVideos {
        PageVideos { media, players, page }
    }

    pub fn is_empty(&self) -> bool {
        self.media.is_empty() && self.players.is_empty() && self.page.is_none()
    }
}

static HTML_SOURCE: LazyLock<Regex> =
    LazyLock::new(|| jre::re_i(r"<(?:!doctype\s+html|html|head|body|video|iframe|meta)\b"));

/// True if the text is HTML source rather than plain text with links.
pub fn looks_like_html(text: &str) -> bool {
    HTML_SOURCE.is_match(text)
}

pub fn page_videos(html: &str) -> PageVideos {
    page_scan::of(html)
}

/// Same video in several qualities: ".../`clip_720p.mp4`" vs ".../`clip_1080p.mp4`". Java's pattern,
/// `(?<=[/_.=-])(2160|1440|1080|720|540|480|360|240|144)p?(?=[/_.&-]|$)` (case-insensitive), has lookarounds the
/// regex crate lacks: the matches (start, end, number) found by hand, in `find()` order.
fn quality_tokens(url: &str) -> Vec<(usize, usize, u32)> {
    const NUMBERS: [&str; 9] = ["2160", "1440", "1080", "720", "540", "480", "360", "240", "144"];
    let b = url.as_bytes();
    let ends = jre::dollar_positions(url);
    let ahead_ok = |k: usize| k == b.len() || b"/_.&-".contains(&b[k]) || ends.contains(&k);
    let mut out = Vec::new();
    let mut i = 1;
    while i < b.len() {
        if b"/_.=-".contains(&b[i - 1]) {
            let hit = NUMBERS.iter().find_map(|n| {
                if !url[i..].starts_with(n) {
                    return None;
                }
                let j = i + n.len();
                if j < b.len() && (b[j] == b'p' || b[j] == b'P') && ahead_ok(j + 1) {
                    Some((j + 1, n))
                } else if ahead_ok(j) {
                    Some((j, n))
                } else {
                    None
                }
            });
            if let Some((end, n)) = hit {
                out.push((i, end, n.parse().unwrap_or(0)));
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Of URLs that differ only by a quality token (`clip_720p.mp4`, `clip_1080p.mp4`), keeps the highest one.
pub fn best_qualities(urls: &[String]) -> Vec<String> {
    let mut order: Vec<(String, String, u32)> = Vec::new(); // video, url, rank (LinkedHashMap order)
    let mut index: HashMap<String, usize> = HashMap::new();
    for url in urls {
        let tokens = quality_tokens(url);
        let rank = tokens.last().map_or(0, |t| t.2);
        let mut video = String::new();
        let mut last = 0;
        for &(s, e, _) in &tokens {
            video.push_str(&url[last..s]);
            video.push('Q');
            last = e;
        }
        video.push_str(&url[last..]);
        match index.get(&video) {
            None => {
                index.insert(video.clone(), order.len());
                order.push((video, url.clone(), rank));
            }
            Some(&k) if rank > order[k].2 => {
                order[k].1.clone_from(url);
                order[k].2 = rank;
            }
            _ => {}
        }
    }
    order.into_iter().map(|(_, url, _)| url).collect()
}

static HTTP_URL: LazyLock<Regex> = LazyLock::new(|| jre::full("(?i)https?://.+"));
static ANY_SCHEME: LazyLock<Regex> = LazyLock::new(|| jre::full("(?i)[a-z][a-z0-9+.-]*:.*"));

/// Absolute http(s) URL for an attribute value (entities decoded), or None (blob:, data:, unresolvable).
pub fn resolve_url(base: Option<&str>, value: Option<&str>) -> Option<String> {
    let value = value?;
    let mut v = jre::trim(value)
        .replace("&amp;", "&")
        .replace("&#38;", "&")
        .replace("&#x2F;", "/")
        .replace("&#47;", "/")
        .replace("&quot;", "")
        .replace(' ', "%20");
    if v.starts_with("//") {
        v = format!("https:{v}");
    }
    if HTTP_URL.is_match(&v) {
        return Some(v);
    }
    if v.is_empty() || ANY_SCHEME.is_match(&v) {
        return None;
    }
    let base = Uri::parse(base?)?;
    let r = base.resolve(&Uri::parse(&v)?).to_string();
    HTTP_URL.is_match(&r).then_some(r)
}

/// Lower-case host without "www.", or "" if the text isn't a URL.
pub fn host(url: &str) -> String {
    match URL_HOST.captures(url).and_then(|c| c.get(1)) {
        Some(h) => {
            let lower = h.as_str().to_lowercase();
            lower.strip_prefix("www.").map(str::to_string).unwrap_or(lower)
        }
        None => String::new(),
    }
}

/// Registrable domain: "nicovideo.jp" for "sp.nicovideo.jp", "bbc.co.uk" for "www.bbc.co.uk".
pub fn base_domain(host: &str) -> String {
    let mut l: Vec<&str> = host.split('.').collect();
    if !host.is_empty() {
        while l.last() == Some(&"") {
            l.pop(); // Java's split drops trailing empty strings
        }
    }
    if l.len() < 3 {
        return host.to_string();
    }
    let n = l.len();
    let second_level = l[n - 1].encode_utf16().count() == 2
        && ["co", "com", "net", "org", "ac", "gov", "edu", "ne", "or", "go"].contains(&l[n - 2]);
    let keep = if second_level { 3 } else { 2 };
    l[n - keep..].join(".")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(site: Site, key: &str, url: &str) -> Link {
        Link::new(site, key.to_string(), url.to_string())
    }

    // LinksTest.java
    #[test]
    fn links_test() {
        assert_eq!(
            find("mira esto https://youtu.be/dQw4w9WgXcQ?si=abc y nada más"),
            vec![link(Site::YOUTUBE, "yt:dQw4w9WgXcQ", "https://www.youtube.com/watch?v=dQw4w9WgXcQ")]
        );
        assert_eq!(
            find("https://www.instagram.com/reels/C1abc/?igsh=x"),
            vec![link(Site::INSTAGRAM, "ig:C1abc", "https://www.instagram.com/reel/C1abc/")]
        );
        assert_eq!(
            find("https://www.instagram.com/share/M9ATZovGJ?igsh=x"),
            vec![link(Site::INSTAGRAM, "ig:s:M9ATZovGJ", "https://www.instagram.com/share/M9ATZovGJ")]
        );
        assert_eq!(
            find("https://www.instagram.com/share/reel/BAbc_12"),
            vec![link(Site::INSTAGRAM, "ig:s:BAbc_12", "https://www.instagram.com/share/reel/BAbc_12")]
        );
        assert_eq!(find("https://fxtwitter.com/ana/status/123?s=20")[0].url, "https://x.com/ana/status/123");
        let pixiv = &find("https://www.pixiv.net/en/artworks/98765")[0];
        assert!(
            pixiv.site == Site::PIXIV && pixiv.site.engine() == crate::Engine::GALLERY_DL && pixiv.key == "px:98765"
        );
        assert_eq!(find("https://youtu.be/dQw4w9WgXcQ https://www.youtube.com/watch?v=dQw4w9WgXcQ").len(), 1);
        assert_eq!(
            find("https://www.youtube.com/@canal https://www.instagram.com/ana/ https://www.twitch.tv/streamer"),
            [] as [Link; 0]
        );

        assert_eq!(
            other_candidates(
                "https://www.nicovideo.jp/watch/sm9. https://youtu.be/dQw4w9WgXcQ https://www.youtube.com/@x https://example.com/"
            ),
            vec!["https://www.nicovideo.jp/watch/sm9"]
        );
        assert_eq!(short_key("yt:dQw4w9WgXcQ"), "dQw4w9WgXcQ");
        assert_eq!(short_key("ytdl:Niconico:sm9"), "sm9");
        assert_eq!(short_key("gdl:artstation:https://www.artstation.com/artwork/123/"), "123");
        assert_eq!(host("https://www.sp.nicovideo.jp/x"), "sp.nicovideo.jp");
        assert_eq!(base_domain("www.bbc.co.uk"), "bbc.co.uk");
        assert_eq!(base_domain("sp.nicovideo.jp"), "nicovideo.jp");
        assert_eq!(link(Site::OTHER, "ytdl:niconico:sm9", "u").label(), "Niconico");
        assert_eq!(link(Site::YOUTUBE, "yt:a", "u").label(), "YouTube");

        let html = "<html><head><link rel=\"canonical\" href=\"https://ejemplo.com/v/1\"></head><body>\
            <video><source src=\"/media/clip_720p.mp4\" size=\"720\"><source src=\"/media/clip_1080p.mp4\" size=\"1080\">\
            </video><iframe src=\"https://www.youtube.com/embed/dQw4w9WgXcQ\"></iframe></body></html>";
        assert!(looks_like_html(html) && !looks_like_html("https://youtu.be/x"));
        let pv = page_videos(html);
        assert_eq!(pv.media, vec!["https://ejemplo.com/media/clip_1080p.mp4"]);
        assert_eq!(pv.players, vec!["https://www.youtube.com/embed/dQw4w9WgXcQ"]);
        assert_eq!(pv.page.as_deref(), Some("https://ejemplo.com/v/1"));
    }

    #[test]
    fn lookaround_rules() {
        assert_eq!(find("https://streamable.com/abc123")[0].key, "streamable:abc123");
        assert_eq!(find("https://streamable.com/e/abc123")[0].url, "https://streamable.com/abc123");
        assert_eq!(
            find("https://streamable.com/login https://streamable.com/abcdefghijk https://streamable.com/abcd/x"),
            [] as [Link; 0]
        );
        assert_eq!(find("https://streamable.com/login_x")[0].key, "streamable:login"); // "_" is a word char
        assert_eq!(find("https://i.imgur.com/AbCdE12.mp4 ")[0].url, "https://i.imgur.com/AbCdE12.mp4");
        assert_eq!(find("https://i.imgur.com/AbCdE12.mp4x")[0].url, "https://i.imgur.com/AbCdE12");
        assert_eq!(find("https://imgur.com/gallery/AbCdE12")[0].key, "imgur:AbCdE12");
        assert_eq!(
            find("https://imgur.com/upload https://imgur.com/AbCdE1234 https://imgur.com/user/x"),
            [] as [Link; 0]
        );
        assert!(find("https://www.instagram.com/share/p/X1").iter().all(|l| l.key == "ig:s:X1"));
        assert_eq!(find("https://www.instagram.com/ana/reel/X1/")[0].key, "ig:X1");
    }

    #[test]
    fn qualities() {
        let urls: Vec<String> =
            ["https://c/v_720p.mp4", "https://c/v_1080p.mp4", "https://c/other.mp4", "https://c/v_360.mp4"]
                .iter()
                .map(ToString::to_string)
                .collect();
        assert_eq!(best_qualities(&urls), vec!["https://c/v_1080p.mp4", "https://c/other.mp4"]);
        assert_eq!(quality_tokens("a/720_1080p.mp4").len(), 2);
        assert_eq!(quality_tokens("a/7200.mp4"), []);
    }

    #[test]
    fn resolving() {
        let base = Some("https://e.com/a/b/page.html");
        assert_eq!(resolve_url(base, Some("../v.mp4")).as_deref(), Some("https://e.com/a/v.mp4"));
        assert_eq!(resolve_url(base, Some("/v.mp4")).as_deref(), Some("https://e.com/v.mp4"));
        assert_eq!(resolve_url(base, Some("//cdn.e.com/v.mp4")).as_deref(), Some("https://cdn.e.com/v.mp4"));
        assert_eq!(resolve_url(base, Some("blob:https://e.com/1")), None);
        assert_eq!(resolve_url(None, Some("/v.mp4")), None);
        assert_eq!(resolve_url(base, Some("a b|c.mp4")), None);
        assert_eq!(resolve_url(Some("https://e.com"), Some("v.mp4")).as_deref(), Some("https://e.com/v.mp4"));
    }
}
