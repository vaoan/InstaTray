package instatray.core;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.io.InterruptedIOException;
import java.time.Duration;
import java.util.List;
import java.util.regex.Pattern;

/**
 * Downloads one link with yt-dlp or gallery-dl ({@link Site#engine()}) and reports progress while it runs. Blocking;
 * one call per download. Nothing is ever overwritten (a file already there counts as downloaded).
 *
 * <p>Cancelling: interrupt the thread that called {@link #run}. The tool and its child processes are killed (and
 * waited for), the partial files it announced are deleted, and {@code run} returns {@link Outcome#CANCELLED} with
 * the thread's interrupt status cleared (the interrupt was the request, and it has been carried out).
 */
public final class Fetch {

    private Fetch() {
    }

    /**
     * gallery-dl file names; "{num:?_//}" adds "_N" only for multi-file posts, so single files don't end in "_None".
     */
    public static final String GALLERY_DL_FILENAME = "{category}_{id}{num:?_//}.{extension}";
    /** Video/animation files kept from gallery-dl posts ("zip" = Pixiv ugoira, converted to mp4 by gallery-dl). */
    public static final String GALLERY_DL_FILTER = "extension in ('mp4', 'webm', 'mov', 'm4v', 'mkv', 'gif', 'zip')";
    /** Most items a catch-all yt-dlp link may download (an extractor can return an album or a multi-part episode). */
    public static final int CATCH_ALL_MAX_ITEMS = 10;
    /** yt-dlp prints the title on a line starting with this, before downloading (reported through Listener.title). */
    public static final String TITLE_PREFIX = "TITLE ";
    /** Line yt-dlp prints before downloading: when the site published the video ("PUBLISHED 20261220"). */
    public static final String PUBLISHED_PREFIX = "PUBLISHED ";
    /** Line yt-dlp prints before downloading: who posted the video ("AUTHOR horse dentist"). */
    public static final String AUTHOR_PREFIX = "AUTHOR ";
    /** yt-dlp's output template for the author: the first of these fields the site gives. */
    public static final String AUTHOR_FIELDS = "%(uploader,channel,creator,uploader_id)s";
    /**
     * EMBED downloads print what the Generic extractor found on a line starting with this (passed to Listener.line):
     * "extractor · format · protocol · resolution · size · url".
     */
    public static final String FOUND_PREFIX = "FOUND ";

    // Reasons of FAILED_PERMANENT results (callers compare them to show their own text)
    public static final String NO_VIDEO_IN_POST = "The post has no video or animation (only images)";
    public static final String PIXIV_LOGIN = "Pixiv needs a one-time login: gallery-dl oauth:pixiv";
    public static final String LOGIN_NEEDED = "The site asks for a login: export fresh cookies";
    public static final String ANTI_BOT = "The site blocks automated downloads (anti-bot challenge)";
    /**
     * yt-dlp could not solve YouTube's JS challenges: its solver scripts (yt-dlp-ejs) or the JS runtime (deno) are
     * missing.
     */
    public static final String JS_SOLVER =
            "yt-dlp cannot solve YouTube's challenges: install yt-dlp[default] (yt-dlp-ejs) and deno";
    public static final String PAGE_ONLY = "The site only plays this video on its own page (HTTP 403)";
    /** EMBED only: most likely the page was copied for its text, so callers may stay silent. */
    public static final String NO_VIDEO_ON_PAGE = "No video found on the page";
    public static final String NOT_FOUND = "Not found, removed or private";
    public static final String LIVE = "It is a live stream: not recorded";
    public static final String NO_VIDEO = "The post has no video";
    /** The disk filled up (retrying won't help until space is freed). */
    public static final String DISK_FULL = "The disk is full";
    /** Suffix of the reason when the tool is missing: "yt-dlp is not installed". */
    public static final String NOT_INSTALLED = " is not installed";
    /** Reason of a FAILED result that ran past {@link Request#limit()}. */
    public static final String TIMED_OUT = "Took longer than the time limit";
    /** Reason of a CANCELLED result. */
    public static final String CANCELLED = "Cancelled";

