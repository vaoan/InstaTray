import instatray.core.Quality;
import instatray.core.Site;
import java.io.BufferedReader;
import java.io.File;
import java.io.InputStreamReader;
import java.io.OutputStreamWriter;
import java.io.Writer;
import java.net.InetAddress;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

/**
 * The back/front channel end to end, across the two languages: the Rust back's BackLink serving fake parts
 * (back/app/examples/fake_back.rs, the --preview rows) in its own process, RemoteHost as the front's four hosts
 * and Prefs. What the window sees must be what the back has, and every action must reach it. The fake back is
 * looked into and changed through text lines on the same port (calls, pref KEY, percent KEY N…).
 */
public class RemoteTest {
    static int port;

    /** One text command to the fake back, its one-line answer. */
    static String ask(String line) throws Exception {
        try (Socket s = new Socket(InetAddress.getLoopbackAddress(), port)) {
            Writer w = new OutputStreamWriter(s.getOutputStream(), StandardCharsets.UTF_8);
            w.write(line + "\n");
            w.flush();
            return new BufferedReader(new InputStreamReader(s.getInputStream(), StandardCharsets.UTF_8)).readLine();
        }
    }

    public static void main(String[] args) throws Exception {
        Log.to(null); // the prefs log their changes: never into the user's log
        Path exe = Paths.get("back", "target", "debug", "examples", File.separatorChar == '\\' ? "fake_back.exe" : "fake_back");
        if (!Files.isExecutable(exe)) {
            System.out.println("SKIP RemoteTest: no " + exe + " (cargo build -p instatray --example fake_back)");
            return;
        }
        Process back = new ProcessBuilder(exe.toString(), "0").redirectError(ProcessBuilder.Redirect.INHERIT).start();
        try {
            port = Integer.parseInt(new BufferedReader(new InputStreamReader(back.getInputStream())).readLine().trim());
            run();
        } finally {
            back.destroy();
        }
    }

