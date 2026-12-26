import instatray.core.Engine;
import instatray.core.Quality;
import instatray.core.Site;
import java.awt.EventQueue;
import java.io.BufferedReader;
import java.io.IOException;
import java.io.OutputStream;
import java.net.InetAddress;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicLong;
import java.util.function.Consumer;
import java.util.function.Predicate;

/**
 * The front's side of the channel (PROTOCOL.md): the four hosts the windows talk to, answered by the back. Reads
 * come from the last "state" (asked again when older than STALE_MS, so the window's 500 ms poll is one round trip);
 * actions are sent in order. Rows are kept as the same Job objects across states. The choices (Prefs) live in the
 * back too: {@link #prefs()} is a Prefs whose store is the channel.
 */
final class RemoteHost implements QueueHost, IntakeHost, ActionsHost, SetupHost {

    private static final long STALE_MS = 250;
    private static final long TIMEOUT_MS = 3000;

    private final Socket socket;
    private final OutputStream out;
    private final BufferedReader in;
    private final AtomicLong ids = new AtomicLong();
    /** Request id -> what to do with each reply (one or several: "end" closes multi-reply requests). */
    private final Map<Long, Consumer<Map<String, Object>>> waiting = new ConcurrentHashMap<>();
    private final Map<Long, Job> jobs = new HashMap<>(); // guarded by this
    private List<Job> queue = List.of(), finished = List.of(); // guarded by this
    private Map<String, Object> state = Map.of(); // guarded by this
    /** The back's choices; its store is the channel (set). Made by start(), from the first state. */
    private volatile Prefs prefs;
    /** The window's chip and search, sent with each state; the back answers which rows match. */
    private JobView.Filter filterStatus = JobView.Filter.ALL; // guarded by this
    private String filterText = ""; // guarded by this
    private JobQuery.Sort filterSort = JobQuery.Sort.NEWEST; // guarded by this
    private JobQuery.Menus filterMenus = JobQuery.Menus.ALL; // guarded by this
    private JobQuery.Result filtered; // guarded by this
    private volatile long stateAt = 0;
    private Consumer<String> onEvent = e -> {
    };
    private Runnable onClosed = () -> {
    };

    private RemoteHost(Socket socket) throws IOException {
        this.socket = socket;
        this.out = socket.getOutputStream();
        this.in = new java.io.BufferedReader(new java.io.InputStreamReader(socket.getInputStream(), java.nio.charset.StandardCharsets.UTF_8));
    }

    /** Connects and says hello; null when no back answers on that port. */
    static RemoteHost connect(int port) {
        try {
            Socket s = new Socket(InetAddress.getLoopbackAddress(), port);
            s.setTcpNoDelay(true);
            RemoteHost h = new RemoteHost(s);
            Map<String, Object> hello = new LinkedHashMap<>();
            hello.put("hello", "front");
            hello.put("v", Wire.VERSION);
            h.write(hello);
            s.setSoTimeout((int) TIMEOUT_MS);
            String line = h.in.readLine();
            s.setSoTimeout(0);
            if (line == null || !"back".equals(Json.str(Json.object(line), "hello"))) {
                s.close();
                return null;
            }
            return h;
        } catch (IOException | IllegalArgumentException e) {
            return null;
        }
    }

    /** Starts reading: events go to onEvent (reader thread), and onClosed runs when the back goes away. */
    void start(Consumer<String> onEvent, Runnable onClosed, boolean keepsJvmAlive) {
        this.onEvent = onEvent;
        this.onClosed = onClosed;
        Thread t = new Thread(this::readLoop, "back-link");
        // the front's windows are built only when shown: this thread is what keeps a hidden front alive
        t.setDaemon(!keepsJvmAlive);
        t.start();
        refresh(true);
        Map<String, Object> first;
        synchronized (this) {
            first = state;
        }
        prefs = new Prefs(new Prefs.Store() {
            @Override
            public java.util.Properties load() {
                return props(first);
            }

            @Override
            public void save(String key, String value) {
                send("set", "key", key, "value", value);
                stateAt = 0; // labels the back computes (the folder) change
            }

            @Override
            public void session(String key, String value) {
                save(key, value);
            }
        });
    }

    void close() {
        try {
            socket.close();
        } catch (IOException ignored) {
        }
    }

