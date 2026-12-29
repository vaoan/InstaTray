package instatray.core;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.function.Consumer;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.stream.Stream;

/**
 * One reading of a pasted page ({@link Links#pageVideos}): what it plays itself (media), the players it embeds, and
 * its canonical address. Everything is collected in the order the page gives it, then resolved against the page's
 * base address; of a list of qualities of one video only the best stays.
 */
final class PageScan {
    private static final Pattern HTML_TAG =
            Pattern.compile("<(video|source|iframe|embed|meta|link|base)\\b([^>]*)>", Pattern.CASE_INSENSITIVE);
    private static final Pattern HTML_ATTR =
            Pattern.compile("([\\w:-]+)\\s*=\\s*(?:\"([^\"]*)\"|'([^']*)'|([^\\s\"'>]+))");
    /** What ends a URL in a page's text (as a class's members): white space, quotes, angle brackets, parentheses. */
    private static final String DELIMITERS = "\\s<>\"'`()";
    /** The extension of a video file or stream manifest, with its dot. */
    private static final String VIDEO_FILE = "\\.(?:mp4|m4v|mov|webm|m3u8|mpd)";
    private static final Pattern MEDIA_URL = Pattern.compile("(?:https?:)?//[^" + DELIMITERS + "]+?" + VIDEO_FILE
            + "(?:\\?[^" + DELIMITERS + "]*)?(?=[" + DELIMITERS + "]|$)", Pattern.CASE_INSENSITIVE);
    private static final Pattern JSON_VIDEO = Pattern.compile("\"(contentUrl|embedUrl)\"\\s*:\\s*\"([^\"]+)\"");
    /** Media paths relative to the page: "/media/clip.mp4", './v/index.m3u8'. */
    private static final Pattern RELATIVE_MEDIA = Pattern.compile("[\"'](\\.{0,2}/(?!/)[^" + DELIMITERS + "]+?"
            + VIDEO_FILE + "(?:\\?[^" + DELIMITERS + "]*)?)[\"']", Pattern.CASE_INSENSITIVE);
    /** Video attributes of any element: data-video="…", data-hls-src="…", data-mp4="…". */
    private static final Pattern DATA_VIDEO_ATTR = Pattern.compile("\\sdata-(?:video|video-src|video-url|src-video|hls|"
            + "hls-src|hls-url|dash|dash-src|mp4|stream|stream-url|stream-src)\\s*=\\s*(?:\"([^\"]*)\"|'([^']*)')",
            Pattern.CASE_INSENSITIVE);
    /** Player configs (JW Player, Clappr, custom ones): file: "…", hls: "…", videoUrl: "…". */
    private static final Pattern PLAYER_CONFIG_URL = Pattern.compile("[\"']?(?:file|hls|hlsUrl|hls_url|dash|dashUrl|"
            + "mp4|videoUrl|video_url|videoSrc|streamUrl|stream_url|manifestUrl|playbackUrl)[\"']?\\s*:\\s*"
            + "[\"']((?:https?:)?/[^\"'\\s<>]+)[\"']", Pattern.CASE_INSENSITIVE);
    /** Plyr players that wrap YouTube/Vimeo: data-plyr-provider="youtube" data-plyr-embed-id="ID" (either order). */
    private static final Pattern PLYR_EMBED = Pattern.compile("<[^>]*?data-plyr-provider\\s*=\\s*"
            + "[\"'](youtube|vimeo)[\"'][^>]*>|<[^>]*?data-plyr-embed-id[^>]*>", Pattern.CASE_INSENSITIVE);
    private static final Pattern PLYR_ATTRS = Pattern.compile(
            "data-plyr-(provider|embed-id)\\s*=\\s*[\"']([^\"']+)[\"']", Pattern.CASE_INSENSITIVE);
    /** Quality lists of player configs: sources: [{file: "…", label: "720p"}, …] (Video.js, JW Player, Plyr). */
    private static final Pattern SOURCE_LIST = Pattern.compile(
            "[\"']?(?:sources|qualities|renditions|levels)[\"']?\\s*:\\s*\\[([^\\[\\]]*)\\]", Pattern.CASE_INSENSITIVE);
    private static final Pattern SOURCE_ENTRY = Pattern.compile("\\{([^{}]*)\\}");
    private static final Pattern ENTRY_URL =
            Pattern.compile("[\"']?(?:file|src|url)[\"']?\\s*:\\s*[\"']([^\"']+)[\"']", Pattern.CASE_INSENSITIVE);
    private static final Pattern ENTRY_QUALITY = Pattern.compile(
            "[\"']?(?:label|quality|res|height|size)[\"']?\\s*:\\s*[\"']?(\\d{3,4})", Pattern.CASE_INSENSITIVE);
    /** Quality in a {@code <source>} attribute (Plyr size="720", res="1080", label="480p"). */
    private static final Pattern ATTR_QUALITY = Pattern.compile("\\d{3,4}");
    /** Files a page lists that are never video (JSON-LD contentUrl also names images, og:video can be a thumbnail). */
    private static final Pattern NOT_VIDEO = Pattern.compile(
            "\\.(?:jpe?g|png|gif|webp|avif|svg|ico|bmp|mp3|m4a|aac|ogg|wav|flac|css|js|json|pdf|vtt|srt)(?:[?#].*)?$",
            Pattern.CASE_INSENSITIVE);
    private static final Pattern MANIFEST = Pattern.compile("(?i).*\\.(?:m3u8|mpd)(?:\\?.*)?");
    private static final Pattern OG_VIDEO = Pattern.compile("og:video(?::url|:secure_url)?|twitter:player:stream");
    private static final Pattern FULL_URL = Pattern.compile("(?i)(?:https?:)?//.+");
    private static final Pattern ESCAPED_SLASH = Pattern.compile("(?i)\\\\u002f");
    private static final Pattern ESCAPED_AMP = Pattern.compile("(?i)\\\\u0026");
    /** A manifest holds every quality, so it beats any single one of a list. */
    private static final int MANIFEST_RANK = 100000;

