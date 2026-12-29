package instatray.core;

import java.io.File;
import java.io.IOException;
import java.io.InterruptedIOException;
import java.io.StringReader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicReference;

/** Fetch: the command lines (name tag) and runs of fake tools (shell scripts in a temp folder). */
final class FetchTest {

    /** A record with these components implements Tools; {@code environment} overrides the default. */
    record FakeTools(String ytDlp, String galleryDl, String ffmpeg, Map<String, String> environment) implements Tools {}

    /** Records what Fetch reports. */
    static class Recorder implements Fetch.Listener {
        final List<String> progress = Collections.synchronizedList(new ArrayList<>());
        final List<String> lines = Collections.synchronizedList(new ArrayList<>());
        final List<String> destinations = Collections.synchronizedList(new ArrayList<>());
        volatile String title = "";
        final List<String> authors = Collections.synchronizedList(new ArrayList<>());

        @Override
        public void author(String name) {
            authors.add(name);
        }

        @Override
        public void progress(double fraction, String speed, String eta) {
            progress.add(Progress.percent(fraction) + "|" + speed + "|" + eta);
        }

        @Override
        public void title(String title) {
            this.title = title;
        }

        @Override
        public void line(String rawOutputLine) {
            lines.add(rawOutputLine);
        }

        @Override
        public void destination(String path) {
            destinations.add(path);
        }
    }

    static final Link YT = new Link(Site.YOUTUBE, "yt:dQw4w9WgXcQ", "https://www.youtube.com/watch?v=dQw4w9WgXcQ");
    static final Link PIXIV = new Link(Site.PIXIV, "px:1", "https://www.pixiv.net/artworks/1");

    public static void main(String[] args) throws Exception {
        Path dir = Check.tempDir("instatray-fetch-test");
        commands(dir);
        segments();
        lowSpace();
        leftovers();
        publishedDates();
        environment();
        if (Check.POSIX) { // these run shell scripts in place of yt-dlp / gallery-dl / ffmpeg
            done(dir);
            galleryDone(dir);
            failures(dir);
            cancel(dir);
            queries(dir);
            xGuest(dir);
            timeout(dir);
            playableMp4(dir);
        } else {
            Check.skip("done, galleryDone, failures, cancel, queries, xGuest, timeout, playableMp4",
                    "the fake tools are shell scripts");
        }
        Check.done();
    }

