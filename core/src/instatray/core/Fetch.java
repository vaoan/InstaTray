package instatray.core;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.Reader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Deque;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.TimeUnit;
import java.util.regex.Matcher;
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

    /** gallery-dl file names; "{num:?_//}" adds "_N" only for multi-file posts, so single files don't end in "_None". */
    public static final String GALLERY_DL_FILENAME = "{category}_{id}{num:?_//}.{extension}";
    /** Video/animation files kept from gallery-dl posts ("zip" = Pixiv ugoira, converted to mp4 by gallery-dl). */
    public static final String GALLERY_DL_FILTER = "extension in ('mp4', 'webm', 'mov', 'm4v', 'mkv', 'gif', 'zip')";
    /** Most items a catch-all yt-dlp link may download (an extractor can return an album or a multi-part episode). */
    public static final int CATCH_ALL_MAX_ITEMS = 10;
    /** yt-dlp prints the title on a line starting with this, before downloading (reported through Listener.title). */
    public static final String TITLE_PREFIX = "TITLE ";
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
    /** yt-dlp could not solve YouTube's JS challenges: its solver scripts (yt-dlp-ejs) or the JS runtime (deno) are missing. */
    public static final String JS_SOLVER = "yt-dlp cannot solve YouTube's challenges: install yt-dlp[default] (yt-dlp-ejs) and deno";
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
        /** fraction 0..1 (never 1 before the end), or -1 while unknown (gallery-dl reading a post). */
        void progress(double fraction, String speed, String eta);

        /** The video's title (yt-dlp) or the name of the file being written (gallery-dl). */
        void title(String title);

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

    /**
     * Downloads the link (see the class comment for cancelling). Returns DONE when the tool ended well and saved (or
     * already had) at least one file; otherwise a failure whose reason says why. Missing tool → FAILED_PERMANENT.
     *
     * @throws InterruptedException never: an interrupt cancels the download and returns CANCELLED instead; declared
     *                              so callers handle cancellation where they call it
     */
    public static Result run(Request r, Tools tools, Listener l) throws InterruptedException {
        if (Thread.interrupted()) return new Result(Outcome.CANCELLED, CANCELLED, List.of(), "");
        boolean gallery = r.link().site().engine() == Engine.GALLERY_DL;
        String tool = gallery ? "gallery-dl" : "yt-dlp";
        if ((gallery ? tools.galleryDl() : tools.ytDlp()) == null) {
            return new Result(Outcome.FAILED_PERMANENT, tool + NOT_INSTALLED, List.of(), "");
        }
        Path cookieCopy = null;
        try {
            Process p;
            try {
                Files.createDirectories(r.outDir());
                if (r.cookies() != null) {
                    // yt-dlp rewrites the cookie jar on exit, so it gets a copy holding only this link's cookies:
                    // the original stays intact and a full-browser export never leaks other sites' sessions
                    cookieCopy = Files.createTempFile("instatray-cookies-", ".txt"); // owner-only on POSIX
                    Cookies.writeDomain(r.cookies(), cookieCopy, Cookies.domainsFor(r.link()));
                }
                ProcessBuilder pb = new ProcessBuilder(command(r, tools, cookieCopy)).redirectErrorStream(true);
                pb.environment().putAll(tools.environment());
                p = pb.start();
            } catch (IOException e) {
                l.line("ERROR " + e);
                return new Result(Outcome.FAILED, String.valueOf(e.getMessage()), List.of(), "");
            }
            return follow(p, r, l, gallery);
        } finally {
            if (cookieCopy != null) {
                try {
                    Files.deleteIfExists(cookieCopy);
                } catch (IOException ignored) {
                }
            }
        }
    }

    /** Reads the running tool's output on its own thread while this one waits (and can be interrupted). */
    private static Result follow(Process p, Request r, Listener l, boolean gallery) {
        Output out = new Output(gallery, l);
        Thread reader = new Thread(() -> out.read(p), "fetch-output");
        reader.setDaemon(true);
        reader.start();
        try {
            boolean finished = true;
            if (r.limit() == null) reader.join();
            else finished = reader.join(r.limit());
            if (!finished) {
                stop(p, reader, out, l);
                return new Result(Outcome.FAILED, TIMED_OUT, List.of(), out.title);
            }
            int exit = p.waitFor();
            if (out.error != null) {
                l.line("ERROR " + out.error);
                return new Result(Outcome.FAILED, String.valueOf(out.error.getMessage()), List.of(), out.title);
            }
            if (exit == 0 && !out.files.isEmpty()) {
                return new Result(Outcome.DONE, "", out.files.stream().map(Path::of).toList(), out.title);
            }
            Result failed = Failure.classify(r.link().site(), exit, out.tail, String.join("\n", out.all), out.title);
            // X shows a sensitive post's video only to a logged-in account: to a guest the post has "no video"
            if (r.link().site() == Site.X && r.cookies() == null && NO_VIDEO.equals(failed.reason())) {
                return new Result(Outcome.FAILED_PERMANENT, LOGIN_NEEDED, List.of(), out.title);
            }
            // a failure worth retrying, with the disk (nearly) full: retrying would only fill it again
            List<String> worked;
            synchronized (out.destinations) {
                worked = new ArrayList<>(out.destinations);
            }
            synchronized (out.mentioned) {
                worked.addAll(out.mentioned);
            }
            if (failed.outcome() == Outcome.FAILED && lowOnSpace(r.outDir(), worked)) {
                l.log("Little free space in " + r.outDir() + ": the failure counts as a full disk");
                return new Result(Outcome.FAILED_PERMANENT, DISK_FULL, List.of(), out.title);
            }
            return failed;
        } catch (InterruptedException e) {
            stop(p, reader, out, l);
            return new Result(Outcome.CANCELLED, CANCELLED, List.of(), out.title);
        }
    }

    /** Kills the tool, lets the reader finish, deletes what it left half-written. Clears the interrupt status. */
    private static void stop(Process p, Thread reader, Output out, Listener l) {
        out.stopping = true;
        killAndWait(p);
        while (reader.isAlive()) {
            try {
                reader.join();
            } catch (InterruptedException again) {
                // already stopping
            }
        }
        Thread.interrupted();
        deletePartials(out.destinations, out.fragments, l);
    }

    /** The command line of a download: tool, options, cookie copy (nullable), URL. */
    public static List<String> command(Request r, Tools tools, Path cookiesCopy) {
        Site site = r.link().site();
        boolean gallery = site.engine() == Engine.GALLERY_DL;
        String tag = r.nameTag() == null ? null : safeTag(r.nameTag());
        String outDir = r.outDir().toString();
        List<String> cmd = gallery ? new ArrayList<>(List.of(
                tools.galleryDl(),
                "--no-colors",
                // terminal mode prints progress (pipe mode prints none); full paths; progress from the start
                "-o", "output.mode=terminal", "-o", "output.shorten=false", "-o", "downloader.progress=0",
                "-D", outDir,
                "-f", tag == null ? GALLERY_DL_FILENAME : withTag(GALLERY_DL_FILENAME, ".{extension}",
                        tag.replace("{", "{{").replace("}", "}}")),
                "--filter", GALLERY_DL_FILTER, // video posts only; images are skipped
                "--ugoira", "mp4"))
                : new ArrayList<>(List.of(
                tools.ytDlp(),
                // --print implies quiet mode, which hides progress: force it back on
                "--newline", "--no-quiet", "--progress", "--no-overwrites", "--restrict-filenames",
                "--progress-template",
                "download:" + Progress.PREFIX + "%(progress.downloaded_bytes)s %(progress.total_bytes,progress.total_bytes_estimate)s"
                        + " %(progress.speed)s %(progress.eta)s",
                "--no-playlist",
                "--match-filter", "!is_live", // never start recording a live stream
                "-f", r.quality().ytDlpFormat(), // within the chosen cap, else whatever there is
                // H.264 + AAC first: QuickTime on Apple Silicon cannot play AV1/VP9
                "-S", "vcodec:h264,res,acodec:aac",
                "--merge-output-format", "mp4",
                // sites that only offer VP8/VP9 webm (e.g. 9GAG) get converted; files already in mp4 are left alone
                "--recode-video", "mp4",
                // also when the file is already there: a run that died fixing it (disk full) left an MPEG-TS
                // in .mp4 that QuickTime can't open; the fixup probes the file first, so a sound one costs a probe
                "--fixup", "force",
                "-o", outDir + "/" + (tag == null ? site.template()
                        : withTag(site.template(), ".%(ext)s", tag.replace("%", "%%"))),
                "--print", "after_move:filepath",
                "--print", "before_dl:" + TITLE_PREFIX + "%(title)s",
                "--no-simulate"));
        if (tools.ffmpeg() != null && !gallery) cmd.addAll(List.of("--ffmpeg-location", tools.ffmpeg()));
        // HLS/DASH pieces in parallel; a video that is one file is unaffected
        if (!gallery && r.fragments() > 1) cmd.addAll(List.of("--concurrent-fragments", String.valueOf(r.fragments())));
        // a catch-all extractor may hand back a list (album, episode with parts): cap it
        if (site == Site.OTHER || site == Site.EMBED) {
            cmd.addAll(List.of("--playlist-items", "1:" + CATCH_ALL_MAX_ITEMS));
        }
        // what the Generic extractor found: extractor, format, protocol, size
        if (site == Site.EMBED) {
            cmd.addAll(List.of("--print", "before_dl:" + FOUND_PREFIX + "%(extractor_key)s · %(format_id)s · "
                    + "%(protocol)s · %(resolution)s · %(filesize,filesize_approx)s · %(url).120s"));
        }
        if (cookiesCopy != null) cmd.addAll(List.of("--cookies", cookiesCopy.toString()));
        // Options end here: whatever the link says, the tool can't take it for one (both tools accept "--").
        cmd.add("--");
        cmd.add(r.link().url());
        return cmd;
    }

    /**
     * The video height yt-dlp would download for this request today (same format choice as {@link #run}), asking the
     * site without downloading anything. 0 when unknown: gallery-dl sites, no yt-dlp, a failure or no answer within
     * the limit (60 s when the request has none). Blocking.
     */
    public static int plannedHeight(Request r, Tools tools) throws InterruptedException {
        if (r.link().site().engine() == Engine.GALLERY_DL || tools.ytDlp() == null) return 0;
        Path cookieCopy = null;
        try {
            if (r.cookies() != null) {
                cookieCopy = Files.createTempFile("instatray-cookies-", ".txt");
                Cookies.writeDomain(r.cookies(), cookieCopy, Cookies.domainsFor(r.link()));
            }
            ProcessBuilder pb = new ProcessBuilder(plannedHeightCommand(r, tools, cookieCopy)).redirectErrorStream(true);
            pb.environment().putAll(tools.environment());
            return lastNumber(runQuietly(pb, r.limit() == null ? Duration.ofSeconds(60) : r.limit()));
        } catch (IOException e) {
            return 0;
        } finally {
            if (cookieCopy != null) {
                try {
                    Files.deleteIfExists(cookieCopy);
                } catch (IOException ignored) {
                }
            }
        }
    }

    /** The command line of {@link #plannedHeight}: the download's format choice, printing only the height. */
    public static List<String> plannedHeightCommand(Request r, Tools tools, Path cookiesCopy) {
        List<String> cmd = new ArrayList<>(List.of(tools.ytDlp(), "--no-warnings", "--no-playlist",
                "-f", r.quality().ytDlpFormat(), "-S", "vcodec:h264,res,acodec:aac",
                "--print", "%(height)s"));
        if (r.link().site() == Site.OTHER || r.link().site() == Site.EMBED) {
            cmd.addAll(List.of("--playlist-items", "1"));
        }
        if (cookiesCopy != null) cmd.addAll(List.of("--cookies", cookiesCopy.toString()));
        cmd.add("--");
        cmd.add(r.link().url());
        return cmd;
    }

    /**
     * Height in pixels of a video file's first video stream, read with ffprobe (next to ffmpeg). 0 when unknown:
     * no ffmpeg, no file, not a video.
     */
    public static int videoHeight(Path file, String ffmpeg) throws InterruptedException {
        if (ffmpeg == null || file == null || !Files.isRegularFile(file)) return 0;
        Path ff = Path.of(ffmpeg);
        String probeName = ff.getFileName().toString().replace("ffmpeg", "ffprobe");
        Path ffprobe = ff.resolveSibling(probeName);
        if (!Files.isExecutable(ffprobe)) return 0;
        try {
            return lastNumber(runQuietly(new ProcessBuilder(ffprobe.toString(), "-v", "error", "-select_streams", "v:0",
                    "-show_entries", "stream=height", "-of", "csv=p=0", file.toString()).redirectErrorStream(true),
                    Duration.ofSeconds(20)));
        } catch (IOException e) {
            return 0;
        }
    }

    /** The output of a short command, or "" when it ran past the limit (it is killed). */
    private static String runQuietly(ProcessBuilder pb, Duration limit) throws IOException, InterruptedException {
        Process p = pb.start();
        StringBuilder out = new StringBuilder();
        Thread reader = new Thread(() -> {
            try (BufferedReader in = new BufferedReader(new InputStreamReader(p.getInputStream(), StandardCharsets.UTF_8))) {
                String line;
                while ((line = in.readLine()) != null) {
                    synchronized (out) {
                        out.append(line).append('\n');
                    }
                }
            } catch (IOException ignored) {
            }
        }, "fetch-query");
        reader.setDaemon(true);
        reader.start();
        try {
            if (!p.waitFor(limit.toMillis(), java.util.concurrent.TimeUnit.MILLISECONDS)) {
                killAndWait(p);
                return "";
            }
            reader.join(2000);
        } catch (InterruptedException e) {
            killAndWait(p);
            throw e;
        }
        synchronized (out) {
            return out.toString();
        }
    }

    /** The last line that is a whole number ("720"), 0 when none ("NA", errors). */
    static int lastNumber(String output) {
        int found = 0;
        for (String line : output.split("\\R")) {
            String t = line.trim();
            if (t.matches("\\d{1,5}")) found = Integer.parseInt(t);
        }
        return found;
    }

    /** "name.%(ext)s" → "name [tag].%(ext)s". */
    private static String withTag(String template, String extension, String tag) {
        if (!template.endsWith(extension)) return template + " [" + tag + "]";
        return template.substring(0, template.length() - extension.length()) + " [" + tag + "]" + extension;
    }

    /** The tag with characters file names can't hold (on any system) replaced by "_". */
    static String safeTag(String tag) {
        return tag.replaceAll("[\\\\/:*?\"<>|\\p{Cntrl}]", "_");
    }

    /** "/Users/x/a.mp4", "C:\Users\x\a.mp4" or "\\server\share\a.mp4": a full file path printed by a tool. */
    public static boolean isAbsolutePath(String s) {
        if (s == null || s.isEmpty()) return false;
        if (s.startsWith("/")) return true;
        if (s.startsWith("\\\\")) return true;
        return s.length() > 2 && Character.isLetter(s.charAt(0)) && s.charAt(1) == ':' && (s.charAt(2) == '\\' || s.charAt(2) == '/');
    }

    /**
     * Converts a file to mp4 H.264 + AAC with ffmpeg unless it already is mp4 (or ffmpeg is null): GIFs and webm
     * become mp4 and the original is removed. Returns the final path (the same one when nothing was done).
     *
     * @throws IOException with ffmpeg's error output (or the failure's description) when the conversion failed
     */
    public static Path toPlayableMp4(Path file, String ffmpeg) throws IOException {
        String name = file.toString();
        if (name.toLowerCase(Locale.ROOT).endsWith(".mp4") || ffmpeg == null) return file;
        Path out = Path.of(name.replaceFirst("\\.[A-Za-z0-9]+$", "") + ".mp4");
        List<String> cmd = List.of(ffmpeg, "-y", "-loglevel", "error", "-i", name,
                "-c:v", "libx264", "-pix_fmt", "yuv420p", "-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2",
                "-c:a", "aac", "-movflags", "+faststart", out.toString());
        String err;
        try {
            Process p = new ProcessBuilder(cmd).redirectErrorStream(true).start();
            err = new String(p.getInputStream().readAllBytes(), StandardCharsets.UTF_8).trim();
            if (p.waitFor() == 0 && Files.exists(out)) {
                Files.deleteIfExists(file);
                return out;
            }
        } catch (IOException | InterruptedException | RuntimeException e) {
            if (e instanceof InterruptedException) Thread.currentThread().interrupt();
            throw new IOException(e.toString(), e);
        }
        throw new IOException(err);
    }

    /**
     * Stops the tool and its children and waits until they are really gone: a dying yt-dlp can still reopen its
     * .part file for the next fragment, so cleaning up earlier leaves the file behind.
     */
    static void killAndWait(Process p) {
        if (p == null) return;
        List<ProcessHandle> children = p.descendants().toList();
        children.forEach(ProcessHandle::destroy);
        p.destroy();
        try {
            if (!p.waitFor(3, TimeUnit.SECONDS)) {
                children.forEach(ProcessHandle::destroyForcibly);
                p.destroyForcibly().waitFor(3, TimeUnit.SECONDS);
            }
            for (ProcessHandle c : children) c.onExit().get(3, TimeUnit.SECONDS);
        } catch (Exception ignored) {
        }
    }

    /**
     * Removes what a stopped download left behind (.part, .ytdl, unmerged streams). macOS privacy (TCC) may not let
     * the app list the folder, but files can be removed by exact path, so it deletes the paths the tool announced.
     */
    static void deletePartials(List<String> destinations, Listener l) {
        deletePartials(destinations, 0, l);
    }

    /**
     * Also the fragment files of a download with concurrent fragments ("dest.part-Frag7", "dest.part-Frag7.part"),
     * by exact name (the folder may not be listable): left behind they were reused by the next run, even one at
     * another quality, which mixed resolutions in one file.
     */
    static void deletePartials(List<String> destinations, int fragments, Listener l) {
        List<String> paths;
        synchronized (destinations) {
            paths = new ArrayList<>(destinations);
        }
        for (String d : paths) {
            for (String candidate : new String[]{d, d + ".part", d + ".ytdl", d + ".part.ytdl"}) {
                try {
                    if (Files.deleteIfExists(Path.of(candidate))) l.log("Deleted partial " + candidate);
                } catch (IOException | RuntimeException e) {
                    l.log("ERROR deleting " + candidate + ": " + e);
                }
            }
            int deleted = 0;
            for (int i = 1; i <= fragments; i++) {
                for (String frag : new String[]{d + ".part-Frag" + i, d + ".part-Frag" + i + ".part"}) {
                    try {
                        if (Files.deleteIfExists(Path.of(frag))) deleted++;
                    } catch (IOException | RuntimeException ignored) {
                    }
                }
            }
            if (deleted > 0) l.log("Deleted " + deleted + " fragment files of " + d);
        }
    }

    /**
     * A file the tools leave only while working, so one found when nothing runs is a leftover: "x.mp4.part",
     * "x.mp4.ytdl", "x.mp4.part-Frag12", "x.mp4.part-Frag12.part", "x.temp.mp4" (yt-dlp's fixup), "x.mp4.part.ytdl".
     * Finished videos and yt-dlp's per-format intermediates ("x.f137.mp4") are never counted: those may be wanted.
     */
    public static boolean isLeftover(String fileName) {
        return LEFTOVER.matcher(fileName).find();
    }

    private static final Pattern LEFTOVER =
            Pattern.compile("(\\.part|\\.ytdl|\\.part-Frag\\d+(\\.part)?|\\.temp\\.[A-Za-z0-9]{2,4})$");

    /** The temporary cookie copies {@link #run} writes ("instatray-cookies-123.txt"), deleted when a run ends. */
    public static boolean isCookieCopy(String fileName) {
        return fileName.matches("instatray-cookies-\\d+\\.txt");
    }

    /** Free space below this is "the disk is full" for a failure that doesn't say why. */
    static final long MIN_FREE_BYTES = 512L * 1024 * 1024;

    /**
     * A failure with this little space left is the disk's: a run needs room for its biggest file again (a fixup or a
     * merge writes a new copy), and ffmpeg's "Conversion failed!" doesn't always say it ran out.
     */
    static boolean lowOnSpace(long usableBytes, long biggestFile) {
        return usableBytes >= 0 && usableBytes < Math.max(MIN_FREE_BYTES, biggestFile);
    }

    /** lowOnSpace for the output folder and the files the run announced; false when the space can't be read. */
    private static boolean lowOnSpace(Path outDir, List<String> destinations) {
        long biggest = 0;
        List<String> paths;
        synchronized (destinations) {
            paths = new ArrayList<>(destinations);
        }
        for (String d : paths) {
            for (String f : new String[]{d, d + ".part"}) {
                try {
                    Path p = Path.of(f);
                    if (Files.isRegularFile(p)) biggest = Math.max(biggest, Files.size(p));
                } catch (IOException | RuntimeException ignored) {
                }
            }
        }
        try {
            return lowOnSpace(Files.getFileStore(outDir).getUsableSpace(), biggest);
        } catch (IOException | RuntimeException e) {
            return false;
        }
    }

    /** Next piece of output ending in "\n" or "\r"; null at end of stream. */
    static String readSegment(Reader r) throws IOException {
        StringBuilder sb = new StringBuilder();
        int c;
        while ((c = r.read()) != -1) {
            if (c == '\n' || c == '\r') return sb.toString();
            sb.append((char) c);
        }
        return sb.length() > 0 ? sb.toString() : null;
    }

    /** What one run's output said: files, announced destinations, title, last line, the last lines. */
    /** "[download] /x.mp4 has already been downloaded" or "[FixupM3u8] Fixing … of \"/x.mp4\"". */
    private static final Pattern MENTIONED_FILE =
            Pattern.compile("^\\[download\\] (.+) has already been downloaded$|^\\[Fixup\\w*\\] .* of \"(.+)\"$");
    private static final Pattern TOTAL_FRAGMENTS = Pattern.compile("^\\[\\w+\\] Total fragments: (\\d{1,6})");

    private static final class Output {
        private static final int MAX_LINES = 400;
        private final boolean gallery;
        private final Listener l;
        private final Progress progress = new Progress();
        final List<String> files = Collections.synchronizedList(new ArrayList<>());
        final List<String> destinations = Collections.synchronizedList(new ArrayList<>());
        final Deque<String> all = new ArrayDeque<>();
        /** Files the run worked on without announcing them (already there, being fixed): sizes only, never deleted. */
        final List<String> mentioned = Collections.synchronizedList(new ArrayList<>());
        /** "[hlsnative] Total fragments: N": with concurrent fragments each one is its own ".part-FragK" file. */
        volatile int fragments;
        volatile String title = "";
        volatile String tail = "";
        volatile IOException error;
        volatile boolean stopping;

        Output(boolean gallery, Listener l) {
            this.gallery = gallery;
            this.l = l;
        }

        void read(Process p) {
            try (Reader r = new InputStreamReader(p.getInputStream(), StandardCharsets.UTF_8)) {
                String line;
                // gallery-dl redraws its progress with "\r", so the output is split on "\r" as well as "\n"
                while ((line = readSegment(r)) != null) {
                    if (!line.isBlank()) take(line);
                }
            } catch (IOException e) {
                if (!stopping) error = e; // killing the tool usually ends the read with an error
            }
        }

        private void take(String line) {
            if (gallery) {
                Progress.Update u = Progress.galleryDl(line);
                if (u != null) {
                    l.progress(u.fraction(), u.speed(), u.eta());
                    return;
                }
                String trimmed = line.strip();
                if (line.startsWith("  ") && isAbsolutePath(trimmed)) { // file about to be written
                    announce(trimmed);
                    title = Path.of(trimmed).getFileName().toString();
                    l.title(title);
                }
                if ((trimmed.startsWith("✔ ") || trimmed.startsWith("* ")) && isAbsolutePath(trimmed.substring(2))) {
                    String f = trimmed.substring(2);
                    if (Files.exists(Path.of(f))) files.add(f);
                }
            }
            if (line.startsWith(TITLE_PREFIX)) {
                title = line.substring(TITLE_PREFIX.length()).strip();
                l.title(title);
                return;
            }
            if (line.startsWith(FOUND_PREFIX)) {
                remember(line);
                l.line(line);
                return;
            }
            Progress.Update u = progress.ytDlp(line);
            if (u != null) {
                l.progress(u.fraction(), u.speed(), u.eta());
                return;
            }
            progress.onLine(line);
            Matcher fm = TOTAL_FRAGMENTS.matcher(line);
            if (fm.find()) fragments = Math.max(fragments, Integer.parseInt(fm.group(1)));
            Matcher mm = MENTIONED_FILE.matcher(line);
            if (mm.find()) mentioned.add(mm.group(1) != null ? mm.group(1) : mm.group(2));
            if (line.startsWith("[download] Destination: ")) {
                announce(line.substring("[download] Destination: ".length()).trim());
            }
            remember(line);
            l.line(line);
            if (isAbsolutePath(line) && Files.exists(Path.of(line))) files.add(line);
            // gallery-dl marks files it already has with "# "
            if (gallery && line.startsWith("# ") && isAbsolutePath(line.substring(2))
                    && Files.exists(Path.of(line.substring(2)))) {
                files.add(line.substring(2));
            }
            tail = line;
        }

        private void announce(String path) {
            destinations.add(path);
            l.destination(path);
        }

        private void remember(String line) {
            synchronized (all) {
                if (all.size() >= MAX_LINES) all.removeFirst();
                all.addLast(line);
            }
        }
    }
}
