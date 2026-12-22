import instatray.core.Engine;
import instatray.core.Fetch;
import instatray.core.Quality;
import instatray.core.Site;
import java.awt.EventQueue;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.time.Duration;
import java.util.List;
import java.util.function.Consumer;

/** The Acciones window's questions about one download's file (ActionsHost), each on a thread of its own. */
final class JobFiles implements ActionsHost {
    /** A step that a cancelled thread abandons. */
    private interface Work {
        void run() throws InterruptedException;
    }

    private final Prefs prefs;
    private final CookieFiles cookies;

    JobFiles(Prefs prefs, CookieFiles cookies) {
        this.prefs = prefs;
        this.cookies = cookies;
    }

    private static void inBackground(String threadName, Work work) {
        Thread t = new Thread(() -> {
            try {
                work.run();
            } catch (InterruptedException ignored) {
            }
        }, threadName);
        t.setDaemon(true);
        t.start();
    }

    private static Path firstFile(Job job) {
        List<String> files = job.files;
        return files.isEmpty() ? null : Paths.get(files.get(0));
    }

    @Override
    public void inspect(Job job, Consumer<Inspection> onEdt) {
        inBackground("inspect", () -> {
            Site site = job.link.site();
            Path file = firstFile(job);
            boolean exists = file != null && Files.isRegularFile(file);
            ToolSetup.Located paths = ToolSetup.locate();
            boolean original = site.engine() == Engine.GALLERY_DL;
            Quality setting = prefs.qualityFor(site);
            boolean own = prefs.siteQuality(site) != null;
            int fileHeight = exists ? Fetch.videoHeight(file, paths.ffmpeg()) : 0;
            EventQueue.invokeLater(() -> onEdt.accept(new Inspection(file, exists, fileHeight, setting, own,
                    original ? 0 : -1, original)));
            if (original) return;
            // what a download today would get: asks the site (cookies too, or private videos answer nothing)
            int planned = Fetch.plannedHeight(new Fetch.Request(job.link, prefs.videosDir(), null, cookies.of(job.link),
                    Duration.ofSeconds(60), setting), paths);
            Log.write("Inspect " + job.link.key() + ": file " + fileHeight + "p, setting " + setting.label()
                    + ", today " + planned + "p");
            EventQueue.invokeLater(() -> onEdt.accept(new Inspection(file, exists, fileHeight, setting, own,
                    planned, false)));
        });
    }

    @Override
    public void extractAudio(Job job, Consumer<AudioExtract.Result> onEdt) {
        inBackground("extract-sound", () -> {
            AudioExtract.Result result = AudioExtract.run(firstFile(job), ToolSetup.findBin("ffmpeg"), ToolSetup.toolEnvironment());
            Log.write("Extract sound " + job.link.key() + ": " + result.outcome() + " " + result.codec() + " -> "
                    + (result.file() == null ? "-" : result.file().getFileName()) + " (" + result.encoder() + ", "
                    + result.tried() + " tried)");
            EventQueue.invokeLater(() -> onEdt.accept(result));
        });
    }
}