    static void commands(Path dir) {
        Tools tools = new FakeTools("/bin/yt-dlp", "/bin/gallery-dl", "/bin/ffmpeg", Map.of());
        List<String> plain = Fetch.command(new Fetch.Request(YT, dir, null, null, null), tools, null);
        Check.eq("ytDlpFirst", "/bin/yt-dlp", plain.get(0));
        Check.eq("ytDlpTemplate", dir + "/" + Site.YOUTUBE.template(), after(plain, "-o"));
        Check.eq("ytDlpUrlLast", YT.url(), plain.get(plain.size() - 1));
        Check.eq("ytDlpOptionsEnd", "--", plain.get(plain.size() - 2));
        Check.eq("ffmpegLocation", "/bin/ffmpeg", after(plain, "--ffmpeg-location"));
        Check.that("noCookies", !plain.contains("--cookies"), plain.toString());
        // a file left by a run that died in its fixup (disk full) gets fixed when the link is retried
        Check.eq("fixupForce", "force", after(plain, "--fixup"));
        Check.eq("qualityBest", "bv*+ba/b", after(plain, "-f"));
        List<String> capped = Fetch.command(new Fetch.Request(YT, dir, null, null, null, Quality.P720), tools, null);
        Check.eq("qualityCap", "bv*[height<=720]+ba/b[height<=720]/bv*+ba/b", after(capped, "-f"));
        Check.eq("qualityNullIsBest", Quality.BEST, new Fetch.Request(YT, dir, null, null, null, null).quality());
        Check.eq("qualityParse", Quality.P1080, Quality.parse("P1080"));
        Check.that("oneFragmentByDefault", !plain.contains("--concurrent-fragments"), plain.toString());
        List<String> fast =
                Fetch.command(new Fetch.Request(YT, dir, null, null, null, null, Fetch.FAST_FRAGMENTS), tools, null);
        Check.eq("fastFragments", String.valueOf(Fetch.FAST_FRAGMENTS), after(fast, "--concurrent-fragments"));
        Check.that("galleryNoFragments",
                !Fetch.command(new Fetch.Request(PIXIV, dir, null, null, null, null, 8), tools, null)
                        .contains("--concurrent-fragments"), "gallery-dl has no such option");
        Check.eq("qualityParseUnknown", Quality.BEST, Quality.parse("8K"));

        List<String> tagged =
                Fetch.command(new Fetch.Request(YT, dir, "chat 5%", null, null), tools, Path.of("/c.txt"));
        Check.eq("ytDlpNameTag", dir + "/%(title).80B_[%(id)s] [chat 5%%].%(ext)s", after(tagged, "-o"));
        Check.eq("cookieCopy", Path.of("/c.txt").toString(), after(tagged, "--cookies"));

        List<String> gallery = Fetch.command(new Fetch.Request(PIXIV, dir, "a/b{c}", null, null), tools, null);
        Check.eq("galleryFirst", "/bin/gallery-dl", gallery.get(0));
        Check.eq("galleryDir", dir.toString(), after(gallery, "-D"));
        Check.eq("galleryNameTag", "{category}_{id}{num:?_//} [a_b{{c}}].{extension}", after(gallery, "-f"));
        Check.eq("galleryPlain", Fetch.GALLERY_DL_FILENAME,
                after(Fetch.command(new Fetch.Request(PIXIV, dir, null, null, null), tools, null), "-f"));
        Check.that("galleryNoFfmpeg", !gallery.contains("--ffmpeg-location"), gallery.toString());
        Check.eq("galleryOptionsEnd", "--", gallery.get(gallery.size() - 2));
        // A link can never pass for an option, whatever it says (an app may hand over text it didn't write).
        Link sneakyLink = new Link(Site.OTHER, "other:x", "--exec=rm -rf ~");
        List<String> sneaky = Fetch.command(new Fetch.Request(sneakyLink, dir, null, null, null), tools, null);
        Check.eq("sneakyAfterEnd", "--", sneaky.get(sneaky.size() - 2));

        List<String> embed = Fetch.command(new Fetch.Request(new Link(Site.EMBED, "embed:e.com:1", "https://e.com/v"),
                dir, null, null, null), tools, null);
        Check.eq("catchAllCapped", "1:" + Fetch.CATCH_ALL_MAX_ITEMS, after(embed, "--playlist-items"));
    }

    static void segments() throws Exception {
        StringReader r = new StringReader(" 10%\r 20%\nlast");
        Check.eq("segments", List.of(" 10%", " 20%", "last"),
                List.of(FetchOutput.readSegment(r), FetchOutput.readSegment(r), FetchOutput.readSegment(r)));
        Check.eq("segmentsEnd", null, FetchOutput.readSegment(r));
    }

    static void done(Path dir) throws Exception {
        Path out = Files.createDirectories(dir.resolve("done"));
        Path tool = Check.script(dir, "yt-dlp-done", """
                f="$FAKE_OUT/clip [tag].mp4"
                echo "TITLE Fake clip"
                echo "AUTHOR  horse dentist "
                echo "[download] Destination: $f"
                echo "PROG 512 1024 2048 3"
                printf video > "$f"
                echo "$f"
                """);
        Recorder rec = new Recorder();
        Fetch.Result res = Fetch.run(new Fetch.Request(YT, out, "tag", null, null),
                new FakeTools(tool.toString(), null, null, Map.of("FAKE_OUT", out.toString())), rec);
        Path file = out.resolve("clip [tag].mp4");
        Check.eq("doneOutcome", Fetch.Outcome.DONE, res.outcome());
        Check.eq("doneFiles", List.of(file), res.files());
        Check.eq("doneTitle", "Fake clip", res.title());
        Check.eq("doneProgress", List.of("50|2 KB/s|0:03"), rec.progress);
        Check.eq("doneDestination", List.of(file.toString()), rec.destinations);
        Check.eq("doneAuthor", List.of("horse dentist"), rec.authors);
        Check.that("doneLines",
                rec.lines.contains(file.toString()) && rec.lines.stream().noneMatch(l -> l.startsWith("PROG")),
                rec.lines.toString());
    }