    /**
     * What to download and where.
     *
     * @param nameTag nullable: when given, every saved file's name gets " [nameTag]" right before its extension
     *                (characters not allowed in file names become "_"); when null, names are the site's templates
     * @param cookies nullable: a cookie file (see {@link Cookies}); the tool gets a temporary copy with only the
     *                link's cookies, deleted afterwards
     * @param limit   nullable: no time limit; otherwise the download is stopped (and FAILED) after this long
     */
    public record Request(Link link, Path outDir, String nameTag, Path cookies, Duration limit, Quality quality,
                          int fragments) {
        /**
         * quality: null means {@link Quality#BEST}. fragments: pieces of a fragmented video (HLS/DASH: Twitch, Kick…)
         * downloaded at once by yt-dlp; 1 or less = one at a time. {@link #FAST_FRAGMENTS} is the "fast" value.
         */
        public Request {
            if (quality == null) quality = Quality.BEST;
            if (fragments < 1) fragments = 1;
        }

        /** One fragment at a time (the 1.0.3 signature). */
        public Request(Link link, Path outDir, String nameTag, Path cookies, Duration limit, Quality quality) {
            this(link, outDir, nameTag, cookies, limit, quality, 1);
        }

        /** Best quality, one fragment at a time (the 1.0 signature). */
        public Request(Link link, Path outDir, String nameTag, Path cookies, Duration limit) {
            this(link, outDir, nameTag, cookies, limit, Quality.BEST, 1);
        }
    }

    /** Fragments at once in "fast" mode: about 60% faster on a Twitch VOD than one at a time (measured, 2026-12). */
    public static final int FAST_FRAGMENTS = 8;

    /** What a running download reports. Called from a thread {@link #run} starts, one call at a time. */
    public interface Listener {
        /**
         * fraction 0..1, or -1 while unknown (gallery-dl reading a post); may reach 1 before post-processing ends
         * (shown through {@link Progress#percent}, which stays below 100).
         */
        void progress(double fraction, String speed, String eta);

        /** The video's title (yt-dlp) or the name of the file being written (gallery-dl). */
        void title(String title);

        /** When the site published the video, "YYYYMMDD" (yt-dlp's upload_date); not called when it doesn't say. */
        default void published(String yyyymmdd) {
        }

        /** Who posted the video (yt-dlp's uploader, else channel, creator, uploader id); not called when unknown. */
        default void author(String name) {
        }

        /** Every other output line of the tool (progress and title lines excluded), as printed. */
        void line(String rawOutputLine);

        /** A file the tool is about to write ("[download] Destination: …"). */
        default void destination(String path) {
        }

        /** Diagnostics that are not tool output (partial files deleted…). */
        default void log(String message) {
        }
    }

    public enum Outcome { DONE, FAILED, FAILED_PERMANENT, CANCELLED }

    /**
     * @param reason in the tools' words, or one of this class's constants for permanent failures; "" when DONE
     * @param files  the saved files (DONE only)
     * @param title  the last title reported, "" if none
     */
    public record Result(Outcome outcome, String reason, List<Path> files, String title) {
        public Result {
            files = List.copyOf(files);
        }
    }

    /** A result without files (every outcome but DONE). */
    static Result result(Outcome outcome, String reason, String title) {
        return new Result(outcome, reason, List.of(), title);
    }

    /**
     * Downloads the link (see the class comment for cancelling). Returns DONE when the tool ended well and saved (or
     * already had) at least one file; otherwise a failure whose reason says why. Missing tool → FAILED_PERMANENT.
     *
     * @throws InterruptedException never: an interrupt cancels the download and returns CANCELLED instead; declared
     *                              so callers handle cancellation where they call it
     */
    public static Result run(Request r, Tools tools, Listener l) throws InterruptedException {
        if (Thread.interrupted()) return result(Outcome.CANCELLED, CANCELLED, "");
        boolean gallery = r.link().site().engine() == Engine.GALLERY_DL;
        String tool = gallery ? Tools.GALLERY_DL : Tools.YT_DLP;
        if ((gallery ? tools.galleryDl() : tools.ytDlp()) == null) {
            return result(Outcome.FAILED_PERMANENT, tool + NOT_INSTALLED, "");
        }
        try (CookieCopy cookies = CookieCopy.of(r)) {
            Files.createDirectories(r.outDir());
            ProcessBuilder pb = Processes.builder(command(r, tools, cookies.file())).redirectErrorStream(true);
            pb.environment().putAll(tools.environment());
            return follow(pb.start(), r, l, gallery);
        } catch (IOException e) {
            // the system's words: they differ from Rust's ("… (os error 2)"), as each runtime says it
            l.line("ERROR " + e.getMessage());
            return result(Outcome.FAILED, String.valueOf(e.getMessage()), "");
        }
    }