    private void readLoop() {
        try {
            String line;
            while ((line = in.readLine()) != null) {
                Map<String, Object> m;
                try {
                    m = Json.object(line);
                } catch (IllegalArgumentException e) {
                    continue;
                }
                String ev = Json.str(m, "ev");
                if (ev != null) {
                    onEvent.accept(ev);
                    continue;
                }
                long id = Json.num(m, "id", 0);
                Consumer<Map<String, Object>> c = waiting.get(id);
                if (c == null) continue;
                c.accept(m);
            }
        } catch (IOException ignored) {
        } finally {
            waiting.clear();
            onClosed.run();
        }
    }

    private synchronized void write(Map<String, Object> m) throws IOException {
        out.write((Json.write(m) + "\n").getBytes(StandardCharsets.UTF_8));
        out.flush();
    }

    private Map<String, Object> request(String op, Object... kv) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("id", ids.incrementAndGet());
        m.put("op", op);
        for (int i = 0; i + 1 < kv.length; i += 2) m.put((String) kv[i], kv[i + 1]);
        return m;
    }

    /** Fire and forget (the back still answers; nobody waits for it). */
    private void send(String op, Object... kv) {
        try {
            write(request(op, kv));
        } catch (IOException ignored) {
        }
    }

    /** Waits for the one reply; null when the back did not answer in time. */
    private Map<String, Object> call(String op, Object... kv) {
        Map<String, Object> req = request(op, kv);
        long id = (Long) req.get("id");
        CompletableFuture<Map<String, Object>> f = new CompletableFuture<>();
        waiting.put(id, f::complete);
        try {
            write(req);
            return f.get(TIMEOUT_MS, TimeUnit.MILLISECONDS);
        } catch (Exception e) {
            return null;
        } finally {
            waiting.remove(id);
        }
    }

    /** Each reply goes to onEdt on the EDT; the request ends with the first reply unless multi (then "end"). */
    private void async(boolean multi, Consumer<Map<String, Object>> onEdt, String op, Object... kv) {
        Map<String, Object> req = request(op, kv);
        long id = (Long) req.get("id");
        waiting.put(id, m -> {
            if (!multi || Json.bool(m, "end", false)) waiting.remove(id);
            EventQueue.invokeLater(() -> onEdt.accept(m));
        });
        try {
            write(req);
        } catch (IOException e) {
            waiting.remove(id);
        }
    }

    /** The choices as the back has them (PROTOCOL.md "prefs": settings.properties keys and values). */
    private static java.util.Properties props(Map<String, Object> state) {
        java.util.Properties p = new java.util.Properties();
        Map<String, Object> m = Json.obj(state, "prefs");
        if (m != null) m.forEach((k, v) -> {
            if (v != null) p.setProperty(k, String.valueOf(v));
        });
        return p;
    }

    /** What the windows read and change: saving a choice sends it to the back, which saves and applies it. */
    Prefs prefs() {
        return prefs;
    }

    // ---------------------------------------------------------------- state

    private synchronized void refresh(boolean force) {
        long now = System.currentTimeMillis();
        if (!force && now - stateAt < STALE_MS) return;
        Map<String, Object> f = new LinkedHashMap<>();
        f.put("status", filterStatus.name());
        f.put("text", filterText);
        f.put("sort", filterSort.name());
        f.put("site", filterMenus.site() == null ? "" : filterMenus.site().name());
        f.put("author", filterMenus.author());
        Map<String, Object> m = call("state", "filter", f);
        stateAt = System.currentTimeMillis();
        if (m == null) return;
        for (Object o : Json.list(m, "jobs")) {
            if (!(o instanceof Map<?, ?>)) continue;
            @SuppressWarnings("unchecked") Map<String, Object> jm = (Map<String, Object>) o;
            long id = Json.num(jm, "id", 0);
            Job j = jobs.get(id);
            if (j != null) Wire.update(j, jm);
            else if ((j = Wire.newJob(jm)) != null) jobs.put(id, j);
        }
        queue = rows(Json.list(m, "queue"));
        finished = rows(Json.list(m, "finished"));
        jobs.keySet().retainAll(new java.util.HashSet<>(ids(queue, finished)));
        state = m;
        Map<String, Object> fm = Json.obj(m, "filtered");
        if (fm != null) {
            Map<JobView.Filter, Integer> counts = new java.util.EnumMap<>(JobView.Filter.class);
            Map<String, Object> cm = Json.obj(fm, "counts");
            for (JobView.Filter x : JobView.Filter.values()) counts.put(x, cm == null ? 0 : (int) Json.num(cm, x.name(), 0));
            Map<instatray.core.Site, Integer> sites = new LinkedHashMap<>();
            for (Object o : Json.list(fm, "sites")) {
                if (!(o instanceof Map<?, ?>)) continue;
                @SuppressWarnings("unchecked") Map<String, Object> e = (Map<String, Object>) o;
                instatray.core.Site s = Wire.site(Json.str(e, "site", ""));
                if (s != null) sites.put(s, (int) Json.num(e, "count", 0));
            }
            Map<String, Integer> authors = new LinkedHashMap<>();
            for (Object o : Json.list(fm, "authors")) {
                if (!(o instanceof Map<?, ?>)) continue;
                @SuppressWarnings("unchecked") Map<String, Object> e = (Map<String, Object>) o;
                String name = Json.str(e, "name", "");
                if (!name.isEmpty()) authors.put(name, (int) Json.num(e, "count", 0));
            }
            filtered = new JobQuery.Result(rows(Json.list(fm, "shown")), counts, Json.str(fm, "summary", ""), sites, authors);
        }
        Prefs p = prefs;
        if (p != null) p.refresh(props(m));
    }

    private List<Job> rows(List<Object> idList) {
        List<Job> out = new ArrayList<>();
        for (Object o : idList) {
            Job j = o instanceof Number n ? jobs.get(n.longValue()) : null;
            if (j != null) out.add(j);
        }
        return out;
    }

    private static List<Long> ids(List<Job> a, List<Job> b) {
        List<Long> out = new ArrayList<>();
        for (Job j : a) out.add(j.id);
        for (Job j : b) out.add(j.id);
        return out;
    }

    private synchronized Map<String, Object> state() {
        refresh(false);
        return state;
    }

    private boolean flag(String key, boolean fallback) {
        return Json.bool(state(), key, fallback);
    }

    private synchronized void putState(String key, Object value) {
        Map<String, Object> s = new LinkedHashMap<>(state);
        s.put(key, value);
        state = s;
    }

    // ---------------------------------------------------------------- QueueHost

    @Override public synchronized List<Job> queueSnapshot() {
        refresh(false);
        return queue;
    }

    @Override public synchronized List<Job> finishedSnapshot() {
        refresh(false);
        return finished;
    }

    @Override public synchronized JobQuery.Result filter(JobView.Filter status, String search, JobQuery.Sort sort,
                                                         JobQuery.Menus menus, List<Job> ordered) {
        String text = search == null ? "" : search;
        if (status != filterStatus || !text.equals(filterText) || sort != filterSort || !menus.equals(filterMenus)
                || filtered == null) {
            filterStatus = status;
            filterText = text;
            filterSort = sort;
            filterMenus = menus;
            refresh(true);
        } else {
            refresh(false);
        }
        if (filtered == null) return QueueHost.super.filter(status, text, sort, menus, ordered); // the back did not answer
        return filtered;
    }

    @Override public boolean toolsBusy() {
        return flag("toolsBusy", false);
    }

    @Override public void move(Job job, int delta) {
        send("move", "job", job.id, "delta", delta == Integer.MIN_VALUE ? "top" : (Object) delta);
        stateAt = 0;
    }

    @Override public void cancel(Job job) {
        send("cancel", "job", job.id);
        stateAt = 0;
    }

    @Override public void cancelAll() {
        send("cancelAll");
        stateAt = 0;
    }

    @Override public void retry(Job job) {
        send("retry", "job", job.id);
        stateAt = 0;
    }

    @Override public void remove(Job job) {
        send("remove", "job", job.id);
        stateAt = 0;
    }

    @Override public void removeFinished(Predicate<Job> which) {
        List<Long> chosen = new ArrayList<>();
        for (Job j : finishedSnapshot()) if (which.test(j)) chosen.add(j.id);
        send("removeFinished", "jobs", chosen);
        stateAt = 0;
    }

    @Override public boolean isPaused() {
        return flag("paused", false);
    }

    @Override public void setPaused(boolean on) {
        putState("paused", on);
        send("set", "key", "paused", "value", String.valueOf(on));
    }

    @Override public void checkFiles() {
        send("checkFiles");
    }

    @Override public void deleteFiles(Job job) {
        send("deleteFiles", "job", job.id);
        stateAt = 0;
    }

    @Override public void redownload(Job job) {
        send("redownload", "job", job.id);
        stateAt = 0;
    }

    @Override public void open(String target) {
        send("open", "url", target);
    }

    @Override public void reveal(Path file) {
        send("reveal", "path", file.toString());
    }

    @Override public void openFolder(Path dir) {
        send("openFolder"); // always the back's videos folder
    }

    @Override public String output(Job job) {
        Map<String, Object> m = call("output", "job", job.id);
        return m == null ? "" : Json.str(m, "text", "");
    }

    // ---------------------------------------------------------------- IntakeHost

    @Override public void submit(String text, Runnable onNothingFound) {
        // the back answers only when nothing was found
        async(false, m -> onNothingFound.run(), "submit", "text", text);
    }

    @Override public JobView.Notice notice() {
        return Wire.notice(Json.obj(state(), "notice"));
    }

    @Override public void acceptNotice() {
        putState("notice", null);
        send("acceptNotice");
    }

    @Override public void dismissNotice() {
        putState("notice", null);
        send("dismissNotice");
    }

    @Override public void copyToClipboardSilently(String text) {
        send("copy", "text", text); // the back sets it, so its watcher knows not to download it
    }

    // ---------------------------------------------------------------- ActionsHost

    @Override public void inspect(Job job, Consumer<Inspection> onEdt) {
        async(true, m -> {
            if (m.containsKey("exists")) onEdt.accept(Wire.inspection(m));
        }, "inspect", "job", job.id);
    }

    @Override public void extractAudio(Job job, Consumer<AudioExtract.Result> onEdt) {
        async(false, m -> onEdt.accept(Wire.audio(m)), "extractAudio", "job", job.id);
    }

    // ---------------------------------------------------------------- SetupHost

    /** The picker is shown here (this process has the window); the back gets the folder as a choice. */
    @Override public void chooseVideosDir(java.awt.Window owner) {
        Path chosen = Pickers.folder(owner, Lang.t("Elige la carpeta para los videos"), prefs.videosDir());
        if (chosen != null) prefs.setVideosDir(chosen);
    }

    @Override public void cookiesSummary(Consumer<String> onEdt) {
        async(false, m -> onEdt.accept(Json.str(m, "text", "")), "cookiesSummary");
    }

    @Override public void cookieRows(Consumer<List<CookieRow>> onEdt) {
        async(false, m -> onEdt.accept(Wire.cookieRows(Json.list(m, "rows"))), "cookieRows");
    }

    @Override public void chooseCookieFile(java.awt.Window owner, Site site) {
        Path current = prefs.chosenCookies(site);
        Path picked = Pickers.file(owner, Lang.f("Elige el archivo de cookies de %s", SiteNames.display(site)),
                current != null ? current.getParent() : Platform.downloadsDir(), "cookies (*.txt)", "txt");
        if (picked != null) prefs.setChosenCookies(site, picked);
    }

    @Override public void findResidue(Consumer<Residue> onEdt) {
        async(false, m -> onEdt.accept(Wire.residue(m)), "findResidue");
    }

    @Override public void deleteResidue(Residue residue, Consumer<String> onEdt) {
        async(false, m -> onEdt.accept(Json.str(m, "text", "")), "deleteResidue", "files", Wire.paths(residue.files()));
    }

    @Override public void autostart(Consumer<Autostart.Status> onEdt) {
        async(false, m -> onEdt.accept(Wire.autostart(m)), "autostart");
    }

    @Override public void setAutostart(boolean on, Consumer<Autostart.Status> onEdt) {
        async(false, m -> onEdt.accept(Wire.autostart(m)), "setAutostart", "on", on);
    }

    @Override public List<String> missingTools() {
        Map<String, Object> m = call("missingTools");
        return m == null ? List.of() : Json.strings(m, "tools");
    }

    @Override public void installTools(Consumer<String> progress, Runnable done) {
        async(true, m -> {
            if (Json.bool(m, "end", false)) done.run();
            else progress.accept(Json.str(m, "progress", ""));
        }, "installTools");
    }
}