    static void galleryDone(Path dir) throws Exception {
        Path out = Files.createDirectories(dir.resolve("gallery"));
        Path tool = Check.script(dir, "gallery-dl-done", """
                f="$FAKE_OUT/pixiv_1.mp4"
                echo "  $f"
                printf ' 45%%  1.20MB 300.00kB/s\\r'
                printf video > "$f"
                echo "✔ $f"
                """);
        Recorder rec = new Recorder();
        Fetch.Result res = Fetch.run(new Fetch.Request(PIXIV, out, null, null, null),
                new FakeTools(null, tool.toString(), null, Map.of("FAKE_OUT", out.toString())), rec);
        Check.eq("galleryOutcome", Fetch.Outcome.DONE, res.outcome());
        Check.eq("galleryFiles", List.of(out.resolve("pixiv_1.mp4")), res.files());
        Check.eq("galleryTitleIsFileName", "pixiv_1.mp4", rec.title);
        Check.eq("galleryProgress", List.of("45|300.00 KB/s|"), rec.progress);
    }

    static void failures(Path dir) throws Exception {
        Path tool = Check.script(dir, "yt-dlp-fail", """
                echo "$FAKE_MSG"
                exit 1
                """);
        Fetch.Result missing = Fetch.run(new Fetch.Request(YT, dir, null, null, null),
                new FakeTools(null, null, null, Map.of()), new Recorder());
        Check.eq("missingTool",
                new Fetch.Result(Fetch.Outcome.FAILED_PERMANENT, "yt-dlp" + Fetch.NOT_INSTALLED, List.of(), ""),
                missing);
        Fetch.Result notFound = Fetch.run(new Fetch.Request(YT, dir, null, null, null),
                new FakeTools(tool.toString(), null, null,
                        Map.of("FAKE_MSG", "ERROR: [youtube] x: HTTP Error 404: Not Found")), new Recorder());
        Check.eq("notFoundPermanent", Fetch.Outcome.FAILED_PERMANENT, notFound.outcome());
        Check.eq("notFoundReason", Fetch.NOT_FOUND, notFound.reason());
        // YouTube's answer for a video that isn't there: asking again gets the same, so it is not retried
        Fetch.Result gone = Fetch.run(new Fetch.Request(YT, dir, null, null, null),
                new FakeTools(tool.toString(), null, null,
                        Map.of("FAKE_MSG", "ERROR: [youtube] x: This video is unavailable")), new Recorder());
        Check.eq("gone", new Fetch.Result(Fetch.Outcome.FAILED_PERMANENT, Fetch.NOT_FOUND, List.of(), ""), gone);
        Fetch.Result transientError = Fetch.run(new Fetch.Request(YT, dir, null, null, null),
                new FakeTools(tool.toString(), null, null,
                        Map.of("FAKE_MSG", "ERROR: HTTP Error 503: Service Unavailable")), new Recorder());
        Check.eq("transient",
                new Fetch.Result(Fetch.Outcome.FAILED, "HTTP Error 503: Service Unavailable", List.of(), ""),
                transientError);
        // A post of photos only (an Instagram carousel): each item fails on its own and the last line is the playlist's
        // end, so the last line alone read as a failure worth retrying, tried again for days.
        Link carousel = new Link(Site.INSTAGRAM, "ig:DWFGzEJjko4", "https://www.instagram.com/p/DWFGzEJjko4/");
        Fetch.Result photos = Fetch.run(new Fetch.Request(carousel, dir, null, null, null),
                new FakeTools(tool.toString(), null, null, Map.of("FAKE_MSG", """
                        [download] Downloading item 1 of 2
                        ERROR: [Instagram] DWE5R9ljl9R: No video formats found!; please report this issue on  https://\
                        github.com/yt-dlp/yt-dlp/issues?q=
                        [download] Downloading item 2 of 2
                        ERROR: [Instagram] DWE5R9lDrj5: No video formats found!; please report this issue on  https://\
                        github.com/yt-dlp/yt-dlp/issues?q=
                        [download] Finished downloading playlist: Post by superherodex""")), new Recorder());
        Check.eq("photosOnlyPermanent", Fetch.Outcome.FAILED_PERMANENT, photos.outcome());
        Check.eq("photosOnlyReason", Fetch.NO_VIDEO_IN_POST, photos.reason());
        // yt-dlp from pip without its solver scripts: YouTube offers only storyboards; retrying never helps
        Fetch.Result solver = Fetch.run(new Fetch.Request(YT, dir, null, null, null), new FakeTools(tool.toString(),
                null, null, Map.of("FAKE_MSG", """
                        WARNING: [youtube] x: n challenge solving failed: Some formats may be missing.
                        WARNING: Only images are available for download. use --list-formats to see them
                        ERROR: [youtube] x: Requested format is not available. Use --list-formats for a list of \
                        available formats""")),
                new Recorder());
        Check.eq("jsSolver", new Fetch.Result(Fetch.Outcome.FAILED_PERMANENT, Fetch.JS_SOLVER, List.of(), ""), solver);
        // A full disk while yt-dlp saves its cookie jar: the path names "cookies", which read as "sign in again".
        Fetch.Result diskFull = Fetch.run(new Fetch.Request(YT, dir, null, null, null), new FakeTools(tool.toString(),
                null, null, Map.of("FAKE_MSG", """
                        ERROR: Postprocessing: Conversion failed!
                            self.cookiejar.save()
                        OSError: [Errno 28] No space left on device: '/tmp/cookies-session.txt'""")), new Recorder());
        Check.eq("diskFullPermanent", Fetch.Outcome.FAILED_PERMANENT, diskFull.outcome());
        Check.eq("diskFullReason", Fetch.DISK_FULL, diskFull.reason());
    }

