package instatray.core;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.List;
import java.util.Locale;

/** Questions about a video that need a tool but download nothing, and the conversion to mp4. */
final class Media {
    private Media() {
    }

    /**
     * The video height yt-dlp would download for this request today (same format choice as {@link Fetch#run}), asking the
     * site without downloading anything. 0 when unknown: gallery-dl sites, no yt-dlp, a failure or no answer within
     * the limit (60 s when the request has none). Blocking.
     */
    static int plannedHeight(Fetch.Request r, Tools tools) throws InterruptedException {
        if (r.link().site().engine() == Engine.GALLERY_DL || tools.ytDlp() == null) return 0;
        try (CookieCopy cookies = CookieCopy.of(r)) {
            ProcessBuilder pb = new ProcessBuilder(Commands.plannedHeight(r, tools, cookies.file())).redirectErrorStream(true);
            pb.environment().putAll(tools.environment());
            return lastNumber(runQuietly(pb, r.limit() == null ? Duration.ofSeconds(60) : r.limit()));
        } catch (IOException e) {
            return 0;
        }
    }

    /** See {@link Fetch#publishedDate}. */
    static String publishedDate(Fetch.Request r, Tools tools) throws InterruptedException {
        if (r.link().site().engine() == Engine.GALLERY_DL || tools.ytDlp() == null) return null;
        try (CookieCopy cookies = CookieCopy.of(r)) {
            ProcessBuilder pb = new ProcessBuilder(Commands.publishedDate(r, tools, cookies.file())).redirectErrorStream(true);
            pb.environment().putAll(tools.environment());
            String found = null;
            for (String line : runQuietly(pb, r.limit() == null ? Duration.ofSeconds(45) : r.limit()).split("\\R")) {
                String d = Fetch.uploadDate(line);
                if (d != null) found = d;
            }
            return found;
        } catch (IOException e) {
            return null;
        }
    }

    /** See {@link Fetch#details}. */
    static Fetch.Details details(Fetch.Request r, Tools tools) throws InterruptedException {
        if (r.link().site().engine() == Engine.GALLERY_DL || tools.ytDlp() == null) return null;
        try (CookieCopy cookies = CookieCopy.of(r)) {
            ProcessBuilder pb = new ProcessBuilder(Commands.details(r, tools, cookies.file())).redirectErrorStream(true);
            pb.environment().putAll(tools.environment());
            Fetch.Details found = null;
            for (String line : runQuietly(pb, r.limit() == null ? Duration.ofSeconds(45) : r.limit()).split("\\R")) {
                int tab = line.indexOf('\t');
                if (tab < 0) continue;
                String date = line.substring(0, tab).strip();
                // the answer line: a date or yt-dlp's "NA" before the tab (anything else is noise)
                if (Fetch.uploadDate(date) == null && !date.equals("NA")) continue;
                found = new Fetch.Details(Fetch.uploadDate(date), Fetch.author(line.substring(tab + 1)));
            }
            return found;
        } catch (IOException e) {
            return null;
        }
    }

    /**
     * Height in pixels of a video file's first video stream, read with ffprobe (next to ffmpeg). 0 when unknown:
     * no ffmpeg, no file, not a video.
     */
    static int videoHeight(Path file, String ffmpeg) throws InterruptedException {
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
                Processes.killAndWait(p);
                return "";
            }
            reader.join(2000);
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
        int found = 0;
        for (String line : output.split("\\R")) {
            String t = line.trim();
            if (t.matches("\\d{1,5}")) found = Integer.parseInt(t);
        }
        return found;
    }

    /**
     * Converts a file to mp4 H.264 + AAC with ffmpeg unless it already is mp4 (or ffmpeg is null): GIFs and webm
     * become mp4 and the original is removed. Returns the final path (the same one when nothing was done).
     *
     * @throws IOException with ffmpeg's error output (or the failure's description) when the conversion failed
     */
    static Path toPlayableMp4(Path file, String ffmpeg) throws IOException {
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
}
