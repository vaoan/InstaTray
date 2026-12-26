import instatray.core.Engine;
import instatray.core.Fetch;
import instatray.core.Link;
import instatray.core.Links;
import instatray.core.Progress;
import instatray.core.Quality;
import instatray.core.Site;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.LinkedList;
import java.util.List;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.Executor;
import java.util.function.Predicate;

/**
 * The downloads: the list the window shows (saved in jobs.tsv), the ordered queue of the ones that wait, and the
 * one worker thread that runs them through Fetch, retries the ones that fail for a passing reason and records the
 * finished ones in the history (downloaded.txt).
 */
final class DownloadQueue implements QueueHost, TrayUi.Source, ToolSetup.Gate {
    private static final int MAX_JOBS = 200;

    /** The download in progress as cleaning up needs it: whether one runs, since when, and the files it writes. */
    record Running(boolean active, long startedAt, List<String> destinations) {
    }

    private final Path jobsFile, historyFile;
    private final Prefs prefs;
    private final CookieFiles cookies;
    private final ToolSetup tools;
    private final Ui ui;
    private final Executor background;

    /** Newest first. Guarded by itself. */
    private final List<Job> jobs = new ArrayList<>();
    /** Waiting jobs in download order (includes automatic retries waiting for their delay). Guarded by itself. */
    private final LinkedList<Job> pending = new LinkedList<>();
    private volatile Job current;
    private volatile boolean paused = false;
    /** True while tools are installed or upgraded: the queue waits so yt-dlp is never replaced mid-download. */
    private volatile boolean toolsBusy = false;
    /** Keys of everything downloaded so far (the history file). */
    private final Set<String> done = ConcurrentHashMap.newKeySet();
    /** Keys of what is downloading or waiting. */
    private final Set<String> queued = ConcurrentHashMap.newKeySet();
    private volatile Site activeSite;
    private volatile int activePercent = -1;
    /** Guards {@link #fetching}: a cancel interrupts the worker only while it is inside Fetch.run. */
    private final Object fetchLock = new Object();
    /** The worker thread while it runs Fetch.run; null otherwise. */
    private Thread fetching;
    /** When the running download started (its temporary cookie copy is newer): Limpiar residuos leaves it. */
    private volatile long fetchStartedAt;

    DownloadQueue(Path stateDir, Prefs prefs, CookieFiles cookies, ToolSetup tools, Ui ui, Executor background) {
        this.jobsFile = stateDir.resolve("jobs.tsv");
        this.historyFile = stateDir.resolve("downloaded.txt");
        this.prefs = prefs;
        this.cookies = cookies;
        this.tools = tools;
        this.ui = ui;
        this.background = background;
    }

    // ---------------------------------------------------------------- start

    /** Reads the history and the saved list. Before start(). */
    void load() throws IOException {
        if (Files.exists(historyFile)) done.addAll(Files.readAllLines(historyFile, StandardCharsets.UTF_8));
        if (!Files.exists(jobsFile)) return;
        try {
            for (String line : Files.readAllLines(jobsFile, StandardCharsets.UTF_8)) {
                Job j = Job.fromLine(line);
                if (j == null) continue;
                if (j.status == Job.Status.DONE && !j.files.isEmpty()) checkFile(j);
                jobs.add(j);
            }
        } catch (IOException e) {
            Log.write("ERROR loading jobs: " + e);
        }
    }

    /** Starts the worker and puts back in the queue what was unfinished when the app closed. */
    void start() {
        Thread downloader = new Thread(this::workerLoop, "downloader");
        downloader.setDaemon(true);
        downloader.start();
        for (Job j : jobsSnapshot()) {
            if (!j.isFinished() && !queued.contains(j.link.key())) {
                Log.write("Resuming " + j.link.url());
                enqueue(j);
            }
        }
    }

