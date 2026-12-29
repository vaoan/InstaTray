package instatray.core;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.InterruptedIOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.TimeUnit;
import java.util.function.Function;
import java.util.regex.Pattern;

/** Questions about a video that need a tool but download nothing, and the conversion to mp4. */
final class Media {
    private Media() {
    }

    /** How long {@link #plannedHeight} waits when the request has no limit. */
    private static final Duration PLANNED_HEIGHT_LIMIT = Duration.ofSeconds(60);
    /** How long {@link #details} and {@link #publishedDate} wait when the request has no limit. */
    private static final Duration DETAILS_LIMIT = Duration.ofSeconds(45);
    /** How long ffprobe may take to read a file's height. */
    private static final Duration FFPROBE_LIMIT = Duration.ofSeconds(20);
    /**
     * How long a finished command's output may still take to be read to its end: a child it left running may hold the
     * pipe open long after it exited (Rust: media.rs OUTPUT_DRAIN, the same).
     */
    private static final long OUTPUT_DRAIN_MS = 2000;
    /** A line that is a whole number ("720"). */
    private static final Pattern NUMBER = Pattern.compile("\\d{1,5}");
    /** A file name's extension, with its dot. */
    private static final Pattern EXTENSION = Pattern.compile("\\.[A-Za-z0-9]+$");

    /** See {@link Fetch#plannedHeight}. */
    static int plannedHeight(Fetch.Request r, Tools tools) throws InterruptedException {
        String out = ask(r, tools, Commands::plannedHeight, PLANNED_HEIGHT_LIMIT);
        return out == null ? 0 : lastNumber(out);
    }

    /** See {@link Fetch#publishedDate}. */
    static String publishedDate(Fetch.Request r, Tools tools) throws InterruptedException {
        String out = ask(r, tools, Commands::publishedDate, DETAILS_LIMIT);
        return out == null ? null : lastAnswer(out, Fetch::uploadDate);
    }

    /** See {@link Fetch#details}. */
    static Fetch.Details details(Fetch.Request r, Tools tools) throws InterruptedException {
        String out = ask(r, tools, Commands::details, DETAILS_LIMIT);
        return out == null ? null : lastAnswer(out, Media::detailsLine);
    }

    /** "date TAB author" with a date or yt-dlp's "NA" before the tab; null for anything else (noise). */
    private static Fetch.Details detailsLine(String line) {
        int tab = line.indexOf('\t');
        if (tab < 0) return null;
        String date = line.substring(0, tab).strip();
        String published = Fetch.uploadDate(date);
        if (published == null && !date.equals("NA")) return null;
        return new Fetch.Details(published, Fetch.author(line.substring(tab + 1)));
    }

    /** The answer read from the last line that gives one (null for the others), or null when none does. */
    private static <T> T lastAnswer(String output, Function<String, T> read) {
        T found = null;
        for (String line : output.split("\\R")) {
            T t = read.apply(line);
            if (t != null) found = t;
        }
        return found;
    }

    /** A command line of {@link Commands} asking yt-dlp something without downloading. */
    private interface Question {
        List<String> command(Fetch.Request r, Tools tools, Path cookiesCopy);
    }

    /**
     * yt-dlp's output to a question (with the request's cookies, within its limit or {@code defaultLimit}), or null
     * when it can't be asked or the run failed: gallery-dl sites, no yt-dlp, no cookie copy, the tool not starting.
     */
    private static String ask(Fetch.Request r, Tools tools, Question question, Duration defaultLimit)
            throws InterruptedException {
        if (r.link().site().engine() == Engine.GALLERY_DL || tools.ytDlp() == null) return null;
        try (CookieCopy cookies = CookieCopy.of(r)) {
            ProcessBuilder pb = Processes.builder(question.command(r, tools, cookies.file())).redirectErrorStream(true);
            pb.environment().putAll(tools.environment());
            return runQuietly(pb, r.limit() == null ? defaultLimit : r.limit());
        } catch (IOException e) {
            return null;
        }
    }

