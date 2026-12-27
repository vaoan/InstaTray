package instatray.core;

import java.io.IOException;
import java.io.InputStreamReader;
import java.io.Reader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Deque;
import java.util.List;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** What one run's output said: files, announced destinations, title, last line, the last lines. */
final class FetchOutput {
    /** "[download] /x.mp4 has already been downloaded" or "[FixupM3u8] Fixing … of \"/x.mp4\"". */
    private static final Pattern MENTIONED_FILE =
            Pattern.compile("^\\[download\\] (.+) has already been downloaded$|^\\[Fixup\\w*\\] .* of \"(.+)\"$");
    private static final Pattern TOTAL_FRAGMENTS = Pattern.compile("^\\[\\w+\\] Total fragments: (\\d{1,6})");
    private static final int MAX_LINES = 400;
    private final boolean gallery;
    private final Fetch.Listener l;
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

    FetchOutput(boolean gallery, Fetch.Listener l) {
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
        if (gallery && galleryDl(line)) return;
        if (announcement(line) || ytDlpProgress(line)) return;
        progress.onLine(line);
        notes(line);
        remember(line);
        l.line(line);
        saved(line);
        tail = line;
    }

    /** gallery-dl's own lines: progress (true: nothing else to read in it), a file starting, a file saved. */
    private boolean galleryDl(String line) {
        Progress.Update u = Progress.galleryDl(line);
        if (u != null) {
            report(u);
            return true;
        }
        String trimmed = line.strip();
        if (line.startsWith("  ") && Fetch.isAbsolutePath(trimmed)) { // file about to be written
            announce(trimmed);
            title = Path.of(trimmed).getFileName().toString();
            l.title(title);
        }
        if (trimmed.startsWith("✔ ") || trimmed.startsWith("* ")) addIfThere(trimmed.substring(2));
        return false;
    }

    /** The lines the command line asked yt-dlp to print: the title, and what the Generic extractor found. */
    private boolean announcement(String line) {
        if (line.startsWith(Fetch.TITLE_PREFIX)) {
            title = line.substring(Fetch.TITLE_PREFIX.length()).strip();
            l.title(title);
            return true;
        }
        if (line.startsWith(Fetch.PUBLISHED_PREFIX)) {
            String date = Fetch.uploadDate(line.substring(Fetch.PUBLISHED_PREFIX.length()));
            if (date != null) l.published(date);
            return true;
        }
        if (line.startsWith(Fetch.AUTHOR_PREFIX)) {
            String author = Fetch.author(line.substring(Fetch.AUTHOR_PREFIX.length()));
            if (author != null) l.author(author);
            return true;
        }
        if (line.startsWith(Fetch.FOUND_PREFIX)) {
            remember(line);
            l.line(line);
            return true;
        }
        return false;
    }

    private boolean ytDlpProgress(String line) {
        Progress.Update u = progress.ytDlp(line);
        if (u == null) return false;
        report(u);
        return true;
    }

    private void report(Progress.Update u) {
        l.progress(u.fraction(), u.speed(), u.eta());
    }

    /** What a line tells about the files on disk: fragments, files touched, the next destination. */
    private void notes(String line) {
        Matcher fm = TOTAL_FRAGMENTS.matcher(line);
        if (fm.find()) fragments = Math.max(fragments, Integer.parseInt(fm.group(1)));
        Matcher mm = MENTIONED_FILE.matcher(line);
        if (mm.find()) mentioned.add(mm.group(1) != null ? mm.group(1) : mm.group(2));
        if (line.startsWith(Progress.DESTINATION + " ")) {
            announce(line.substring(Progress.DESTINATION.length() + 1).trim());
        }
    }

    /** A finished file: yt-dlp prints its path alone on a line; gallery-dl marks the ones it already has with "# ". */
    private void saved(String line) {
        addIfThere(line);
        if (gallery && line.startsWith("# ")) addIfThere(line.substring(2));
    }

    private void addIfThere(String path) {
        if (Fetch.isAbsolutePath(path) && Files.exists(Path.of(path))) files.add(path);
    }

    /** Every file the run wrote or touched (announced, already there, being fixed): for sizes only. */
    List<String> workedOn() {
        List<String> worked = snapshot(destinations);
        worked.addAll(snapshot(mentioned));
        return worked;
    }

    /** The files announced so far: a copy, as the reader may still be adding to them. */
    List<String> announced() {
        return snapshot(destinations);
    }

    /** A copy of one of the synchronized lists the reader may still be adding to. */
    private static List<String> snapshot(List<String> list) {
        synchronized (list) {
            return new ArrayList<>(list);
        }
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
}
