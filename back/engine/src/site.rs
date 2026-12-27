//! The supported sites: which engine downloads them, the yt-dlp file name template, how their cookie files are named
//! and which domains their cookies belong to. Two catch-alls take any other URL the libraries accept (`OTHER` for
//! yt-dlp, `OTHER_GALLERY` for gallery-dl on creator platforms) and `EMBED` pages only yt-dlp's Generic extractor
//! takes; see `probe`.

use crate::cookies;
use crate::engine::Engine;

#[expect(non_camel_case_types, reason = "SCREAMING names, as Java's enum")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Site {
    INSTAGRAM,
    YOUTUBE,
    TIKTOK,
    X,
    TWITCH,
    REDDIT,
    FACEBOOK,
    PINTEREST,
    BLUESKY,
    KICK,
    VIMEO,
    DAILYMOTION,
    RUMBLE,
    STREAMABLE,
    IMGUR,
    NINEGAG,
    TUMBLR,
    LINKEDIN,
    SNAPCHAT,
    BILIBILI,
    NEWGROUNDS,
    IWARA,
    PATREON,
    WEIBO,
    // gallery-dl sites: artists' own platforms (yt-dlp has no extractor for them)
    PIXIV,
    FANBOX,
    FANTIA,
    DEVIANTART,
    MISSKEY,
    MASTODON,
    // Catch-alls: any other single-video URL yt-dlp has an extractor for, and posts on the creator-owned
    // platforms gallery-dl knows (probe::CREATOR_PLATFORMS). Detected by asking the libraries (Probe)
    OTHER,
    OTHER_GALLERY,
    // Opt-in: pages only yt-dlp's Generic extractor takes, which looks for <video>/<source>, HLS/DASH manifests,
    // og:video and known player iframes in the HTML
    EMBED,
}

/// Template of the sites whose files are named after the video title.
const TITLED: &str = "%(title).80B_[%(id)s].%(ext)s";

struct Data {
    engine: Engine,
    label: &'static str,
    template: Option<&'static str>,
    cookie_keys: &'static [&'static str],
    domains: &'static [&'static str],
}

const fn yt(
    label: &'static str,
    template: &'static str,
    cookie_keys: &'static [&'static str],
    domains: &'static [&'static str],
) -> Data {
    Data { engine: Engine::YT_DLP, label, template: Some(template), cookie_keys, domains }
}

