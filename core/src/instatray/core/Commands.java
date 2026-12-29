package instatray.core;

import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.regex.Pattern;

/** The command lines the tools are run with. */
final class Commands {
    private Commands() {
    }

    /** The command line of a download: tool, options, cookie copy (nullable), URL. */
    static List<String> download(Fetch.Request r, Tools tools, Path cookiesCopy) {
        Site site = r.link().site();
        boolean gallery = site.engine() == Engine.GALLERY_DL;
        String tag = r.nameTag() == null ? null : safeTag(r.nameTag());
        List<String> cmd = new ArrayList<>(gallery ? galleryDl(r, tools, tag) : ytDlp(r, tools, tag));
        if (!gallery) cmd.addAll(ytDlpExtras(r, tools));
        return endingWithUrl(withCookies(cmd, cookiesCopy), r);
    }

    /** The cookie copy (nullable) for the tool. */
    private static List<String> withCookies(List<String> cmd, Path cookiesCopy) {
        if (cookiesCopy != null) cmd.addAll(List.of("--cookies", cookiesCopy.toString()));
        return cmd;
    }

    private static List<String> galleryDl(Fetch.Request r, Tools tools, String tag) {
        return List.of(
                tools.galleryDl(),
                "--no-colors",
                // terminal mode prints progress (pipe mode prints none); full paths; progress from the start
                "-o", "output.mode=terminal", "-o", "output.shorten=false", "-o", "downloader.progress=0",
                "-D", r.outDir().toString(),
                "-f", tag == null ? Fetch.GALLERY_DL_FILENAME : withTag(Fetch.GALLERY_DL_FILENAME, ".{extension}",
                        tag.replace("{", "{{").replace("}", "}}")),
                "--filter", Fetch.GALLERY_DL_FILTER, // video posts only; images are skipped
                "--ugoira", "mp4");
    }

    private static List<String> ytDlp(Fetch.Request r, Tools tools, String tag) {
        Site site = r.link().site();
        return List.of(
                tools.ytDlp(),
                // --print implies quiet mode, which hides progress: force it back on
                "--newline", "--no-quiet", "--progress", "--no-overwrites", "--restrict-filenames",
                "--progress-template",
                "download:" + Progress.PREFIX + "%(progress.downloaded_bytes)s"
                        + " %(progress.total_bytes,progress.total_bytes_estimate)s"
                        + " %(progress.speed)s %(progress.eta)s",
                "--no-playlist",
                "--match-filter", "!is_live", // never start recording a live stream
                "-f", r.quality().ytDlpFormat(), // within the chosen cap, else whatever there is
                // H.264 + AAC first: QuickTime on Apple Silicon cannot play AV1/VP9
                "-S", CODEC_ORDER,
                "--merge-output-format", "mp4",
                // sites that only offer VP8/VP9 webm (e.g. 9GAG) get converted; files already in mp4 are left alone
                "--recode-video", "mp4",
                // also when the file is already there: a run that died fixing it (disk full) left an MPEG-TS
                // in .mp4 that QuickTime can't open; the fixup probes the file first, so a sound one costs a probe
                "--fixup", "force",
                "-o", r.outDir() + "/" + (tag == null ? site.template()
                        : withTag(site.template(), ".%(ext)s", tag.replace("%", "%%"))),
                "--print", "after_move:filepath",
                "--print", "before_dl:" + Fetch.TITLE_PREFIX + "%(title)s",
                "--print", "before_dl:" + Fetch.PUBLISHED_PREFIX + "%(upload_date)s",
                "--print", "before_dl:" + Fetch.AUTHOR_PREFIX + Fetch.AUTHOR_FIELDS,
                "--no-simulate");
    }

