package instatray.core;

import java.net.URI;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.function.Function;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Finding supported links in text: single video/post URLs of the named sites ({@link #find}), other URLs worth
 * asking the libraries about ({@link #otherCandidates}, then {@link Probe}), and the videos of a pasted page's HTML
 * ({@link #pageVideos}).
 */
public final class Links {

    private Links() {
    }

    /**
     * How a supported link is recognized: only URLs of a single video/post are matched, never profiles,
     * channels or live pages, so copying a profile can't start hundreds of downloads.
     *
     * @param key the history key (site prefix + id) used to skip repeats
     * @param url the clean URL handed to the tool (tracking parameters dropped)
     */
    private record LinkRule(Site site, Pattern pattern, Function<Matcher, String> key, Function<Matcher, String> url) {}

    private static final String SUB = "(?:[a-z0-9-]+\\.)*"; // any subdomain: www., m., old., co. …

    private static LinkRule rule(Site site, String regex, Function<Matcher, String> key,
                                 Function<Matcher, String> url) {
        return new LinkRule(site, Pattern.compile(regex, Pattern.CASE_INSENSITIVE), key, url);
    }

    /** A query string or fragment, to the end. */
    private static final Pattern QUERY = Pattern.compile("[?#].*$");
    /** Punctuation that ends a sentence rather than the URL before it. */
    private static final Pattern TRAILING_PUNCTUATION = Pattern.compile("[.,;:!?)\\]}>]+$");
    private static final Pattern PATH_MARKS = Pattern.compile("[/?#]");
    private static final Pattern TRAILING_SLASHES = Pattern.compile("/+$");
    private static final Pattern UP_TO_LAST_SLASH = Pattern.compile("^.*/");
    private static final Pattern HTTP_URL = Pattern.compile("(?i)https?://.+");
    /** Any other scheme ("blob:", "data:", "mailto:"). */
    private static final Pattern SCHEME = Pattern.compile("(?i)[a-z][a-z0-9+.-]*:.*");
    private static final Pattern WWW = Pattern.compile("^www\\.");

    /** The matched URL without query string or fragment. */
    private static String clean(Matcher m) {
        return QUERY.matcher(m.group(0)).replaceFirst("");
    }

    private static final List<LinkRule> RULES = List.of(
            // Instagram reel / post / tv, with or without the user in the path, and kk/dd/ig mirrors
            // ("share" is not a user: /share/reel/<id> carries a share id, not the post's)
            rule(Site.INSTAGRAM, "https?://" + SUB + "(?:kk|dd|ig)?instagram\\.com/"
                            + "(?:(?!share/)[A-Za-z0-9_.]+/)?(reels?|p|tv)/([A-Za-z0-9_-]+)",
                    m -> "ig:" + m.group(2),
                    m -> "https://www.instagram.com/" + m.group(1).toLowerCase(Locale.ROOT).replace("reels", "reel")
                            + "/" + m.group(2) + "/"),
            // Instagram share links (the app's "Compartir"): /share/<id>, /share/reel/<id>, /share/p/<id>. They
            // redirect to the post; yt-dlp follows them, so the link goes as it is.
            rule(Site.INSTAGRAM, "https?://" + SUB + "instagram\\.com/share/(?:(?:reels?|p|tv|v)/)?([A-Za-z0-9_-]+)",
                    m -> "ig:s:" + m.group(1), Links::clean),
            // YouTube watch / shorts / live (finished) / embed, youtu.be
            rule(Site.YOUTUBE, "https?://(?:" + SUB + "youtube\\.com/(?:watch\\?(?:\\S*?&)?v=|shorts/|live/|embed/)"
                            + "|youtu\\.be/)([A-Za-z0-9_-]{11})",
                    m -> "yt:" + m.group(1), m -> "https://www.youtube.com/watch?v=" + m.group(1)),
            // TikTok video page and short links
            rule(Site.TIKTOK, "https?://" + SUB + "tiktok\\.com/@([A-Za-z0-9_.-]+)/video/(\\d+)",
                    m -> "tt:" + m.group(2), m -> "https://www.tiktok.com/@" + m.group(1) + "/video/" + m.group(2)),
            rule(Site.TIKTOK, "https?://(?:vm|vt)\\.tiktok\\.com/([A-Za-z0-9]+)",
                    m -> "tt:short:" + m.group(1), m -> clean(m) + "/"),
            rule(Site.TIKTOK, "https?://" + SUB + "tiktok\\.com/t/([A-Za-z0-9]+)",
                    m -> "tt:short:" + m.group(1), m -> clean(m) + "/"),
            // X / Twitter and fxtwitter / vxtwitter / fixupx mirrors
            rule(Site.X, "https?://" + SUB + "(?:x|twitter|fxtwitter|vxtwitter|fixupx|fixvx)\\.com/"
                            + "([A-Za-z0-9_]+)/status(?:es)?/(\\d+)",
                    m -> "x:" + m.group(2), m -> "https://x.com/" + m.group(1) + "/status/" + m.group(2)),
            // Twitch clips and past broadcasts (bare channel URLs are live and ignored on purpose)
            rule(Site.TWITCH,
                    "https?://(?:clips\\.twitch\\.tv/|" + SUB + "twitch\\.tv/[A-Za-z0-9_]+/clip/)([A-Za-z0-9_-]+)",
                    m -> "twclip:" + m.group(1), m -> "https://clips.twitch.tv/" + m.group(1)),
            rule(Site.TWITCH, "https?://" + SUB + "twitch\\.tv/videos/(\\d+)",
                    m -> "twvod:" + m.group(1), m -> "https://www.twitch.tv/videos/" + m.group(1)),
            // Reddit post, share link (/s/), redd.it and v.redd.it
            rule(Site.REDDIT, "https?://" + SUB + "reddit\\.com/r/([A-Za-z0-9_]+)/comments/([a-z0-9]+)",
                    m -> "rd:" + m.group(2),
                    m -> "https://www.reddit.com/r/" + m.group(1) + "/comments/" + m.group(2) + "/"),
            rule(Site.REDDIT, "https?://" + SUB + "reddit\\.com/r/[A-Za-z0-9_]+/s/([A-Za-z0-9]+)",
                    m -> "rd:s:" + m.group(1), Links::clean),
            rule(Site.REDDIT, "https?://v\\.redd\\.it/([a-z0-9]+)", m -> "rd:v:" + m.group(1), Links::clean),
            rule(Site.REDDIT, "https?://redd\\.it/([a-z0-9]+)", m -> "rd:" + m.group(1), Links::clean),
            // Facebook watch, reel, /videos/, share links and fb.watch
            rule(Site.FACEBOOK, "https?://" + SUB + "facebook\\.com/watch/?\\?(?:\\S*?&)?v=(\\d+)",
                    m -> "fb:" + m.group(1), m -> "https://www.facebook.com/watch/?v=" + m.group(1)),
            rule(Site.FACEBOOK, "https?://" + SUB + "facebook\\.com/reel/(\\d+)",
                    m -> "fb:" + m.group(1), m -> "https://www.facebook.com/reel/" + m.group(1)),
            rule(Site.FACEBOOK, "https?://" + SUB + "facebook\\.com/[A-Za-z0-9.]+/videos/(?:[^/\\s?#]+/)?(\\d+)",
                    m -> "fb:" + m.group(1), Links::clean),
            rule(Site.FACEBOOK, "https?://" + SUB + "facebook\\.com/share/[vr]/([A-Za-z0-9]+)",
                    m -> "fb:s:" + m.group(1), Links::clean),
            rule(Site.FACEBOOK, "https?://fb\\.watch/([A-Za-z0-9_-]+)", m -> "fb:w:" + m.group(1), Links::clean),
            // Pinterest pin (any country domain) and pin.it short links
            rule(Site.PINTEREST, "https?://" + SUB + "pinterest\\.[a-z]{2,3}(?:\\.[a-z]{2})?/pin/(\\d+)",
                    m -> "pin:" + m.group(1), m -> "https://www.pinterest.com/pin/" + m.group(1) + "/"),
            rule(Site.PINTEREST, "https?://pin\\.it/([A-Za-z0-9]+)", m -> "pin:s:" + m.group(1), Links::clean),
            // Bluesky post
            rule(Site.BLUESKY, "https?://bsky\\.app/profile/([^/\\s]+)/post/([a-z0-9]+)",
                    m -> "bsky:" + m.group(2), m -> "https://bsky.app/profile/" + m.group(1) + "/post/" + m.group(2)),
            // Kick clips (path or ?clip=) and past broadcasts; channel pages are live and ignored
            rule(Site.KICK, "https?://" + SUB + "kick\\.com/([A-Za-z0-9_-]+)(?:/clips/|\\?clip=)(clip_[A-Za-z0-9]+)",
                    m -> "kick:" + m.group(2), m -> "https://kick.com/" + m.group(1) + "/clips/" + m.group(2)),
            rule(Site.KICK, "https?://" + SUB + "kick\\.com/(?:video|[A-Za-z0-9_-]+/videos)/([0-9a-f-]{36})",
                    m -> "kick:" + m.group(1), Links::clean),
            // Vimeo video (optional private hash) and player embeds
            rule(Site.VIMEO, "https?://(?:www\\.|player\\.)?vimeo\\.com/(?:video/)?(\\d{5,})(?:/([0-9a-f]{6,}))?",
                    m -> "vimeo:" + m.group(1),
                    m -> "https://vimeo.com/" + m.group(1) + (m.group(2) != null ? "/" + m.group(2) : "")),
            // Dailymotion video and dai.ly
            rule(Site.DAILYMOTION, "https?://(?:" + SUB + "dailymotion\\.com/video/|dai\\.ly/)([a-z0-9]+)",
                    m -> "dm:" + m.group(1), m -> "https://www.dailymotion.com/video/" + m.group(1)),
            // Rumble video page and embed
            rule(Site.RUMBLE, "https?://" + SUB + "rumble\\.com/(v[a-z0-9]+)-[^\\s?#]*\\.html",
                    m -> "rumble:" + m.group(1), Links::clean),
            rule(Site.RUMBLE, "https?://" + SUB + "rumble\\.com/embed/(v[a-z0-9]+)",
                    m -> "rumble:" + m.group(1), m -> "https://rumble.com/embed/" + m.group(1) + "/"),
            // Streamable video (short id; site pages like /login are excluded)
            rule(Site.STREAMABLE, "https?://" + SUB + "streamable\\.com/(?:[eo]/)?"
                            + "(?!(?:login|signup|upload|settings|pricing|about|privacy|terms|blog|careers"
                            + "|documents?)\\b)"
                            + "([a-z0-9]{4,10})(?![a-z0-9/])",
                    m -> "streamable:" + m.group(1), m -> "https://streamable.com/" + m.group(1)),
            // Imgur post, gallery, album or direct video file
            rule(Site.IMGUR, "https?://(?:i\\.)?imgur\\.com/(?:(?:gallery|a|t/[a-z0-9_]+)/)?"
                            + "(?!(?:upload|signin|register|user|search|hot|new|top|about|privacy|rules)\\b)"
                            + "([A-Za-z0-9]{5,8})(?:\\.(?:mp4|gifv|webm))?(?![A-Za-z0-9/])",
                    m -> "imgur:" + m.group(1), Links::clean),
            // 9GAG post
            rule(Site.NINEGAG, "https?://" + SUB + "9gag\\.com/gag/([A-Za-z0-9]+)",
                    m -> "9gag:" + m.group(1), m -> "https://9gag.com/gag/" + m.group(1)),
            // Tumblr post: blog.tumblr.com/post/ID or tumblr.com/blog/ID
            rule(Site.TUMBLR, "https?://([a-z0-9-]+)\\.tumblr\\.com/post/(\\d+)",
                    m -> "tumblr:" + m.group(2), m -> "https://" + m.group(1) + ".tumblr.com/post/" + m.group(2)),
            rule(Site.TUMBLR, "https?://(?:www\\.)?tumblr\\.com/([a-z0-9-]+)/(\\d+)",
                    m -> "tumblr:" + m.group(2), m -> "https://" + m.group(1) + ".tumblr.com/post/" + m.group(2)),
            // LinkedIn post (the only URL form yt-dlp supports)
            rule(Site.LINKEDIN, "https?://" + SUB + "linkedin\\.com/posts/[^\\s?#/]*?-(\\d{15,})-[A-Za-z0-9_-]{2,}",
                    m -> "li:" + m.group(1), Links::clean),
            // Snapchat public Spotlight
            rule(Site.SNAPCHAT, "https?://" + SUB + "snapchat\\.com/spotlight/([A-Za-z0-9_-]+)",
                    m -> "snap:" + m.group(1), Links::clean),
            // Bilibili video (BV / av ids) and b23.tv short links
            rule(Site.BILIBILI, "https?://" + SUB + "bilibili\\.com/video/(BV[A-Za-z0-9]+|av\\d+)",
                    m -> "bili:" + m.group(1), m -> "https://www.bilibili.com/video/" + m.group(1) + "/"),
            rule(Site.BILIBILI, "https?://b23\\.tv/([A-Za-z0-9]+)", m -> "bili:s:" + m.group(1), Links::clean),
            // Newgrounds movie
            rule(Site.NEWGROUNDS, "https?://" + SUB + "newgrounds\\.com/portal/view/(\\d+)",
                    m -> "ng:" + m.group(1), m -> "https://www.newgrounds.com/portal/view/" + m.group(1)),
            // Iwara video
            rule(Site.IWARA, "https?://" + SUB + "iwara\\.tv/video/([A-Za-z0-9]+)",
                    m -> "iwara:" + m.group(1), m -> "https://www.iwara.tv/video/" + m.group(1)),
            // Patreon post (only what the account in the cookies can see)
            rule(Site.PATREON, "https?://" + SUB + "patreon\\.com/posts/(?:[A-Za-z0-9-]*-)?(\\d+)",
                    m -> "patreon:" + m.group(1), Links::clean),
            // Weibo post (desktop and mobile)
            rule(Site.WEIBO, "https?://(?:www\\.)?weibo\\.com/\\d+/([A-Za-z0-9]+)",
                    m -> "weibo:" + m.group(1), Links::clean),
            rule(Site.WEIBO, "https?://m\\.weibo\\.cn/(?:detail|status)/(\\d+)",
                    m -> "weibo:" + m.group(1), Links::clean),
            // Pixiv artwork (ugoira animations are converted to mp4)
            rule(Site.PIXIV, "https?://" + SUB + "pixiv\\.net/(?:[a-z]{2}/)?(?:artworks|i)/(\\d+)",
                    m -> "px:" + m.group(1), m -> "https://www.pixiv.net/artworks/" + m.group(1)),
            rule(Site.PIXIV, "https?://" + SUB + "pixiv\\.net/member_illust\\.php\\?\\S*?illust_id=(\\d+)",
                    m -> "px:" + m.group(1), m -> "https://www.pixiv.net/artworks/" + m.group(1)),
            // pixiv FANBOX post (creator.fanbox.cc or fanbox.cc/@creator)
            rule(Site.FANBOX, "https?://(?:[a-z0-9-]+\\.fanbox\\.cc|(?:www\\.)?fanbox\\.cc/@[a-z0-9_-]+)/posts/(\\d+)",
                    m -> "fanbox:" + m.group(1), Links::clean),
            // Fantia post
            rule(Site.FANTIA, "https?://(?:www\\.)?fantia\\.jp/posts/(\\d+)",
                    m -> "fantia:" + m.group(1), m -> "https://fantia.jp/posts/" + m.group(1)),
            // DeviantArt deviation (slug ends with the numeric id)
            rule(Site.DEVIANTART, "https?://(?:www\\.)?deviantart\\.com/[A-Za-z0-9_-]+/art/[A-Za-z0-9_-]*?(\\d{6,})",
                    m -> "da:" + m.group(1), Links::clean),
            // Misskey note
            rule(Site.MISSKEY, "https?://misskey\\.io/notes/([a-z0-9]+)", m -> "mk:" + m.group(1), Links::clean),
            // Mastodon status on the instances gallery-dl knows
            rule(Site.MASTODON, "https?://(mastodon\\.social|pawoo\\.net)/@[A-Za-z0-9_]+/(\\d+)",
                    m -> "masto:" + m.group(1) + ":" + m.group(2), Links::clean));

    /** Most unknown URLs returned per text by {@link #otherCandidates}. */
    public static final int MAX_CANDIDATES = 5;
    private static final Pattern ANY_URL = Pattern.compile("https?://[^\\s<>\"'`]+", Pattern.CASE_INSENSITIVE);
    private static final Pattern URL_HOST =
            Pattern.compile("^https?://(?:[^@/?#]*@)?([^/?#:]+)", Pattern.CASE_INSENSITIVE);

    /** Every link of a named site in the text, once each (by key), in rule order. */
    public static List<Link> find(String text) {
        List<Link> links = new ArrayList<>();
        Set<String> seen = new HashSet<>();
        for (LinkRule r : RULES) {
            Matcher m = r.pattern().matcher(text);
            while (m.find()) {
                String key = r.key().apply(m);
                if (seen.add(key)) links.add(new Link(r.site(), key, r.url().apply(m)));
            }
        }
        return links;
    }

    /**
     * URLs in the text that no rule matched and that don't belong to a known site (their profiles, channels and
     * live pages must stay ignored), skipping bare home pages. These are the ones worth asking the libraries about.
     */
    public static List<String> otherCandidates(String text) {
        List<String> out = new ArrayList<>();
        Matcher m = ANY_URL.matcher(text);
        while (m.find() && out.size() < MAX_CANDIDATES) {
            String url = TRAILING_PUNCTUATION.matcher(m.group()).replaceFirst("");
            String host = host(url);
            if (host.isEmpty() || out.contains(url)) continue;
            if (RULES.stream().anyMatch(r -> r.pattern().matcher(url).find())) continue;
            if (Site.named().stream().anyMatch(s -> s.ownsHost(host))) continue;
            if (isHomePage(url)) continue;
            out.add(url);
        }
        return out;
    }

    /** A bare home page: nothing but "/", "?" or "#" after the host ("https://example.com/"). */
    private static boolean isHomePage(String url) {
        Matcher m = URL_HOST.matcher(url);
        return m.find() && PATH_MARKS.matcher(url.substring(m.end(1))).replaceAll("").isEmpty();
    }

    /** The short id shown to people: "dQw4w9WgXcQ" for "yt:dQw4w9WgXcQ", the post's last path segment for gdl keys. */
    public static String shortKey(String key) {
        boolean gallery = key.startsWith("gdl:");
        if (!gallery && !key.startsWith("ytdl:") && !key.startsWith("embed:")) {
            return key.substring(key.indexOf(':') + 1);
        }
        String rest = key.split(":", 3)[2]; // the id, or the post URL for gdl
        if (!gallery) return rest;
        // gdl: last path segment of the post URL
        String path = TRAILING_SLASHES.matcher(QUERY.matcher(rest).replaceFirst("")).replaceFirst("");
        return UP_TO_LAST_SLASH.matcher(path).replaceFirst("");
    }

    /**
     * Video URLs found in a pasted page (its HTML source, or the HTML flavor of a rich copy), best first.
     * {@code media}: what the page itself plays (video/source tags, og:video, JSON-LD contentUrl, .mp4/.m3u8/.mpd
     * URLs); {@code players}: embedded players (iframes, JSON-LD embedUrl); {@code page}: canonical URL or null.
     */
    public record PageVideos(List<String> media, List<String> players, String page) {
        public boolean isEmpty() {
            return media.isEmpty() && players.isEmpty() && page == null;
        }
    }

    private static final Pattern HTML_SOURCE =
            Pattern.compile("<(?:!doctype\\s+html|html|head|body|video|iframe|meta)\\b", Pattern.CASE_INSENSITIVE);
    /** True if the text is HTML source rather than plain text with links. */
    public static boolean looksLikeHtml(String text) {
        return HTML_SOURCE.matcher(text).find();
    }

    public static PageVideos pageVideos(String html) {
        return PageScan.of(html);
    }

    /** Same video in several qualities: ".../clip_720p.mp4" vs ".../clip_1080p.mp4". */
    private static final Pattern URL_QUALITY =
            Pattern.compile("(?<=[/_.=-])(2160|1440|1080|720|540|480|360|240|144)p?(?=[/_.&-]|$)",
                    Pattern.CASE_INSENSITIVE);

    /** Of URLs that differ only by a quality token (clip_720p.mp4, clip_1080p.mp4), keeps the highest one. */
    public static List<String> bestQualities(Collection<String> urls) {
        Map<String, String> byVideo = new LinkedHashMap<>();
        Map<String, Integer> rank = new HashMap<>();
        for (String url : urls) {
            Matcher q = URL_QUALITY.matcher(url);
            int r = 0;
            while (q.find()) r = Integer.parseInt(q.group(1));
            String video = URL_QUALITY.matcher(url).replaceAll("Q");
            if (!byVideo.containsKey(video) || r > rank.get(video)) {
                byVideo.put(video, url);
                rank.put(video, r);
            }
        }
        return new ArrayList<>(byVideo.values());
    }

    /** Absolute http(s) URL for an attribute value (entities decoded), or null (blob:, data:, unresolvable). */
    public static String resolveUrl(String base, String value) {
        if (value == null) return null;
        String v = value.trim().replace("&amp;", "&").replace("&#38;", "&").replace("&#x2F;", "/")
                .replace("&#47;", "/").replace("&quot;", "").replace(" ", "%20");
        if (v.startsWith("//")) v = "https:" + v;
        if (HTTP_URL.matcher(v).matches()) return v;
        if (v.isEmpty() || SCHEME.matcher(v).matches() || base == null) return null;
        try {
            String r = URI.create(base).resolve(v).toString();
            return HTTP_URL.matcher(r).matches() ? r : null;
        } catch (IllegalArgumentException e) {
            return null;
        }
    }

    /** Lower-case host without "www.", or "" if the text isn't a URL. */
    public static String host(String url) {
        Matcher m = URL_HOST.matcher(url);
        return m.find() ? WWW.matcher(m.group(1).toLowerCase(Locale.ROOT)).replaceFirst("") : "";
    }

    /** Labels that, under a two-letter country code, are part of the registrable domain ("bbc.co.uk", "nhk.or.jp"). */
    private static final Set<String> SECOND_LEVEL =
            Set.of("co", "com", "net", "org", "ac", "gov", "edu", "ne", "or", "go");

    /** Registrable domain: "nicovideo.jp" for "sp.nicovideo.jp", "bbc.co.uk" for "www.bbc.co.uk". */
    public static String baseDomain(String host) {
        String[] l = host.split("\\.");
        if (l.length < 3) return host;
        boolean secondLevel = l[l.length - 1].length() == 2
                && SECOND_LEVEL.contains(l[l.length - 2]);
        int keep = secondLevel ? 3 : 2;
        return String.join(".", Arrays.copyOfRange(l, l.length - keep, l.length));
    }
}