    /** An address as the page wrote it (possibly relative), and whether the page plays it itself. */
    private record Found(boolean media, String raw) {
    }

    /** One entry of a quality list. */
    private record Source(String raw, int quality) {
    }

    private final List<Found> found = new ArrayList<>();
    /** Each list names one video in several qualities. */
    private final List<List<Source>> qualityLists = new ArrayList<>();
    /** The {@code <source>} tags with a quality of the {@code <video>} being read. */
    private List<Source> videoSources;
    private String page;
    private String base;

    private PageScan() {
    }

    static Links.PageVideos of(String html) {
        // URLs inside scripts come JSON-escaped: "https:\/\/cdn\u002Fv.mp4"
        String unescaped = ESCAPED_SLASH.matcher(html.replace("\\/", "/")).replaceAll("/");
        String text = ESCAPED_AMP.matcher(unescaped).replaceAll("&");
        // configs inside attributes (Video.js data-setup) come with &quot; for quotes
        String json = text.replace("&quot;", "\"").replace("&#34;", "\"");
        PageScan scan = new PageScan();
        scan.tags(text);
        each(DATA_VIDEO_ATTR, text, m -> scan.media(m.group(1) != null ? m.group(1) : m.group(2)));
        each(PLYR_EMBED, text, m -> scan.plyr(m.group()));
        each(JSON_VIDEO, json, m -> scan.found.add(new Found(m.group(1).equals("contentUrl"), m.group(2))));
        each(SOURCE_LIST, json, m -> scan.sourceList(m.group(1)));
        each(PLAYER_CONFIG_URL, json, m -> scan.media(m.group(1)));
        each(MEDIA_URL, text, m -> scan.media(m.group()));
        each(RELATIVE_MEDIA, text, m -> scan.media(m.group(1)));
        return scan.result();
    }

    private static void each(Pattern pattern, String text, Consumer<Matcher> take) {
        Matcher m = pattern.matcher(text);
        while (m.find()) take.accept(m);
    }

    private void media(String raw) {
        found.add(new Found(true, raw));
    }

    private void player(String raw) {
        found.add(new Found(false, raw));
    }

    private void tags(String text) {
        each(HTML_TAG, text, m -> tag(m.group(1).toLowerCase(Locale.ROOT), attributes(m.group(2))));
    }

    private static Map<String, String> attributes(String inTag) {
        Map<String, String> a = new HashMap<>();
        Matcher am = HTML_ATTR.matcher(inTag);
        while (am.find()) {
            String v = am.group(2) != null ? am.group(2) : am.group(3) != null ? am.group(3) : am.group(4);
            a.putIfAbsent(am.group(1).toLowerCase(Locale.ROOT), v);
        }
        return a;
    }