    /** See {@link Fetch#videoHeight}. */
    static int videoHeight(Path file, String ffmpeg) throws InterruptedException {
        if (ffmpeg == null || file == null || !Files.isRegularFile(file)) return 0;
        Path ffprobe = ffprobeFor(Path.of(ffmpeg));
        if (!Files.isExecutable(ffprobe)) return 0;
        try {
            List<String> cmd = List.of(ffprobe.toString(), "-v", "error", "-select_streams", "v:0",
                    "-show_entries", "stream=height", "-of", "csv=p=0", file.toString());
            return lastNumber(runQuietly(Processes.builder(cmd).redirectErrorStream(true), FFPROBE_LIMIT));
        } catch (IOException e) {
            return 0;
        }
    }

    /** The ffprobe next to an ffmpeg ("/opt/homebrew/bin/ffmpeg" → ".../ffprobe"); it may not exist. */
    static Path ffprobeFor(Path ffmpeg) {
        Path name = ffmpeg.getFileName();
        return ffmpeg.resolveSibling(name == null ? "" : name.toString().replace("ffmpeg", "ffprobe"));
    }

    /** The output of a short command, or "" when it ran past the limit (it is killed). */
    private static String runQuietly(ProcessBuilder pb, Duration limit) throws IOException, InterruptedException {
        Process p = pb.start();
        StringBuilder out = new StringBuilder();
        Thread reader = new Thread(() -> {
            try (BufferedReader in =
                         new BufferedReader(new InputStreamReader(p.getInputStream(), StandardCharsets.UTF_8))) {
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
            if (!p.waitFor(limit.toMillis(), TimeUnit.MILLISECONDS)) {
                Processes.killAndWait(p);
                return "";
            }
            reader.join(OUTPUT_DRAIN_MS);
        } catch (InterruptedException e) {
            Processes.killAndWait(p);
            throw e;
        }
        synchronized (out) {
            return out.toString();
        }
    }

    /** The last line that is a whole number ("720"), 0 when none ("NA", errors). */
    static int lastNumber(String output) {
        Integer n = lastAnswer(output,
                line -> NUMBER.matcher(line.trim()).matches() ? Integer.valueOf(line.trim()) : null);
        return n == null ? 0 : n;
    }

    /** See {@link Fetch#toPlayableMp4}. */
    static Path toPlayableMp4(Path file, String ffmpeg) throws IOException {
        String name = file.toString();
        if (name.toLowerCase(Locale.ROOT).endsWith(".mp4") || ffmpeg == null) return file;
        Path out = Path.of(EXTENSION.matcher(name).replaceFirst("") + ".mp4");
        List<String> cmd = List.of(ffmpeg, "-y", "-loglevel", "error", "-i", name,
                "-c:v", "libx264", "-pix_fmt", "yuv420p", "-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2",
                "-c:a", "aac", "-movflags", "+faststart", out.toString());
        Process p = Processes.builder(cmd).redirectErrorStream(true).start();
        // read on its own thread, so that this one waits where an interrupt (the cancel) reaches it
        byte[][] output = {new byte[0]};
        Thread reader = new Thread(() -> {
            try {
                output[0] = p.getInputStream().readAllBytes();
            } catch (IOException ignored) {
            }
        }, "ffmpeg-output");
        reader.setDaemon(true);
        reader.start();
        try {
            int exit = p.waitFor();
            reader.join();
            if (exit == 0 && Files.exists(out)) {
                Files.deleteIfExists(file);
                return out;
            }
        } catch (InterruptedException e) {
            Processes.killAndWait(p);
            Files.deleteIfExists(out); // half-written by the stopped ffmpeg
            Thread.currentThread().interrupt();
            throw new InterruptedIOException(Fetch.CANCELLED);
        }
        throw new IOException(new String(output[0], StandardCharsets.UTF_8).trim());
    }
}