    /** Interrupting the calling thread while the tool runs kills it (and its child) and deletes the partial file. */
    static void cancel(Path dir) throws Exception {
        Path out = Files.createDirectories(dir.resolve("cancel"));
        Path tool = Check.script(dir, "yt-dlp-sleep", """
                f="$FAKE_OUT/long.mp4"
                echo "[hlsnative] Total fragments: 3"
                echo "[download] Destination: $f"
                printf x > "$f.part"
                printf x > "$f.part-Frag1"
                printf x > "$f.part-Frag3.part"
                sleep 1000 &
                echo "CHILD $!"
                echo "PID $$"
                echo READY
                wait
                """);
        CountDownLatch ready = new CountDownLatch(1);
        List<Long> pids = Collections.synchronizedList(new ArrayList<>());
        Recorder rec = new Recorder() {
            @Override
            public void line(String line) {
                super.line(line);
                if (line.startsWith("CHILD ") || line.startsWith("PID ")) pids.add(Long.parseLong(line.split(" ")[1]));
                if (line.equals("READY")) ready.countDown();
            }
        };
        AtomicReference<Fetch.Result> result = new AtomicReference<>();
        AtomicBoolean stillInterrupted = new AtomicBoolean(true);
        Thread caller = new Thread(() -> {
            try {
                result.set(Fetch.run(new Fetch.Request(YT, out, null, null, null),
                        new FakeTools(tool.toString(), null, null, Map.of("FAKE_OUT", out.toString())), rec));
            } catch (InterruptedException e) {
                result.set(null);
            }
            stillInterrupted.set(Thread.currentThread().isInterrupted());
        });
        caller.start();
        ready.await();
        Check.that("partialWritten", Files.exists(out.resolve("long.mp4.part")), "");
        caller.interrupt();
        caller.join();
        Check.eq("cancelOutcome", Fetch.Outcome.CANCELLED, result.get() == null ? null : result.get().outcome());
        Check.that("interruptConsumed", !stillInterrupted.get(), "");
        Check.that("partialDeleted", !Files.exists(out.resolve("long.mp4.part")), "");
        // concurrent fragments: left behind, the next run (maybe at another quality) reused them
        Check.that("fragmentsDeleted", !Files.exists(out.resolve("long.mp4.part-Frag1"))
                && !Files.exists(out.resolve("long.mp4.part-Frag3.part")), "");
        Check.eq("bothPidsSeen", 2, pids.size());
        Check.that("toolAndChildKilled",
                pids.stream().noneMatch(pid -> ProcessHandle.of(pid).map(ProcessHandle::isAlive).orElse(false)),
                pids.toString());
    }