    /** The yt-dlp options that depend on the tools at hand, the request and the kind of site. */
    private static List<String> ytDlpExtras(Fetch.Request r, Tools tools) {
        Site site = r.link().site();
        List<String> extras = new ArrayList<>();
        if (tools.ffmpeg() != null) extras.addAll(List.of("--ffmpeg-location", tools.ffmpeg()));
        // HLS/DASH pieces in parallel; a video that is one file is unaffected
        if (r.fragments() > 1) extras.addAll(List.of("--concurrent-fragments", String.valueOf(r.fragments())));
        // a catch-all extractor may hand back a list (album, episode with parts): cap it
        if (ytDlpCatchAll(site)) extras.addAll(List.of("--playlist-items", "1:" + Fetch.CATCH_ALL_MAX_ITEMS));
        // what the Generic extractor found: extractor, format, protocol, size
        if (site == Site.EMBED) {
            extras.addAll(List.of("--print", "before_dl:" + Fetch.FOUND_PREFIX + "%(extractor_key)s · %(format_id)s · "
                    + "%(protocol)s · %(resolution)s · %(filesize,filesize_approx)s · %(url).120s"));
        }
        return extras;
    }

    /** The catch-alls yt-dlp downloads (OTHER_GALLERY is gallery-dl's). */
    private static boolean ytDlpCatchAll(Site site) {
        return site == Site.OTHER || site == Site.EMBED;
    }

    /** Options end with "--": whatever the link says, the tool can't take it for one (both tools accept it). */
    private static List<String> endingWithUrl(List<String> cmd, Fetch.Request r) {
        cmd.add("--");
        cmd.add(r.link().url());
        return cmd;
    }

    /**
     * A question asked without downloading (height, date, details): yt-dlp, the options, then a catch-all's first item
     * only, the cookies, the URL.
     */
    private static List<String> question(Fetch.Request r, Tools tools, Path cookiesCopy, String... options) {
        List<String> cmd = new ArrayList<>(List.of(tools.ytDlp(), "--no-warnings", "--no-playlist"));
        cmd.addAll(List.of(options));
        if (ytDlpCatchAll(r.link().site())) cmd.addAll(List.of("--playlist-items", "1"));
        return endingWithUrl(withCookies(cmd, cookiesCopy), r);
    }

    /** The same sort in the download and in the question about its height, or the answer would be another format. */
    private static final String CODEC_ORDER = "vcodec:h264,res,acodec:aac";

    /** The command line of {@link Fetch#plannedHeight}: the download's format choice, printing only the height. */
    static List<String> plannedHeight(Fetch.Request r, Tools tools, Path cookiesCopy) {
        return question(r, tools, cookiesCopy,
                "-f", r.quality().ytDlpFormat(), "-S", CODEC_ORDER, "--print", "%(height)s");
    }

    /** The command line of {@link Fetch#publishedDate}: only the upload date, nothing downloaded. */
    static List<String> publishedDate(Fetch.Request r, Tools tools, Path cookiesCopy) {
        return question(r, tools, cookiesCopy, "--skip-download", "--print", "%(upload_date)s");
    }

    /** The command line of {@link Fetch#details}: "date TAB author" on one line, nothing downloaded. */
    static List<String> details(Fetch.Request r, Tools tools, Path cookiesCopy) {
        return question(r, tools, cookiesCopy, "--skip-download", "--print", "%(upload_date)s\t" + Fetch.AUTHOR_FIELDS);
    }

    /** "name.%(ext)s" → "name [tag].%(ext)s". */
    private static String withTag(String template, String extension, String tag) {
        if (!template.endsWith(extension)) return template + " [" + tag + "]";
        return template.substring(0, template.length() - extension.length()) + " [" + tag + "]" + extension;
    }

    /** Characters file names can't hold, on any system. */
    private static final Pattern UNSAFE_IN_NAME = Pattern.compile("[\\\\/:*?\"<>|\\p{Cntrl}]");

    /** The tag with characters file names can't hold (on any system) replaced by "_". */
    private static String safeTag(String tag) {
        return UNSAFE_IN_NAME.matcher(tag).replaceAll("_");
    }
}