    /**
     * Finished downloads saved before dates were recorded (or whose site didn't say during the download): asks the
     * site for the date, one video at a time, only while nothing downloads and the tools aren't being installed, a
     * few seconds apart. "-" (never asked again) only when it can't be known at all (gallery-dl sites); an empty
     * answer is retried at the next start, since it may just be the network. Daemon thread; sleeps between answers.
     */
    void startPublishedDates() {
        Thread t = new Thread(() -> {
            Set<Long> asked = new java.util.HashSet<>();
            try {
                Thread.sleep(20_000); // after the startup work
                while (true) {
                    Job next = null;
                    if (current == null && !toolsBusy && queueSnapshot().isEmpty()) {
                        for (Job j : jobsSnapshot()) {
                            if (j.status == Job.Status.DONE && j.published.isEmpty() && asked.add(j.id)) {
                                next = j;
                                break;
                            }
                        }
                    }
                    if (next == null) {
                        Thread.sleep(60_000);
                        continue;
                    }
                    if (next.link.site().engine() == instatray.core.Engine.GALLERY_DL) {
                        next.published = "-";
                    } else {
                        String date = Fetch.publishedDate(new Fetch.Request(next.link, prefs.videosDir(), null,
                                cookies.of(next.link), java.time.Duration.ofSeconds(45), Quality.BEST), ToolSetup.locate());
                        if (date == null) {
                            Log.write("Published date of " + next.link.key() + ": not found");
                            Thread.sleep(5_000);
                            continue;
                        }
                        next.published = date;
                        Log.write("Published date of " + next.link.key() + ": " + date);
                    }
                    save();
                    Thread.sleep(3_000);
                }
            } catch (InterruptedException ignored) {
            }
        }, "published-dates");
        t.setDaemon(true);
        t.setPriority(Thread.MIN_PRIORITY);
        t.start();
    }

    private void save() {
        List<String> lines;
        synchronized (jobs) {
            while (jobs.size() > MAX_JOBS) jobs.remove(jobs.size() - 1);
            lines = jobs.stream().map(Job::toLine).toList();
        }
        try {
            Files.write(jobsFile, lines, StandardCharsets.UTF_8);
        } catch (IOException e) {
            Log.write("ERROR saving jobs: " + e);
        }
    }

    // ---------------------------------------------------------------- what is there

    /** The link was downloaded before (it is in the history). */
    boolean isDone(String key) {
        return done.contains(key);
    }

    /** The link is downloading or waiting. */
    boolean isQueued(String key) {
        return queued.contains(key);
    }

    List<Job> jobsSnapshot() {
        synchronized (jobs) {
            return new ArrayList<>(jobs);
        }
    }

    @Override
    public List<Job> queueSnapshot() {
        List<Job> list = new ArrayList<>();
        Job c = current;
        if (c != null) list.add(c);
        synchronized (pending) {
            list.addAll(pending);
        }
        return list;
    }

    @Override
    public List<Job> finishedSnapshot() {
        return jobsSnapshot().stream().filter(Job::isFinished).toList();
    }

    Running running() {
        List<String> busy = new ArrayList<>();
        for (Job j : jobsSnapshot()) {
            if (j.status != Job.Status.DOWNLOADING) continue;
            synchronized (j.destinations) {
                busy.addAll(j.destinations);
            }
        }
        boolean active;
        synchronized (fetchLock) {
            active = fetching != null || !busy.isEmpty();
        }
        return new Running(active, fetchStartedAt, busy);
    }

    @Override
    public int pendingCount() {
        return queued.size();
    }

    @Override
    public Site activeSite() {
        return activeSite;
    }

    @Override
    public int activePercent() {
        return activePercent;
    }

    @Override
    public Job current() {
        return current;
    }

    @Override
    public boolean isPaused() {
        return paused;
    }

    @Override
    public boolean toolsBusy() {
        return toolsBusy;
    }

    @Override
    public boolean downloading() {
        return current != null;
    }

    // ---------------------------------------------------------------- putting in, taking out

    /** A new download of the link; it replaces the link's finished rows. page: the pasted page it came from, or null. */
    void add(Link link, String page) {
        Job job = new Job(link, System.currentTimeMillis());
        if (page != null) job.page = page;
        synchronized (jobs) {
            JobView.dropFinished(jobs, link.key());
            jobs.add(0, job);
        }
        enqueue(job);
    }

    private void enqueue(Job job) {
        job.attempt = 0;
        queued.add(job.link.key());
        job.status = Job.Status.QUEUED;
        job.percent = -1;
        job.message = "";
        job.files = List.of();
        job.clearOutput();
        if (activeSite == null) activeSite = job.link.site();
        ui.refresh();
        ui.status(Lang.key("En cola: %s %s"), SiteNames.label(job.link), Links.shortKey(job.link.key()));
        save();
        wake(job);
    }