    /** A zero time limit stops a tool that would never end by itself. */
    static void timeout(Path dir) throws Exception {
        Path tool = Check.script(dir, "yt-dlp-forever", "exec sleep 1000\n");
        Fetch.Result res = Fetch.run(new Fetch.Request(YT, dir, null, null, Duration.ZERO),
                new FakeTools(tool.toString(), null, null, Map.of()), new Recorder());
        Check.eq("timeoutOutcome", Fetch.Outcome.FAILED, res.outcome());
        Check.eq("timeoutReason", Fetch.TIMED_OUT, res.reason());
    }

    static String after(List<String> cmd, String option) {
        int i = cmd.indexOf(option);
        return i < 0 || i + 1 >= cmd.size() ? null : cmd.get(i + 1);
    }

    /** X hides a sensitive post's video from guests: without cookies "no video" means "log in". */
    static void xGuest(Path dir) throws Exception {
        Path tool = Check.script(dir, "yt-dlp-x", "echo \"$FAKE_MSG\"\nexit 1\n");
        Link x = new Link(Site.X, "x:1", "https://x.com/a/status/1");
        Tools t = new FakeTools(tool.toString(), null, null,
                Map.of("FAKE_MSG", "ERROR: [twitter] 1: No video could be found in this tweet"));
        Check.eq("xGuestNeedsLogin", Fetch.LOGIN_NEEDED,
                Fetch.run(new Fetch.Request(x, dir, null, null, null), t, new Recorder()).reason());
        Path cookies = dir.resolve("x.com_cookies.txt");
        Files.writeString(cookies, "# Netscape HTTP Cookie File\n.x.com\tTRUE\t/\tTRUE\t0\tauth_token\tabc\n");
        Check.eq("xLoggedInNoVideo", Fetch.NO_VIDEO,
                Fetch.run(new Fetch.Request(x, dir, null, cookies, null), t, new Recorder()).reason());
    }

    /** Publication dates and authors: what counts as one, and the command that asks for them. */
    static void publishedDates() {
        Check.eq("uploadDate", "20261220", Fetch.uploadDate(" 20261220\n"));
        for (String no : new String[]{"NA", "", "2026122", "20261320", "20261232", "18991231", "abc20261220", null}) {
            Check.eq("notUploadDate " + no, null, Fetch.uploadDate(no));
        }
        Link l = new Link(Site.YOUTUBE, "yt:abc", "https://youtu.be/abc");
        Tools ytDlp = new FakeTools("yt-dlp", null, null, Map.of());
        Fetch.Request r = new Fetch.Request(l, Path.of("/tmp"), null, null, null);
        List<String> cmd = Fetch.publishedDateCommand(r, ytDlp, null);
        Check.eq("author", "horse dentist", Fetch.author(" horse dentist\n"));
        for (String no : new String[]{"NA", "", "  ", null}) Check.eq("noAuthor " + no, null, Fetch.author(no));
        List<String> details = Fetch.detailsCommand(r, ytDlp, null);
        Check.that("detailsCommand", details.contains("--skip-download") && !details.contains("--no-simulate")
                && details.contains("%(upload_date)s\t" + Fetch.AUTHOR_FIELDS)
                && details.get(details.size() - 1).equals(l.url()), String.valueOf(details));
        Check.that("publishedCommandSkipsDownload", cmd.contains("--skip-download") && cmd.contains("%(upload_date)s")
                && cmd.get(cmd.size() - 1).equals(l.url()) && cmd.get(cmd.size() - 2).equals("--"),
                String.valueOf(cmd));
    }

    /** What a cleanup may delete: only what the tools leave while working. */
    static void leftovers() {
        for (String yes : new String[]{"a [x].mp4.part", "a.mp4.ytdl", "a.mp4.part-Frag12", "a.mp4.part-Frag3.part",
                "a.temp.mp4", "a.mp4.part.ytdl"}) {
            Check.that("leftover " + yes, Fetch.isLeftover(yes), "");
        }
        for (String no : new String[]{"a.mp4", "a.f137.mp4", "party.mp4", "a.part.mp4", "temp.mp4", "a.ytdl.mp4"}) {
            Check.that("notLeftover " + no, !Fetch.isLeftover(no), "");
        }
        Check.that("cookieCopy", Fetch.isCookieCopy("instatray-cookies-9575153311296723921.txt"), "");
        Check.that("notCookieCopy",
                !Fetch.isCookieCopy("instatray-cookies-test123") && !Fetch.isCookieCopy("x.com_cookies.txt"), "");
    }