    private void tag(String tag, Map<String, String> a) {
        switch (tag) {
            case "base" -> base = a.get("href");
            case "link" -> {
                if (a.getOrDefault("rel", "").equalsIgnoreCase("canonical")) page = a.get("href");
            }
            case "meta" -> meta(a);
            case "video", "source" -> video(tag, a);
            default -> { // iframe, embed
                String src = a.getOrDefault("src", a.get("data-src"));
                if (src != null) player(src);
            }
        }
    }

    private void meta(Map<String, String> a) {
        String content = a.get("content");
        if (content == null) return;
        String prop = a.getOrDefault("property", a.getOrDefault("name", "")).toLowerCase(Locale.ROOT);
        if (prop.equals("og:url") && page == null) page = content;
        else if (OG_VIDEO.matcher(prop).matches()) media(content);
        else if (prop.equals("twitter:player")) player(content);
    }

    private void video(String tag, Map<String, String> a) {
        if (tag.equals("video")) qualityLists.add(videoSources = new ArrayList<>());
        String type = a.getOrDefault("type", "").toLowerCase(Locale.ROOT);
        if (type.startsWith("audio/") || type.startsWith("image/")) return;
        String src = a.getOrDefault("src", a.get("data-src"));
        if (src == null) return;
        Integer quality = Stream.of("size", "res", "label", "data-quality", "data-res", "height")
                .map(a::get).filter(v -> v != null).map(ATTR_QUALITY::matcher).filter(Matcher::find)
                .map(m -> Integer.valueOf(m.group())).findFirst().orElse(null);
        if (tag.equals("source") && quality != null && videoSources != null) {
            videoSources.add(new Source(src, quality));
        } else {
            media(src);
        }
    }

    private void plyr(String element) {
        Map<String, String> a = new HashMap<>();
        Matcher pa = PLYR_ATTRS.matcher(element);
        while (pa.find()) a.put(pa.group(1).toLowerCase(Locale.ROOT), pa.group(2));
        String id = a.get("embed-id"), provider = a.getOrDefault("provider", "").toLowerCase(Locale.ROOT);
        if (id == null) return;
        if (FULL_URL.matcher(id).matches()) player(id);
        else if (provider.equals("youtube")) player("https://www.youtube.com/watch?v=" + id);
        else if (provider.equals("vimeo")) player("https://vimeo.com/" + id);
    }

    private void sourceList(String entries) {
        List<Source> list = new ArrayList<>();
        Matcher e = SOURCE_ENTRY.matcher(entries);
        while (e.find()) {
            Matcher u = ENTRY_URL.matcher(e.group(1));
            if (!u.find()) continue;
            Matcher q = ENTRY_QUALITY.matcher(e.group(1));
            list.add(new Source(u.group(1), q.find() ? Integer.parseInt(q.group(1)) : 0));
        }
        qualityLists.add(list);
    }

    private Links.PageVideos result() {
        String pageUrl = Links.resolveUrl(null, page);
        String baseUrl = base != null ? Links.resolveUrl(pageUrl, base) : pageUrl;
        Set<String> best = new LinkedHashSet<>(), worse = new HashSet<>();
        for (List<Source> list : qualityLists) keepBest(list, baseUrl, best, worse);
        worse.removeAll(best);
        Set<String> media = new LinkedHashSet<>(best), players = new LinkedHashSet<>();
        for (Found f : found) {
            String url = Links.resolveUrl(baseUrl, f.raw());
            if (url == null || url.equals(pageUrl) || worse.contains(url) || NOT_VIDEO.matcher(url).find()) continue;
            (f.media() ? media : players).add(url);
        }
        players.removeAll(media);
        return new Links.PageVideos(Links.bestQualities(media), new ArrayList<>(players), pageUrl);
    }

    /** A quality list names one video: its best entry goes to {@code best}, the others to {@code worse}. */
    private static void keepBest(List<Source> list, String baseUrl, Set<String> best, Set<String> worse) {
        String top = null;
        int topRank = -1;
        for (Source s : list) {
            String url = Links.resolveUrl(baseUrl, s.raw());
            if (url == null || NOT_VIDEO.matcher(url).find()) continue;
            int rank = MANIFEST.matcher(url).matches() ? MANIFEST_RANK : s.quality();
            if (top != null) worse.add(rank > topRank ? top : url);
            if (rank > topRank) {
                top = url;
                topRank = rank;
            }
        }
        if (top != null) best.add(top);
    }
}