    /** Puts the job at the end of the queue (null: nothing new) and wakes the worker. */
    private void wake(Job job) {
        synchronized (pending) {
            if (job != null) pending.addLast(job);
            pending.notifyAll();
        }
    }

    /** No longer downloading nor waiting; with nothing left the tray goes back to idle. */
    private void unqueue(Job job) {
        queued.remove(job.link.key());
        if (queued.isEmpty()) activeSite = null;
    }

    @Override
    public void retry(Job job) {
        if (!job.isFinished() || queued.contains(job.link.key())) return;
        Log.write("Retry " + job.link.url());
        enqueue(job);
    }

    @Override
    public void redownload(Job job) {
        if (!job.isFinished() || queued.contains(job.link.key())) return;
        deleteDownloadFiles(job, "Deleted for a new download ");
        job.files = List.of();
        Log.write("Download again " + job.link.url() + " (quality " + prefs.qualityFor(job.link.site()).label() + ")");
        enqueue(job);
    }

    @Override
    public void move(Job job, int delta) {
        synchronized (pending) {
            int i = pending.indexOf(job);
            if (i < 0) return;
            int to = delta == Integer.MIN_VALUE ? 0 : Math.max(0, Math.min(pending.size() - 1, i + delta));
            pending.remove(i);
            pending.add(to, job);
            pending.notifyAll();
        }
        Log.write("Queue move " + job.link.url() + " -> " + (delta == Integer.MIN_VALUE ? "top" : delta));
    }

    @Override
    public void cancel(Job job) {
        boolean wasPending;
        synchronized (pending) {
            wasPending = pending.remove(job);
        }
        if (wasPending) {
            markCancelled(job);
            return;
        }
        if (job == current) {
            job.cancelRequested = true; // seen by fetch() before Fetch.run starts
            synchronized (fetchLock) {
                // Fetch.run kills the tool (ffmpeg children too), deletes partial files and returns CANCELLED
                if (fetching != null) fetching.interrupt();
            }
            Log.write("Cancel requested " + job.link.url());
        }
    }

    @Override
    public void cancelAll() {
        List<Job> waiting;
        synchronized (pending) {
            waiting = new ArrayList<>(pending);
        }
        waiting.forEach(this::remove);
        Job c = current;
        if (c != null) cancel(c);
    }

    @Override
    public void remove(Job job) {
        boolean wasPending;
        synchronized (pending) { // the worker sets current under this lock
            if (job == current) return; // only cancelled, never removed while downloading
            wasPending = pending.remove(job);
        }
        if (wasPending) unqueue(job);
        synchronized (jobs) {
            jobs.remove(job);
        }
        save();
        ui.refresh();
        Log.write("Removed " + job.link.url());
    }

    @Override
    public void removeFinished(Predicate<Job> which) {
        synchronized (jobs) {
            jobs.removeIf(j -> j.isFinished() && which.test(j));
        }
        save();
    }

    @Override
    public void setPaused(boolean on) {
        paused = on;
        wake(null);
        Log.write("Queue " + (on ? "paused" : "resumed"));
        if (on) ui.status(Lang.key("Cola en pausa (lo que se está bajando termina)"));
        else ui.statusIdle();
        ui.refresh();
    }

    @Override
    public void hold(boolean hold) {
        toolsBusy = hold;
        ui.refresh();
        if (!hold) wake(null);
    }

    private void markCancelled(Job job) {
        job.status = Job.Status.CANCELLED;
        job.percent = -1;
        job.message = Lang.t("Cancelado");
        job.notBefore = 0;
        unqueue(job);
        ui.refresh();
        save();
        Log.write("Cancelled " + job.link.url());
    }

    // ---------------------------------------------------------------- the files of finished downloads

    @Override
    public void checkFiles() {
        background.execute(() -> {
            for (Job j : jobsSnapshot()) {
                if (j.status == Job.Status.DONE && !j.files.isEmpty()) checkFile(j);
                else j.missing = false;
            }
        });
    }

    /** Whether the job's first file is still there, and its size (-1 when gone). */
    private static void checkFile(Job j) {
        Path file = Paths.get(j.files.get(0));
        j.missing = !Files.isRegularFile(file);
        j.bytes = j.missing ? -1 : fileSize(file);
    }

