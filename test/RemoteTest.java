import instatray.core.Quality;
import instatray.core.Site;
import java.io.BufferedReader;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.function.Predicate;

/**
 * The back/front channel end to end over a real loopback socket: BackLink serving a stub back, RemoteHost as the
 * front's four hosts and Prefs. What the window sees must be what the back has, and every action must reach it.
 */
public class RemoteTest {

    /** The preview stub, recording what the front asks for. */
    static final class Back extends PreviewHost {
        final List<String> calls = new CopyOnWriteArrayList<>();
        volatile boolean paused;

        Back() {
            super(true);
            prefs.onChange(key -> calls.add("pref " + key));
        }

        @Override public boolean isPaused() { return paused; }
        @Override public void setPaused(boolean on) { paused = on; calls.add("paused " + on); }
        @Override public void cancel(Job job) { calls.add("cancel " + job.link.key()); }
        @Override public void move(Job job, int delta) { calls.add("move " + job.link.key() + " " + delta); }
        @Override public void removeFinished(Predicate<Job> which) {
            for (Job j : finishedSnapshot()) if (which.test(j)) calls.add("removeFinished " + j.link.key());
        }
        @Override public void copyToClipboardSilently(String text) { calls.add("copy " + text); }
        @Override public String output(Job job) { return "out of " + job.link.key(); }
        @Override public void extractAudio(Job job, java.util.function.Consumer<AudioExtract.Result> onEdt) {
            onEdt.accept(new AudioExtract.Result(AudioExtract.Outcome.SAVED, Paths.get("/tmp/a.m4a"), "aac", "copy", 1));
        }
        @Override public void submit(String text, Runnable onNothingFound) {
            calls.add("submit " + text);
            if (text.isBlank()) onNothingFound.run();
        }
    }