const fn gdl(label: &'static str, cookie_keys: &'static [&'static str], domains: &'static [&'static str]) -> Data {
    Data { engine: Engine::GALLERY_DL, label, template: None, cookie_keys, domains }
}

impl Site {
    /// Every site, in Java order.
    pub const ALL: &'static [Site] = &[
        Site::INSTAGRAM,
        Site::YOUTUBE,
        Site::TIKTOK,
        Site::X,
        Site::TWITCH,
        Site::REDDIT,
        Site::FACEBOOK,
        Site::PINTEREST,
        Site::BLUESKY,
        Site::KICK,
        Site::VIMEO,
        Site::DAILYMOTION,
        Site::RUMBLE,
        Site::STREAMABLE,
        Site::IMGUR,
        Site::NINEGAG,
        Site::TUMBLR,
        Site::LINKEDIN,
        Site::SNAPCHAT,
        Site::BILIBILI,
        Site::NEWGROUNDS,
        Site::IWARA,
        Site::PATREON,
        Site::WEIBO,
        Site::PIXIV,
        Site::FANBOX,
        Site::FANTIA,
        Site::DEVIANTART,
        Site::MISSKEY,
        Site::MASTODON,
        Site::OTHER,
        Site::OTHER_GALLERY,
        Site::EMBED,
    ];

    /// Every site except the catch-alls.
    const NAMED: &'static [Site] = {
        let (named, _) = Site::ALL.split_at(Site::ALL.len() - 3);
        named
    };

    pub fn values() -> &'static [Site] {
        Self::ALL
    }

    /// Every site except the catch-alls.
    pub fn named() -> &'static [Site] {
        Self::NAMED
    }

    fn data(self) -> Data {
        match self {
            Site::INSTAGRAM => yt(
                "Instagram",
                "%(channel,uploader|instagram)s_%(id)s_%(autonumber)02d.%(ext)s",
                &["instagram"],
                &["instagram.com"],
            ),
            Site::YOUTUBE => yt("YouTube", TITLED, &["youtube"], &["youtube.com"]),
            Site::TIKTOK => yt("TikTok", "%(uploader|tiktok)s_%(id)s.%(ext)s", &["tiktok"], &["tiktok.com"]),
            Site::X => yt("X", "%(uploader_id|x)s_%(id)s.%(ext)s", &["x.com", "twitter"], &["x.com", "twitter.com"]),
            Site::TWITCH => yt("Twitch", TITLED, &["twitch"], &["twitch.tv"]),
            Site::REDDIT => yt("Reddit", TITLED, &["reddit"], &["reddit.com", "redd.it"]),
            Site::FACEBOOK => {
                yt("Facebook", "%(uploader|facebook)s_%(id)s.%(ext)s", &["facebook"], &["facebook.com", "fb.watch"])
            }
            Site::PINTEREST => {
                yt("Pinterest", "pinterest_%(id)s.%(ext)s", &["pinterest"], &["pinterest.com", "pin.it"])
            }
            Site::BLUESKY => yt("Bluesky", "%(uploader_id|bluesky)s_%(id)s.%(ext)s", &["bsky"], &["bsky.app"]),
            Site::KICK => yt("Kick", TITLED, &["kick.com"], &["kick.com"]),
            Site::VIMEO => yt("Vimeo", TITLED, &["vimeo"], &["vimeo.com"]),
            Site::DAILYMOTION => yt("Dailymotion", TITLED, &["dailymotion"], &["dailymotion.com"]),
            Site::RUMBLE => yt("Rumble", TITLED, &["rumble"], &["rumble.com"]),
            Site::STREAMABLE => yt("Streamable", TITLED, &["streamable"], &["streamable.com"]),
            Site::IMGUR => yt("Imgur", "imgur_%(id)s.%(ext)s", &["imgur"], &["imgur.com"]),
            Site::NINEGAG => yt("9GAG", TITLED, &["9gag"], &["9gag.com"]),
            Site::TUMBLR => yt("Tumblr", "%(uploader_id|tumblr)s_%(id)s.%(ext)s", &["tumblr"], &["tumblr.com"]),
            Site::LINKEDIN => yt("LinkedIn", TITLED, &["linkedin"], &["linkedin.com"]),
            Site::SNAPCHAT => yt("Snapchat", "snapchat_%(id)s.%(ext)s", &["snapchat"], &["snapchat.com"]),
            Site::BILIBILI => yt("Bilibili", TITLED, &["bilibili"], &["bilibili.com"]),
            Site::NEWGROUNDS => yt("Newgrounds", TITLED, &["newgrounds"], &["newgrounds.com"]),
            Site::IWARA => yt("Iwara", TITLED, &["iwara"], &["iwara.tv"]),
            Site::PATREON => yt("Patreon", TITLED, &["patreon"], &["patreon.com"]),
            Site::WEIBO => yt("Weibo", "weibo_%(id)s.%(ext)s", &["weibo"], &["weibo.com", "weibo.cn"]),
            Site::PIXIV => gdl("Pixiv", &["pixiv"], &["pixiv.net"]),
            Site::FANBOX => gdl("FANBOX", &["fanbox"], &["fanbox.cc"]),
            Site::FANTIA => gdl("Fantia", &["fantia"], &["fantia.jp"]),
            Site::DEVIANTART => gdl("DeviantArt", &["deviantart"], &["deviantart.com"]),
            Site::MISSKEY => gdl("Misskey", &["misskey"], &["misskey.io"]),
            Site::MASTODON => gdl("Mastodon", &["mastodon", "pawoo"], &["mastodon.social", "pawoo.net"]),
            Site::OTHER => yt("Other sites", "%(extractor_key)s_%(title).70B_[%(id)s].%(ext)s", &[], &[]),
            Site::OTHER_GALLERY => gdl("Other sites", &[], &[]),
            Site::EMBED => yt("Embedded video", "%(webpage_url_domain)s_%(title).70B_[%(id)s].%(ext)s", &[], &[]),
        }
    }

    /// The Java constant's name ("`OTHER_GALLERY`"), as saved in jobs and settings.
    pub fn name(&self) -> &'static str {
        match self {
            Site::INSTAGRAM => "INSTAGRAM",
            Site::YOUTUBE => "YOUTUBE",
            Site::TIKTOK => "TIKTOK",
            Site::X => "X",
            Site::TWITCH => "TWITCH",
            Site::REDDIT => "REDDIT",
            Site::FACEBOOK => "FACEBOOK",
            Site::PINTEREST => "PINTEREST",
            Site::BLUESKY => "BLUESKY",
            Site::KICK => "KICK",
            Site::VIMEO => "VIMEO",
            Site::DAILYMOTION => "DAILYMOTION",
            Site::RUMBLE => "RUMBLE",
            Site::STREAMABLE => "STREAMABLE",
            Site::IMGUR => "IMGUR",
            Site::NINEGAG => "NINEGAG",
            Site::TUMBLR => "TUMBLR",
            Site::LINKEDIN => "LINKEDIN",
            Site::SNAPCHAT => "SNAPCHAT",
            Site::BILIBILI => "BILIBILI",
            Site::NEWGROUNDS => "NEWGROUNDS",
            Site::IWARA => "IWARA",
            Site::PATREON => "PATREON",
            Site::WEIBO => "WEIBO",
            Site::PIXIV => "PIXIV",
            Site::FANBOX => "FANBOX",
            Site::FANTIA => "FANTIA",
            Site::DEVIANTART => "DEVIANTART",
            Site::MISSKEY => "MISSKEY",
            Site::MASTODON => "MASTODON",
            Site::OTHER => "OTHER",
            Site::OTHER_GALLERY => "OTHER_GALLERY",
            Site::EMBED => "EMBED",
        }
    }

    /// The site with this exact name (`Site.valueOf`), or None.
    pub fn from_name(name: &str) -> Option<Site> {
        Self::ALL.iter().copied().find(|s| s.name() == name)
    }

    pub fn engine(&self) -> Engine {
        self.data().engine
    }

    /// The site's name ("YouTube"); the catch-alls have English descriptions ("Other sites").
    pub fn label(&self) -> &'static str {
        self.data().label
    }

    /// yt-dlp output template; None for gallery-dl sites (they use `fetch::GALLERY_DL_FILENAME`).
    pub fn template(&self) -> Option<&'static str> {
        self.data().template
    }

    /// The domains the site's cookies belong to (empty for the catch-alls: their domain comes from the URL).
    pub fn domains(&self) -> &'static [&'static str] {
        self.data().domains
    }

    /// What a cookie file's name has to contain to be this site's (Java keeps them private).
    pub fn cookie_keys(&self) -> &'static [&'static str] {
        self.data().cookie_keys
    }

    pub fn is_catch_all(&self) -> bool {
        matches!(self, Site::OTHER | Site::OTHER_GALLERY | Site::EMBED)
    }

    /// True if the host is this site's (domain or any subdomain).
    pub fn owns_host(&self, host: &str) -> bool {
        self.domains().iter().any(|d| host == *d || host.ends_with(&format!(".{d}")))
    }

    /// True if a Netscape cookie line belongs to this site (domain or any subdomain).
    pub fn owns_cookie_line(&self, line: &str) -> bool {
        cookies::line_in(line, self.domains())
    }

    /// True if a cookie file's lower-case name says it is this site's (e.g. "`www.youtube.com_cookies.txt`").
    pub fn matches_cookie_file(&self, lower_name: &str) -> bool {
        self.cookie_keys().iter().any(|k| {
            // keys with a dot are whole domains ("x.com", "kick.com"): they must start the file name,
            // so "netflix.com_cookies.txt" is not taken for X
            if k.contains('.') {
                // Java: name.matches("(?:www\\.)?" + quote(k) + ".*"), and '.' stops at line terminators
                let tail_ok = |tail: &str| !tail.contains(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']);
                let with_www = lower_name.strip_prefix("www.").and_then(|r| r.strip_prefix(k)).is_some_and(tail_ok);
                with_www || lower_name.strip_prefix(k).is_some_and(tail_ok)
            } else {
                lower_name.contains(k)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_leaves_out_catch_alls() {
        assert_eq!(Site::ALL.len(), 33);
        assert_eq!(Site::named().len(), 30);
        assert!(Site::named().iter().all(|s| !s.is_catch_all()));
        assert_eq!(Site::from_name("OTHER_GALLERY"), Some(Site::OTHER_GALLERY));
        assert_eq!(Site::from_name("other"), None);
        assert!(Site::ALL.iter().all(|s| Site::from_name(s.name()) == Some(*s)));
    }

    #[test]
    fn cookie_file_names() {
        assert!(Site::X.matches_cookie_file("x.com_cookies.txt"));
        assert!(Site::X.matches_cookie_file("www.x.com_cookies.txt"));
        assert!(!Site::X.matches_cookie_file("netflix.com_cookies.txt"));
        assert!(Site::X.matches_cookie_file("my-twitter-cookies.txt"));
        assert!(Site::YOUTUBE.matches_cookie_file("www.youtube.com_cookies.txt"));
        assert!(Site::YOUTUBE.owns_host("m.youtube.com") && !Site::YOUTUBE.owns_host("notyoutube.com"));
        assert_eq!(Site::PIXIV.template(), None);
        assert_eq!(Site::PIXIV.engine(), Engine::GALLERY_DL);
    }
}