    /** -1 when the file is gone (moved or deleted by the user). */
    private static long fileSize(Path file) {
        try {
            return Files.size(file);
        } catch (IOException | RuntimeException e) {
            return -1;
        }
    }

    @Override
    public void deleteFiles(Job job) {
        if (!job.isFinished()) return;
        deleteDownloadFiles(job, "Deleted at the user's request ");
        job.missing = !job.files.isEmpty();
        job.bytes = -1;
    }

    /** The job's files, permanently, and their "Ver" hard links (a link alone keeps the data on disk). */
    private static void deleteDownloadFiles(Job job, String logPrefix) {
        for (String f : job.files) {
            Path file = Paths.get(f);
            try {
                if (Files.deleteIfExists(file)) Log.write(logPrefix + f);
                Files.deleteIfExists(Opener.PLAY_DIR.resolve(file.getFileName().toString()));
            } catch (IOException | RuntimeException e) {
                Log.write("ERROR deleting " + f + ": " + e);
            }
        }
    }

    // ---------------------------------------------------------------- the worker

    private void workerLoop() {
        while (true) {
            Job next;
            try {
                next = takeNext();
            } catch (InterruptedException e) {
                return;
            }
            try {
                download(next);
            } catch (Throwable t) {
                Log.write("ERROR worker: " + t);
            } finally {
                current = null;
                ui.refresh(); // tooltip back to "sin descargas" / next in queue
            }
        }
    }

    /**
     * Waits for the first job in the queue whose time has come and makes it the current one. It sleeps until
     * something changes (enqueue, resume, tools done: they all notify) or the next retry is due; never on a fixed
     * tick, so an idle queue costs no wakeups.
     */
    private Job takeNext() throws InterruptedException {
        synchronized (pending) {
            while (true) {
                long now = System.currentTimeMillis();
                long wait = 0; // 0 = until notified
                if (!paused && !toolsBusy) {
                    for (Job j : pending) {
                        if (j.notBefore <= now) {
                            pending.remove(j);
                            current = j;
                            return j;
                        }
                        long in = Math.max(1, j.notBefore - now);
                        wait = wait == 0 ? in : Math.min(wait, in);
                    }
                }
                pending.wait(wait);
            }
        }
    }

    private void download(Job job) {
        Link link = job.link;
        String name = SiteNames.jobName(link);
        boolean gallery = link.site().engine() == Engine.GALLERY_DL;
        job.cancelRequested = false;
        job.title = "";
        job.speed = "";
        job.eta = "";
        try {
            String tool = gallery ? "gallery-dl" : "yt-dlp";
            if (ToolSetup.findBin(tool) == null && (!tools.ensureTools() || ToolSetup.findBin(tool) == null)) {
                fail(job, name, Lang.f("Falta %s y no se pudo instalar (mira el registro)", tool), true, false);
                return;
            }
            Path outDir = prefs.outDir(link.site());
            ToolSetup.Located paths = ToolSetup.locate();
            Fetch.Result result = fetch(job, name, outDir, paths);
            switch (result.outcome()) {
                case CANCELLED -> {
                    Log.write("Cleaned partials of " + Links.shortKey(link.key()) + " in " + outDir);
                    job.destinations.clear();
                    markCancelled(job);
                    ui.status(Lang.key("Cancelado: %s"), name);
                }
                case DONE -> finish(job, name, outDir, result.files(), paths.ffmpeg());
                default -> {
                    boolean permanent = result.outcome() == Fetch.Outcome.FAILED_PERMANENT;
                    String reason = result.reason();
                    if (permanent && Fetch.PIXIV_LOGIN.equals(reason)) tools.connectPixiv();
                    // a page without video was most likely copied for its text: never notify
                    fail(job, name, permanent ? reasonText(reason, link) : reason, permanent, Fetch.NO_VIDEO_ON_PAGE.equals(reason));
                }
            }
        } catch (Exception e) {
            Log.write("ERROR " + e);
            job.addOutput("ERROR " + e);
            fail(job, name, String.valueOf(e.getMessage()), false, false);
        } finally {
            if (job.status != Job.Status.QUEUED) queued.remove(link.key());
            activePercent = -1;
            if (queued.isEmpty()) activeSite = null;
            ui.refresh();
            save();
        }
    }