    /** A failure with the disk (nearly) full is DISK_FULL even when the tool doesn't say so. */
    static void lowSpace() {
        long gb = 1024L * 1024 * 1024;
        Check.that("lowSpaceTiny", Leftovers.lowOnSpace(100L * 1024 * 1024, 0), "");
        Check.that("lowSpaceBiggerFile", Leftovers.lowOnSpace(2 * gb, 4 * gb), "a 4 GB file needs 4 GB to be fixed");
        Check.that("enoughSpace", !Leftovers.lowOnSpace(10 * gb, 4 * gb), "");
        Check.that("unknownSpace", !Leftovers.lowOnSpace(-1, 4 * gb), "");
    }

    /** plannedHeight / details / publishedDate / videoHeight: what yt-dlp would download, and what a file is. */
    static void queries(Path dir) throws Exception {
        Check.eq("lastNumber", 720, Media.lastNumber("[youtube] x: Downloading\n1080\n720\n"));
        Check.eq("lastNumberNA", 0, Media.lastNumber("NA\nERROR: nope\n"));
        Tools fake = new FakeTools("/bin/yt-dlp", null, null, Map.of());
        List<String> cmd =
                Fetch.plannedHeightCommand(new Fetch.Request(YT, dir, null, null, null, Quality.P480), fake, null);
        Check.eq("plannedFormat", Quality.P480.ytDlpFormat(), after(cmd, "-f"));
        Check.eq("plannedPrint", "%(height)s", after(cmd, "--print"));
        Check.that("plannedNoDownload", !cmd.contains("--no-simulate"), cmd.toString());
        Check.eq("plannedUrlLast", "--", cmd.get(cmd.size() - 2));
        Path yt = Check.script(dir, "yt-dlp-height", "echo 'WARNING: x'\necho 480\n");
        Check.eq("plannedHeight", 480, Fetch.plannedHeight(new Fetch.Request(YT, dir, null, null, null, Quality.P480),
                new FakeTools(yt.toString(), null, null, Map.of())));
        Check.eq("plannedGallery", 0, Fetch.plannedHeight(new Fetch.Request(PIXIV, dir, null, null, null), fake));
        Path info = Check.script(dir, "yt-dlp-details", "echo 'WARNING: x\ty'\nprintf '20261220\\thorse dentist\\n'\n");
        Check.eq("details", new Fetch.Details("20261220", "horse dentist"),
                Fetch.details(new Fetch.Request(YT, dir, null, null, null),
                        new FakeTools(info.toString(), null, null, Map.of())));
        Path none = Check.script(dir, "yt-dlp-details-na", "printf 'NA\\tNA\\n'\n");
        Check.eq("detailsNone", new Fetch.Details(null, null),
                Fetch.details(new Fetch.Request(YT, dir, null, null, null),
                        new FakeTools(none.toString(), null, null, Map.of())));
        Path silent = Check.script(dir, "yt-dlp-details-err", "echo 'ERROR: gone'\nexit 1\n");
        Check.eq("detailsNoAnswer", null,
                Fetch.details(new Fetch.Request(YT, dir, null, null, null),
                        new FakeTools(silent.toString(), null, null, Map.of())));
        Check.eq("detailsGallery", null, Fetch.details(new Fetch.Request(PIXIV, dir, null, null, null), fake));
        Path date = Check.script(dir, "yt-dlp-date", "echo NA\necho 20261220\n");
        Check.eq("publishedDate", "20261220",
                Fetch.publishedDate(new Fetch.Request(YT, dir, null, null, null),
                        new FakeTools(date.toString(), null, null, Map.of())));
        Check.eq("publishedDateGallery", null,
                Fetch.publishedDate(new Fetch.Request(PIXIV, dir, null, null, null), fake));
        // ffprobe is looked up next to ffmpeg
        Path ffmpeg = Check.script(dir, "ffmpeg", "exit 0\n");
        Check.script(dir, "ffprobe", "echo 1080\n");
        Path video = dir.resolve("v.mp4");
        Files.writeString(video, "x");
        Check.eq("videoHeight", 1080, Fetch.videoHeight(video, ffmpeg.toString()));
        Check.eq("videoHeightMissing", 0, Fetch.videoHeight(dir.resolve("gone.mp4"), ffmpeg.toString()));
        Check.eq("videoHeightNoFfmpeg", 0, Fetch.videoHeight(video, null));
        Check.eq("ffprobeNextToFfmpeg", Path.of("/opt/x", "ffprobe"), Media.ffprobeFor(Path.of("/opt/x", "ffmpeg")));
        Check.eq("ffprobeExe", Path.of("ffprobe.exe"), Media.ffprobeFor(Path.of("ffmpeg.exe")));
    }

