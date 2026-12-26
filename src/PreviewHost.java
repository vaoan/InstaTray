import instatray.core.Link;
import instatray.core.Quality;
import instatray.core.Site;
import java.awt.Window;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.List;
import java.util.Properties;
import java.util.function.Consumer;
import java.util.function.Predicate;

/** Sample jobs and answers for the windows' --preview renders; every action is a no-op. */
class PreviewHost implements QueueHost, IntakeHost, ActionsHost, SetupHost {
    /** Fixed choices, so the pictures do not depend on the machine: 1080p in general, YouTube at 720p. */
    static final class PreviewPrefs extends Prefs {
        String folder = "Documentos/Videos";

        PreviewPrefs() {
            super(Prefs.memory(choices()));
        }

        private static Properties choices() {
            Properties p = new Properties();
            p.setProperty("quality", Quality.P1080.name());
            p.setProperty("quality." + Site.YOUTUBE.name(), Quality.P720.name());
            return p;
        }

        @Override
        List<Site> qualitySites() {
            return List.of(Site.INSTAGRAM, Site.YOUTUBE, Site.TIKTOK, Site.TWITCH);
        }

        @Override
        String videosFolderLabel() {
            return folder;
        }
    }

    final PreviewPrefs prefs = new PreviewPrefs();
    final List<Job> queue = new ArrayList<>(), finished = new ArrayList<>();
    boolean busy;
    JobView.Notice shownNotice;
    List<String> missing = List.of();
    Autostart.Status autostart = new Autostart.Status(Autostart.State.ON, "");

    PreviewHost(boolean withJobs) {
        if (!withJobs) {
            missing = List.of("ffmpeg", "deno");
            return;
        }
        long now = System.currentTimeMillis();
        Job dl = job(Site.YOUTUBE, "yt:1", now, Job.Status.DOWNLOADING, "Cómo hacer pan casero en 10 minutos");
        dl.percent = 45;
        dl.speed = "2.1 MB/s";
        dl.eta = "0:12";
        queue.add(dl);
        queue.add(job(Site.INSTAGRAM, "ig:2", now, Job.Status.QUEUED, "Reel de @fulano"));
        Job done = job(Site.TIKTOK, "tt:3", now - 5 * 60_000, Job.Status.DONE, "Baile viral #fyp");
        done.author = "bailarina_23";
        done.published = "20261220";
        done.files = List.of("/tmp/baile.mp4");
        done.bytes = 12_582_912;
        finished.add(done);
        Job f1 = job(Site.OTHER, "ytdl:Generic:4", now - 20 * 60_000, Job.Status.FAILED, "");
        f1.message = "No deja bajar este video fuera de su página";
        f1.addOutput("[generic] Extracting URL: https://embed.ejemplo.com/video/123");
        f1.addOutput("ERROR: HTTP Error 403: Forbidden");
        finished.add(f1);
        Job f2 = job(Site.INSTAGRAM, "ig:5", now - 60 * 60_000, Job.Status.FAILED, "Un título larguísimo ".repeat(15));
        f2.message = "Faltan las cookies de Instagram";
        finished.add(f2);
    }

    private static Job job(Site site, String key, long at, Job.Status st, String title) {
        Job j = new Job(new Link(site, key, "https://embed.ejemplo.com/video/" + key.hashCode()), at);
        j.status = st;
        j.title = title;
        return j;
    }

    // QueueHost
    @Override public List<Job> queueSnapshot() { return queue; }
    @Override public List<Job> finishedSnapshot() { return finished; }
    @Override public boolean toolsBusy() { return busy; }
    @Override public void move(Job job, int delta) {}
    @Override public void cancel(Job job) {}
    @Override public void cancelAll() {}
    @Override public void retry(Job job) {}
    @Override public void remove(Job job) {}
    @Override public void removeFinished(Predicate<Job> which) {}
    @Override public boolean isPaused() { return false; }
    @Override public void setPaused(boolean on) {}
    @Override public void checkFiles() {}
    @Override public void deleteFiles(Job job) {}
    @Override public void redownload(Job job) {}

    // IntakeHost
    @Override public void submit(String text, Runnable onNothingFound) {}
    @Override public JobView.Notice notice() { return shownNotice; }
    @Override public void acceptNotice() { shownNotice = null; }
    @Override public void dismissNotice() { shownNotice = null; }
    @Override public void copyToClipboardSilently(String text) {}

    // ActionsHost
    /** The preview's Acciones window: a 1080p file that would now come at 720p. */
    @Override public void inspect(Job job, Consumer<Inspection> onEdt) {
        onEdt.accept(new Inspection(job.files.isEmpty() ? null : Paths.get(job.files.get(0)), true, 1080,
                Quality.P720, true, 720, false));
    }
    @Override public void extractAudio(Job job, Consumer<AudioExtract.Result> onEdt) {}

    // SetupHost
    @Override public void chooseVideosDir(Window owner) {}
    @Override public void cookiesSummary(Consumer<String> onEdt) { onEdt.accept("Cookies: Instagram, YouTube"); }
    @Override public void cookieRows(Consumer<List<CookieRow>> onEdt) {
        onEdt.accept(List.of(new CookieRow(Site.INSTAGRAM, "Instagram", Paths.get("/tmp/www.instagram.com_cookies.txt"), false, true),
                new CookieRow(Site.YOUTUBE, "YouTube", Paths.get("/tmp/youtube.txt"), true, true),
                new CookieRow(Site.TIKTOK, "TikTok", null, false, false),
                new CookieRow(Site.X, "X", null, false, true)));
    }
    @Override public void chooseCookieFile(Window owner, Site site) {}
    @Override public void findResidue(Consumer<Residue> onEdt) { onEdt.accept(new Residue(List.of(), 0, false)); }
    @Override public void deleteResidue(Residue residue, Consumer<String> onEdt) {}
    @Override public void autostart(Consumer<Autostart.Status> onEdt) { onEdt.accept(autostart); }
    @Override public void setAutostart(boolean on, Consumer<Autostart.Status> onEdt) { onEdt.accept(autostart); }
    @Override public List<String> missingTools() { return missing; }
    @Override public void installTools(Consumer<String> progress, Runnable done) { done.run(); }
}