    /** Reads the running tool's output on its own thread while this one waits (and can be interrupted). */
    private static Result follow(Process p, Request r, Listener l, boolean gallery) {
        FetchOutput out = new FetchOutput(gallery, l);
        Thread reader = new Thread(() -> out.read(p), "fetch-output");
        reader.setDaemon(true);
        reader.start();
        try {
            boolean finished = true;
            if (r.limit() == null) reader.join();
            else finished = reader.join(r.limit());
            if (!finished) {
                stop(p, reader, out, l);
                return result(Outcome.FAILED, TIMED_OUT, out.title);
            }
            int exit = p.waitFor();
            if (out.error != null) {
                l.line("ERROR " + out.error.getMessage());
                return result(Outcome.FAILED, String.valueOf(out.error.getMessage()), out.title);
            }
            if (exit == 0 && !out.files.isEmpty()) {
                return new Result(Outcome.DONE, "", out.files.stream().map(Path::of).toList(), out.title);
            }
            return failure(r, exit, out, l);
        } catch (InterruptedException e) {
            stop(p, reader, out, l);
            return result(Outcome.CANCELLED, CANCELLED, out.title);
        }
    }

    /** Why the run failed: the tool's words classified, then what only the request and the disk can tell. */
    private static Result failure(Request r, int exit, FetchOutput out, Listener l) {
        Result failed = Failure.classify(r.link().site(), exit, out.tail, String.join("\n", out.all), out.title);
        // X shows a sensitive post's video only to a logged-in account: to a guest the post has "no video"
        if (r.link().site() == Site.X && r.cookies() == null && NO_VIDEO.equals(failed.reason())) {
            return result(Outcome.FAILED_PERMANENT, LOGIN_NEEDED, out.title);
        }
        // a failure worth retrying, with the disk (nearly) full: retrying would only fill it again
        if (failed.outcome() == Outcome.FAILED && Leftovers.lowOnSpace(r.outDir(), out.workedOn())) {
            l.log("Little free space in " + r.outDir() + ": the failure counts as a full disk");
            return result(Outcome.FAILED_PERMANENT, DISK_FULL, out.title);
        }
        return failed;
    }

    /** Kills the tool, lets the reader finish, deletes what it left half-written. Clears the interrupt status. */
    private static void stop(Process p, Thread reader, FetchOutput out, Listener l) {
        out.stopping = true;
        Processes.killAndWait(p);
        while (reader.isAlive()) {
            try {
                reader.join();
            } catch (InterruptedException again) {
                // already stopping
            }
        }
        Thread.interrupted();
        Leftovers.deletePartials(out.destinations, out.fragments, l);
    }

    /** "/Users/x/a.mp4", "C:\Users\x\a.mp4" or "\\server\share\a.mp4": a full file path printed by a tool. */
    public static boolean isAbsolutePath(String s) {
        if (s == null || s.isEmpty()) return false;
        if (s.startsWith("/")) return true;
        if (s.startsWith("\\\\")) return true;
        return s.length() > 2 && Character.isLetter(s.charAt(0)) && s.charAt(1) == ':'
                && (s.charAt(2) == '\\' || s.charAt(2) == '/');
    }

    // ----------------------------------------------------------- the rest of the public API, kept by other classes

    /** The command line of a download: tool, options, cookie copy (nullable), URL. */
    public static List<String> command(Request r, Tools tools, Path cookiesCopy) {
        return Commands.download(r, tools, cookiesCopy);
    }

    /**
     * The video height yt-dlp would download for this request today (same format choice as {@link #run}), asking the
     * site without downloading anything. 0 when unknown: gallery-dl sites, no yt-dlp, a failure or no answer within
     * the limit (60 s when the request has none). Blocking.
     */
    public static int plannedHeight(Request r, Tools tools) throws InterruptedException {
        return Media.plannedHeight(r, tools);
    }