    /** Runs the tool for the job. A cancel asked before it starts (e.g. while tools were installed) counts too. */
    private Fetch.Result fetch(Job job, String name, Path outDir, ToolSetup.Located paths) throws Exception {
        Link link = job.link;
        boolean gallery = link.site().engine() == Engine.GALLERY_DL;
        Path cookieFile = cookies.of(link);
        activeSite = link.site();
        // gallery-dl prints no percentage while it reads the post: until then the site-colored tile shows the arrow
        activePercent = gallery ? -1 : 0;
        job.status = Job.Status.DOWNLOADING;
        job.percent = gallery ? -1 : 0;
        ui.refresh();
        ui.status(Lang.key("Descargando %s…"), name);
        Quality cap = gallery ? Quality.BEST : prefs.qualityFor(link.site());
        Log.write("Downloading " + link.url() + (cookieFile != null ? " with cookies " + cookieFile : " without cookies")
                + (cap == Quality.BEST ? "" : ", up to " + cap.label()));
        synchronized (fetchLock) {
            if (job.cancelRequested) return new Fetch.Result(Fetch.Outcome.CANCELLED, Fetch.CANCELLED, List.of(), "");
            fetching = Thread.currentThread();
            fetchStartedAt = System.currentTimeMillis() - 1000;
        }
        try {
            return Fetch.run(new Fetch.Request(link, outDir, null, cookieFile, null, cap,
                    prefs.fast() ? Fetch.FAST_FRAGMENTS : 1), paths, listener(job, name));
        } finally {
            synchronized (fetchLock) {
                fetching = null;
            }
            Thread.interrupted(); // a cancel that came as the download ended must not reach the queue's wait
        }
    }

    /** The download ended well. gallery-dl keeps the site's own format (webm, gif…): those become mp4 with ffmpeg. */
    private void finish(Job job, String name, Path outDir, List<Path> saved, String ffmpeg) throws IOException {
        boolean convert = job.link.site().engine() == Engine.GALLERY_DL;
        List<String> files = new ArrayList<>();
        for (Path f : saved) {
            files.add(convert ? toPlayableMp4(f.toString(), ffmpeg, job) : f.toString()); // QuickTime-friendly
        }
        done.add(job.link.key());
        Files.writeString(historyFile, job.link.key() + "\n", StandardCharsets.UTF_8,
                StandardOpenOption.CREATE, StandardOpenOption.APPEND);
        job.files = List.copyOf(files);
        job.bytes = fileSize(Paths.get(files.get(0)));
        job.percent = 100;
        job.message = job.destinations.isEmpty() ? JobView.ALREADY_THERE // nothing was written: they were there
                : files.size() > 1 ? Lang.f("%d videos en %s", files.size(), Format.path(outDir))
                : Lang.f("Guardado en %s", Format.path(outDir) + "/" + Paths.get(files.get(0)).getFileName());
        job.status = Job.Status.DONE;
        ui.status(Lang.key("Listo: %s"), name); // success is silent: only failures notify
    }

    /** Fetch.toPlayableMp4 with what it did in the job's output. Returns the final path. */
    private static String toPlayableMp4(String file, String ffmpeg, Job job) {
        try {
            Path out = Fetch.toPlayableMp4(Paths.get(file), ffmpeg);
            if (out.toString().equals(file)) return file;
            job.addOutput("[InstaTray] " + Lang.f("convertido a mp4: %s", out));
            return out.toString();
        } catch (IOException e) {
            job.addOutput("[InstaTray] " + Lang.f("no se pudo convertir %s: %s", file, e.getMessage()));
            return file;
        }
    }