    public static void main(String[] args) throws Exception {
        Log.to(null); // the prefs log their changes: never into the user's log
        Back back = new Back();
        ServerSocket server = new ServerSocket(0, 5, InetAddress.getLoopbackAddress());
        List<BackLink> links = new CopyOnWriteArrayList<>();
        Thread accept = new Thread(() -> {
            try {
                Socket s = server.accept();
                BufferedReader in = BackLink.reader(s);
                String hello = in.readLine();
                T.eq("frontSaysHello", "front", Json.str(Json.object(hello), "hello"));
                BackLink link = new BackLink(s, new BackLink.Back(back, back, back, back, back.prefs), line -> { });
                links.add(link);
                link.serve(in, () -> { });
            } catch (Exception e) {
                T.check("server", false, String.valueOf(e));
            }
        });
        accept.setDaemon(true);
        accept.start();

        RemoteHost front = RemoteHost.connect(server.getLocalPort());
        T.check("connects", front != null, "no hello from the back");
        List<String> events = new CopyOnWriteArrayList<>();
        CountDownLatch closed = new CountDownLatch(1);
        front.start(events::add, closed::countDown, false);

        // rows: same content, same order, and the same Job objects from one state to the next
        List<Job> q = front.queueSnapshot(), f = front.finishedSnapshot();
        T.eq("queueKeys", keys(back.queueSnapshot()), keys(q));
        T.eq("finishedKeys", keys(back.finishedSnapshot()), keys(f));
        Job dl = q.get(0);
        T.eq("percent", 45, dl.percent);
        T.eq("speed", "2.1 MB/s", dl.speed);
        T.eq("status", Job.Status.DOWNLOADING, dl.status);
        T.eq("ids", back.queueSnapshot().get(0).id, dl.id);
        T.eq("files", List.of("/tmp/baile.mp4"), f.get(0).files);
        T.eq("bytes", 12_582_912L, f.get(0).bytes);
        T.eq("message", "No deja bajar este video fuera de su página", f.get(1).message);

        back.queueSnapshot().get(0).percent = 60;
        Thread.sleep(300); // older than STALE_MS: the next read asks again
        List<Job> q2 = front.queueSnapshot();
        T.check("sameObjectUpdated", q2.get(0) == dl && dl.percent == 60, "percent " + dl.percent);
        back.finishedSnapshot().remove(0);
        Thread.sleep(300);
        T.eq("goneRowsLeave", 2, front.finishedSnapshot().size());

        // the choices come with the state
        Prefs fp = front.prefs();
        T.eq("quality", Quality.P1080, fp.quality());
        T.eq("siteQuality", Quality.P720, fp.siteQuality(Site.YOUTUBE));
        T.eq("noSiteQuality", null, fp.siteQuality(Site.TIKTOK));
        T.eq("watching", true, fp.isWatching());
        T.eq("output", "out of yt:1", front.output(dl));

        // actions reach the back, in order
        front.setPaused(true);
        T.eq("pausedAtOnce", true, front.isPaused());
        front.cancel(dl);
        front.move(q2.get(1), Integer.MIN_VALUE);
        front.removeFinished(j -> j.status == Job.Status.FAILED && j.link.site() == Site.INSTAGRAM);
        fp.setSiteQuality(Site.TIKTOK, Quality.P480);
        fp.setSiteQuality(Site.YOUTUBE, null);
        fp.setChosenCookies(Site.X, Paths.get("/tmp/x cookies.txt"));
        fp.setChosenCookies(Site.X, null);
        fp.setVideosDir(Paths.get("/tmp/Vídeos"));
        fp.setFrontAtStart(false);
        fp.setWatching(false);
        front.copyToClipboardSilently("https://youtu.be/abc");
        fp.setLanguage(Lang.Choice.EN);
        Lang.set(Lang.Choice.ES);
        CountDownLatch nothing = new CountDownLatch(1);
        front.submit("https://youtu.be/xyz", () -> T.check("foundNotReported", false, ""));
        front.submit("  ", nothing::countDown);
        T.check("nothingFoundReported", nothing.await(3, TimeUnit.SECONDS), "no reply");
        Thread.sleep(300);
        front.queueSnapshot(); // a round trip: everything sent before it has been handled
        T.eq("calls", List.of("paused true", "cancel yt:1", "move ig:2 " + Integer.MIN_VALUE,
                "removeFinished ig:5", "pref quality.TIKTOK", "pref quality.YOUTUBE", "pref cookies.X",
                "pref cookies.X", "pref videosDir", "pref frontAtStart", "pref watching", "copy https://youtu.be/abc",
                "pref language", "submit https://youtu.be/xyz", "submit   "), back.calls);
        Lang.set(Lang.Choice.ES); // the back's prefs (same JVM here) applied "en"
        T.eq("backQuality", Quality.P480, back.prefs.siteQuality(Site.TIKTOK));
        T.eq("backQualityCleared", null, back.prefs.siteQuality(Site.YOUTUBE));
        T.eq("backCookiesCleared", null, back.prefs.chosenCookies(Site.X));
        T.eq("backVideosDir", Paths.get("/tmp/Vídeos"), back.prefs.videosDir());
        T.eq("backFrontAtStart", false, back.prefs.frontAtStart());
        T.eq("backWatching", false, back.prefs.isWatching());
        T.eq("frontStillSays", false, fp.isWatching());
        back.prefs.setWatching(true); // changed in the back (the tray menu): the front's copy follows
        Thread.sleep(300);
        front.queueSnapshot();
        T.eq("frontFollows", true, fp.isWatching());

        // callbacks that answer later, some twice
        List<ActionsHost.Inspection> seen = new CopyOnWriteArrayList<>();
        CountDownLatch inspected = new CountDownLatch(1);
        front.inspect(front.finishedSnapshot().get(0), i -> {
            seen.add(i);
            inspected.countDown();
        });
        T.check("inspect", inspected.await(3, TimeUnit.SECONDS) && seen.get(0).fileHeight() == 1080
                && seen.get(0).plannedHeight() == 720 && seen.get(0).canRedownload(), String.valueOf(seen));
        CountDownLatch rows = new CountDownLatch(1);
        List<SetupHost.CookieRow> got = new CopyOnWriteArrayList<>();
        front.cookieRows(r -> {
            got.addAll(r);
            rows.countDown();
        });
        T.check("cookieRows", rows.await(3, TimeUnit.SECONDS) && got.size() == 4 && got.get(1).chosen()
                && !got.get(2).on() && got.get(2).file() == null, String.valueOf(got));
        CountDownLatch installed = new CountDownLatch(1);
        front.installTools(p -> { }, installed::countDown);
        T.check("installDone", installed.await(3, TimeUnit.SECONDS), "no end");
        T.eq("missingTools", List.of(), front.missingTools());

        // the search and the order run in the back; the front gets the rows it keeps, in its order
        JobQuery.Result fr = front.filter(JobView.Filter.ALL, "instagram", JobQuery.Sort.NEWEST, List.of());
        T.eq("filterByBack", List.of("ig:2", "ig:5"), keys(fr.shown()));
        T.check("filterSameObjects", fr.shown().get(0) == front.queueSnapshot().get(1), "copies");
        T.eq("filterCounts", 2, fr.counts().get(JobView.Filter.ALL));
        T.eq("filterCountsQueued", 1, fr.counts().get(JobView.Filter.QUEUED));
        T.check("filterSummary", fr.summary().startsWith("Instagram"), fr.summary());
        T.eq("filterWithChip", List.of("ig:5"), keys(front.filter(JobView.Filter.FAILED, "instagram", JobQuery.Sort.NEWEST, List.of()).shown()));
        T.eq("filterNoSearch", 4, front.filter(JobView.Filter.ALL, "", JobQuery.Sort.TITLE, List.of()).shown().size());
        fp.setSort(JobQuery.Sort.TITLE);
        front.queueSnapshot();
        Thread.sleep(300);
        front.queueSnapshot();
        T.eq("sortSaved", JobQuery.Sort.TITLE, back.prefs.sort());
        T.eq("sortRead", JobQuery.Sort.TITLE, fp.sort());
        CountDownLatch audio = new CountDownLatch(1);
        List<AudioExtract.Result> sound = new CopyOnWriteArrayList<>();
        front.extractAudio(front.finishedSnapshot().get(0), r -> {
            sound.add(r);
            audio.countDown();
        });
        T.check("extractAudio", audio.await(3, TimeUnit.SECONDS) && sound.get(0).outcome() == AudioExtract.Outcome.SAVED
                && sound.get(0).file().equals(Paths.get("/tmp/a.m4a")) && sound.get(0).tried() == 1, String.valueOf(sound));
        back.finishedSnapshot().get(0).published = "20240102";
        Thread.sleep(300);
        T.eq("publishedTravels", "20240102", front.finishedSnapshot().get(0).published);

        // events, then the back going away closes the front
        links.get(0).event("show");
        Thread.sleep(200);
        T.eq("events", List.of("show"), events);
        links.get(0).close();
        T.check("closedWhenBackGoes", closed.await(3, TimeUnit.SECONDS), "front still open");
        server.close();
        T.done();
    }

    private static List<String> keys(List<Job> jobs) {
        return jobs.stream().map(j -> j.link.key()).toList();
    }
}