    /** Tools.environment: the tools' folders first on PATH, and Python told to speak UTF-8. */
    static void environment() {
        String sep = File.pathSeparator;
        Path a = Path.of("a"), b = Path.of("b");
        Tools t = new Tools() {
            public String ytDlp() { return a.resolve("yt-dlp").toString(); }
            public String galleryDl() { return a.resolve("gallery-dl").toString(); }
            public String ffmpeg() { return b.resolve("ffmpeg").toString(); }
        };
        Map<String, String> env = t.environment();
        Check.that("envFoldersFirst", env.get("PATH").startsWith(a + sep + b), env.get("PATH"));
        Check.eq("envUtf8", "1", env.get("PYTHONUTF8"));
        Check.eq("envIo", "utf-8", env.get("PYTHONIOENCODING"));
        Tools bare = new Tools() {
            public String ytDlp() { return "yt-dlp"; }
            public String galleryDl() { return null; }
            public String ffmpeg() { return null; }
        };
        Check.eq("envBareName", Objects.requireNonNullElse(System.getenv("PATH"), ""), bare.environment().get("PATH"));
    }

    /** gallery-dl results become mp4 (ffmpeg); interrupting the conversion kills ffmpeg and deletes its output. */
    static void playableMp4(Path dir) throws Exception {
        Path in = Files.createDirectories(dir.resolve("mp4"));
        Path ok = Check.script(dir, "ffmpeg-ok", "for a; do last=$a; done\nprintf mp4 > \"$last\"\n");
        Path gif = Files.writeString(in.resolve("a.gif"), "gif");
        Path made = Fetch.toPlayableMp4(gif, ok.toString());
        Check.that("mp4Made", made.equals(in.resolve("a.mp4")) && Files.exists(made) && !Files.exists(gif),
                String.valueOf(made));
        Check.eq("mp4AlreadyMp4", made, Fetch.toPlayableMp4(made, ok.toString()));
        Path bad = Check.script(dir, "ffmpeg-bad", "echo 'Invalid data found when processing input'\nexit 1\n");
        Path webm = Files.writeString(in.resolve("b.webm"), "webm");
        try {
            Fetch.toPlayableMp4(webm, bad.toString());
            Check.that("mp4FailureThrows", false, "");
        } catch (IOException e) {
            Check.that("mp4FailureSays", e.getMessage().contains("Invalid data"), e.getMessage());
        }
        Check.that("mp4FailureKeepsOriginal", Files.exists(webm) && !Files.exists(in.resolve("b.mp4")), "");
        Check.eq("mp4NoFfmpeg", webm, Fetch.toPlayableMp4(webm, null));

        Path slow = Check.script(dir, "ffmpeg-slow",
                "for a; do last=$a; done\nprintf half > \"$last\"\necho \"PID $$\"\nexec sleep 1000\n");
        Path c = Files.writeString(in.resolve("c.gif"), "gif");
        Path out = in.resolve("c.mp4");
        AtomicReference<Throwable> thrown = new AtomicReference<>();
        AtomicBoolean stillInterrupted = new AtomicBoolean();
        Thread caller = new Thread(() -> {
            try {
                Fetch.toPlayableMp4(c, slow.toString());
            } catch (Throwable e) {
                thrown.set(e);
            }
            stillInterrupted.set(Thread.currentThread().isInterrupted());
        });
        caller.start();
        long end = System.nanoTime() + Duration.ofSeconds(10).toNanos();
        while (!Files.exists(out) && System.nanoTime() < end) Thread.sleep(10);
        caller.interrupt();
        caller.join();
        Check.that("mp4CancelThrows", thrown.get() instanceof InterruptedIOException, String.valueOf(thrown.get()));
        Check.that("mp4CancelInterruptKept", stillInterrupted.get(), "");
        Check.that("mp4CancelDeletesOutput", !Files.exists(out) && Files.exists(c), "");
    }
}