    static void run() throws Exception {
        RemoteHost front = RemoteHost.connect(port);
        T.check("connects", front != null, "no hello from the back");
        List<String> events = new CopyOnWriteArrayList<>();
        CountDownLatch closed = new CountDownLatch(1);
        front.start(events::add, closed::countDown, false);

        // rows: same content, same order, and the same Job objects from one state to the next
        List<Job> q = front.queueSnapshot(), f = front.finishedSnapshot();
        T.eq("queueKeys", List.of("yt:1", "ig:2"), keys(q));
        T.eq("finishedKeys", List.of("tt:3", "ytdl:Generic:4", "ig:5"), keys(f));
        Job dl = q.get(0);
        T.eq("percent", 45, dl.percent);
        T.eq("speed", "2.1 MB/s", dl.speed);
        T.eq("status", Job.Status.DOWNLOADING, dl.status);
        T.eq("ids", ask("id yt:1"), String.valueOf(dl.id));
        T.eq("files", List.of("/tmp/baile.mp4"), f.get(0).files);
        T.eq("bytes", 12_582_912L, f.get(0).bytes);
        T.eq("message", "No deja bajar este video fuera de su página", f.get(1).message);
        T.eq("title", "Cómo hacer pan casero en 10 minutos", dl.title);

        ask("percent yt:1 60");
        Thread.sleep(300); // older than STALE_MS: the next read asks again
        List<Job> q2 = front.queueSnapshot();
        T.check("sameObjectUpdated", q2.get(0) == dl && dl.percent == 60, "percent " + dl.percent);
        ask("dropfinished");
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
        T.eq("calls", String.join(" | ", List.of("paused true", "cancel yt:1", "move ig:2 " + Integer.MIN_VALUE,
                "removeFinished ig:5", "pref quality.TIKTOK", "pref quality.YOUTUBE", "pref cookies.X",
                "pref cookies.X", "pref videosDir", "pref frontAtStart", "pref watching", "copy https://youtu.be/abc",
                "pref language", "submit https://youtu.be/xyz", "submit   ")), ask("calls"));
        T.eq("backQuality", "P480", ask("pref quality.TIKTOK"));
        T.eq("backQualityCleared", "null", ask("pref quality.YOUTUBE"));
        T.eq("backCookiesCleared", "null", ask("pref cookies.X"));
        T.eq("backVideosDir", Paths.get("/tmp/Vídeos").toString(), ask("pref videosDir"));
        T.eq("backFrontAtStart", "false", ask("pref frontAtStart"));
        T.eq("backWatching", "false", ask("pref watching"));
        T.eq("frontStillSays", false, fp.isWatching());
        ask("watching true"); // changed in the back (the tray menu): the front's copy follows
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
        JobQuery.Result fr = front.filter(JobView.Filter.ALL, "instagram", JobQuery.Sort.NEWEST, JobQuery.Menus.ALL, List.of());
        T.eq("filterByBack", List.of("ig:2", "ig:5"), keys(fr.shown()));
        T.check("filterSameObjects", fr.shown().get(0) == front.queueSnapshot().get(1), "copies");
        T.eq("filterCounts", 2, fr.counts().get(JobView.Filter.ALL));
        T.eq("filterCountsQueued", 1, fr.counts().get(JobView.Filter.QUEUED));
        T.check("filterSummary", fr.summary().startsWith("Instagram"), fr.summary());
        T.eq("filterWithChip", List.of("ig:5"), keys(front.filter(JobView.Filter.FAILED, "instagram", JobQuery.Sort.NEWEST, JobQuery.Menus.ALL, List.of()).shown()));
        T.eq("filterNoSearch", 4, front.filter(JobView.Filter.ALL, "", JobQuery.Sort.TITLE, JobQuery.Menus.ALL, List.of()).shown().size());
        // the site and author menus: their choices and counts come from the back, and choosing one filters there
        JobQuery.Result all = front.filter(JobView.Filter.ALL, "", JobQuery.Sort.NEWEST, JobQuery.Menus.ALL, List.of());
        T.eq("menuSites", 2, all.sites().get(instatray.core.Site.INSTAGRAM));
        T.eq("menuAuthors", List.of("bailarina_23", "fulano"), List.copyOf(all.authors().keySet()));
        T.eq("authorOverChannel", "bailarina_23", front.finishedSnapshot().get(0).author);
        T.eq("menuSite", List.of("ig:2", "ig:5"), keys(front.filter(JobView.Filter.ALL, "", JobQuery.Sort.NEWEST,
                new JobQuery.Menus(instatray.core.Site.INSTAGRAM, ""), List.of()).shown()));
        JobQuery.Result byAuthor = front.filter(JobView.Filter.ALL, "", JobQuery.Sort.NEWEST,
                new JobQuery.Menus(null, "fulano"), List.of());
        T.eq("menuAuthor", List.of("ig:2"), keys(byAuthor.shown()));
        T.eq("menuAuthorNarrowsSites", List.of(instatray.core.Site.INSTAGRAM), List.copyOf(byAuthor.sites().keySet()));
        T.eq("searchAuthor", List.of("ytdl:Generic:4"), keys(front.filter(JobView.Filter.ALL, "@bailarina", JobQuery.Sort.NEWEST,
                JobQuery.Menus.ALL, List.of()).shown()));
        fp.setSort(JobQuery.Sort.TITLE);
        front.queueSnapshot();
        Thread.sleep(300);
        front.queueSnapshot();
        T.eq("sortSaved", "TITLE", ask("pref sort"));
        T.eq("sortRead", JobQuery.Sort.TITLE, fp.sort());
        CountDownLatch audio = new CountDownLatch(1);
        List<AudioExtract.Result> sound = new CopyOnWriteArrayList<>();
        front.extractAudio(front.finishedSnapshot().get(0), r -> {
            sound.add(r);
            audio.countDown();
        });
        T.check("extractAudio", audio.await(3, TimeUnit.SECONDS) && sound.get(0).outcome() == AudioExtract.Outcome.SAVED
                && sound.get(0).file().equals(Paths.get("/tmp/a.m4a")) && sound.get(0).tried() == 1, String.valueOf(sound));
        ask("published 20240102");
        Thread.sleep(300);
        T.eq("publishedTravels", "20240102", front.finishedSnapshot().get(0).published);

        // events, then the back going away closes the front
        ask("event show");
        Thread.sleep(200);
        T.eq("events", List.of("show"), events);
        ask("close");
        T.check("closedWhenBackGoes", closed.await(3, TimeUnit.SECONDS), "front still open");
        T.done();
    }

    private static List<String> keys(List<Job> jobs) {
        return jobs.stream().map(j -> j.link.key()).toList();
    }
}