    /** The library's reason for a permanent failure, in the user's words. */
    private static String reasonText(String reason, Link link) {
        return switch (reason) {
            case Fetch.NO_VIDEO_IN_POST -> Lang.t("Ese post no tiene video ni animación (solo imágenes)");
            case Fetch.PIXIV_LOGIN ->
                    Lang.t("Pixiv pide conectar tu cuenta (solo una vez): sigue los pasos en la Terminal y reintenta");
            case Fetch.LOGIN_NEEDED -> Lang.f("%s pide sesión: exporta cookies nuevas de %s a Descargas",
                    SiteNames.label(link), SiteNames.cookieSource(link));
            case Fetch.ANTI_BOT -> Lang.t("El sitio bloquea las descargas automáticas (Cloudflare)");
            case Fetch.JS_SOLVER ->
                    Lang.t("A yt-dlp le falta su componente para YouTube: pulsa «Instalar o actualizar» en Ajustes y reintenta");
            // the server refuses anything but its own player: no workaround, the user can still open the page
            case Fetch.PAGE_ONLY -> Lang.t("El sitio no deja bajar este video fuera de su página (403): usa «Abrir página»");
            case Fetch.NO_VIDEO_ON_PAGE -> Lang.t("No se encontró ningún video en la página");
            case Fetch.NOT_FOUND -> Lang.t("No existe, se borró o es privado");
            case Fetch.LIVE -> Lang.t("Es una transmisión en vivo: no se graba");
            case Fetch.NO_VIDEO -> Lang.t("Ese post no tiene video");
            case Fetch.DISK_FULL -> Lang.t("El disco está lleno: libera espacio y reintenta");
            default -> reason;
        };
    }

    /** Fetch's reports → the job, the tray icon, the tooltip, the status line and the log. */
    private Fetch.Listener listener(Job job, String name) {
        return new Fetch.Listener() {
            @Override
            public void progress(double fraction, String speed, String eta) {
                job.speed = speed;
                job.eta = eta;
                ui.refreshTooltip();
                int pct = Progress.percent(fraction);
                if (pct >= 0 && pct != job.percent) {
                    job.percent = pct;
                    activePercent = pct;
                    ui.refresh();
                    if (pct % 10 == 0) ui.status(Lang.key("Descargando %s… %d%%"), name, pct);
                }
            }

            @Override
            public void title(String title) {
                job.title = title;
                ui.refreshTooltip();
            }

            @Override
            public void published(String yyyymmdd) {
                job.published = yyyymmdd;
            }

            @Override
            public void line(String line) {
                Log.write("  " + line);
                if (line.startsWith(Fetch.FOUND_PREFIX)) {
                    for (String l : Format.found(line.substring(Fetch.FOUND_PREFIX.length())).split("\n")) job.addOutput(l);
                } else {
                    job.addOutput(line);
                }
            }

            @Override
            public void destination(String path) {
                job.destinations.add(path);
            }

            @Override
            public void log(String message) {
                Log.write(message);
            }
        };
    }

    /**
     * Transient failures are retried silently (configurable count, growing delay); only the final failure
     * notifies, unless silent. Permanent ones (live stream, no video, login needed, yt-dlp missing) fail right away.
     */
    private void fail(Job job, String name, String msg, boolean permanent, boolean silent) {
        int maxRetries = prefs.maxRetries();
        if (!permanent && job.attempt < maxRetries) {
            job.attempt++;
            long wait = (long) prefs.retryDelaySec() * job.attempt;
            job.status = Job.Status.QUEUED; // keeps its slot in the queue (and in the tray count) while waiting
            job.percent = -1;
            job.message = Lang.f("Falló (%s). Reintento %d/%d en %s", msg, job.attempt, maxRetries,
                    wait < 60 ? wait + " s" : wait / 60 + " min");
            job.addOutput("--- " + Lang.f("reintento automático %d/%d en %d s", job.attempt, maxRetries, wait) + " ---");
            Log.write("Auto-retry " + job.attempt + "/" + maxRetries + " in " + wait + "s: " + job.link.url());
            ui.status(Lang.key("Reintentará %s en %d s"), name, wait);
            job.notBefore = System.currentTimeMillis() + wait * 1000;
            wake(job);
            return;
        }
        job.status = Job.Status.FAILED;
        job.message = job.attempt == 0 ? msg : job.attempt == 1 ? Lang.f("%s (tras 1 reintento)", msg)
                : Lang.f("%s (tras %d reintentos)", msg, job.attempt);
        ui.status(Lang.key("Falló %s — mira Fallidas en la ventana"), name);
        if (silent) return;
        ui.notify(Lang.f("No se pudo descargar %s", name),
                Lang.f("%s — abre la ventana (Fallidas) para ver qué pasó o reintentar", job.message));
    }
}