    /**
     * When the site published the video, "YYYYMMDD", asked without downloading (with the request's cookies: private
     * videos answer nothing without them). null when it can't be known: gallery-dl site, no yt-dlp, the site doesn't
     * say, the video is gone, no network. Blocking (45 s when the request has no limit).
     */
    public static String publishedDate(Request r, Tools tools) throws InterruptedException {
        return Media.publishedDate(r, tools);
    }

    /** The command line of {@link #publishedDate}: only the upload date, nothing downloaded. */
    public static List<String> publishedDateCommand(Request r, Tools tools, Path cookiesCopy) {
        return Commands.publishedDate(r, tools, cookiesCopy);
    }

    /** A video's publication date and author, each null when the site doesn't say. */
    public record Details(String published, String author) {
    }

    /**
     * Publication date and author, asked without downloading (with the request's cookies). null = no answer (no
     * yt-dlp, gallery-dl site, video gone, no network, past the limit: 45 s when the request has none); a Details
     * with null fields = the site answered without them.
     */
    public static Details details(Request r, Tools tools) throws InterruptedException {
        return Media.details(r, tools);
    }

    /** The command line of {@link #details}: one line "date TAB author", nothing downloaded. */
    public static List<String> detailsCommand(Request r, Tools tools, Path cookiesCopy) {
        return Commands.details(r, tools, cookiesCopy);
    }

    /** The author as yt-dlp printed it, or null when it gave none (blank, "NA"). */
    public static String author(String text) {
        String t = text == null ? "" : text.strip();
        return t.isEmpty() || t.equals("NA") ? null : t;
    }

    private static final Pattern UPLOAD_DATE = Pattern.compile("(19|20)\\d{2}(0[1-9]|1[0-2])(0[1-9]|[12]\\d|3[01])");

    /** "20261220" when the text is a plausible yt-dlp upload_date, else null ("NA", empty, noise). */
    public static String uploadDate(String text) {
        String t = text == null ? "" : text.strip();
        return UPLOAD_DATE.matcher(t).matches() ? t : null;
    }

    /** The command line of {@link #plannedHeight}: the download's format choice, printing only the height. */
    public static List<String> plannedHeightCommand(Request r, Tools tools, Path cookiesCopy) {
        return Commands.plannedHeight(r, tools, cookiesCopy);
    }

    /**
     * Height in pixels of a video file's first video stream, read with ffprobe (next to ffmpeg). 0 when unknown:
     * no ffmpeg, no file, not a video.
     */
    public static int videoHeight(Path file, String ffmpeg) throws InterruptedException {
        return Media.videoHeight(file, ffmpeg);
    }

    /**
     * Converts a file to mp4 H.264 + AAC with ffmpeg unless it already is mp4 (or ffmpeg is null): GIFs and webm
     * become mp4 and the original is removed. Returns the final path (the same one when nothing was done). Interrupting
     * the calling thread cancels it: ffmpeg is killed, its half-written output deleted, and an
     * {@link InterruptedIOException} thrown (with the interrupt status set again).
     *
     * @throws IOException with ffmpeg's error output when the conversion failed, or the system's when ffmpeg can't
     *                     start
     */
    public static Path toPlayableMp4(Path file, String ffmpeg) throws IOException {
        return Media.toPlayableMp4(file, ffmpeg);
    }

    /**
     * A file the tools leave only while working, so one found when nothing runs is a leftover: "x.mp4.part",
     * "x.mp4.ytdl", "x.mp4.part-Frag12", "x.mp4.part-Frag12.part", "x.temp.mp4" (yt-dlp's fixup), "x.mp4.part.ytdl".
     * Finished videos and yt-dlp's per-format intermediates ("x.f137.mp4") are never counted: those may be wanted.
     */
    public static boolean isLeftover(String fileName) {
        return Leftovers.isLeftover(fileName);
    }

    /** The temporary cookie copies {@link #run} writes ("instatray-cookies-123.txt"), deleted when a run ends. */
    public static boolean isCookieCopy(String fileName) {
        return Leftovers.isCookieCopy(fileName);
    }
}
