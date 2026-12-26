import instatray.core.Quality;
import instatray.core.Site;
import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.function.Consumer;

/**
 * The back's end of one front connection (PROTOCOL.md): reads the front's requests, answers them from the back's
 * parts (the queue, the link intake, Acciones, Ajustes and the choices), and pushes events ("show", "quit"). Rows
 * travel as changes only: per connection it remembers what it last sent of each job.
 */
final class BackLink {

    /** What the back gives the front: the same four hosts the windows had in one process, and the choices. */
    record Back(QueueHost queue, IntakeHost intake, ActionsHost actions, SetupHost setup, Prefs prefs) {
    }

    private final Socket socket;
    private final Back back;
    private final QueueHost host;
    private final Consumer<String> log;
    private final OutputStream out;
    /** Job id -> its JSON as last sent on this connection. */
    private final Map<Long, String> sent = new HashMap<>();
    private volatile boolean closed;

    BackLink(Socket socket, Back back, Consumer<String> log) throws IOException {
        this.socket = socket;
        this.back = back;
        this.host = back.queue();
        this.log = log;
        this.out = socket.getOutputStream();
    }

    boolean isOpen() {
        return !closed;
    }

    /** "show" (open the window) or "quit" (the front exits). */
    void event(String name) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("ev", name);
        send(m);
    }

    void close() {
        closed = true;
        try {
            socket.close();
        } catch (IOException ignored) {
        }
    }

    synchronized void send(Map<String, Object> m) {
        if (closed) return;
        try {
            out.write((Json.write(m) + "\n").getBytes(StandardCharsets.UTF_8));
            out.flush();
        } catch (IOException e) {
            close();
        }
    }

    /** Serves requests until the front disconnects; the hello line has already been read. afterHello: e.g. "show". */
    void serve(BufferedReader in, Runnable afterHello) {
        Map<String, Object> hello = new LinkedHashMap<>();
        hello.put("hello", "back");
        hello.put("v", Wire.VERSION);
        hello.put("pid", ProcessHandle.current().pid());
        send(hello);
        afterHello.run();
        try {
            String line;
            while ((line = in.readLine()) != null) {
                Map<String, Object> req;
                try {
                    req = Json.object(line);
                } catch (IllegalArgumentException e) {
                    log.accept("Front sent bad JSON: " + e.getMessage());
                    continue;
                }
                long id = Json.num(req, "id", 0);
                try {
                    handle(id, Json.str(req, "op", ""), req);
                } catch (RuntimeException e) {
                    log.accept("ERROR front op " + Json.str(req, "op") + ": " + e);
                    reply(id, Map.of("error", String.valueOf(e)));
                }
            }
        } catch (IOException ignored) {
        } finally {
            close();
        }
    }

    static BufferedReader reader(Socket s) throws IOException {
        return new BufferedReader(new InputStreamReader(s.getInputStream(), StandardCharsets.UTF_8));
    }

    private void reply(long id, Map<String, Object> body) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("id", id);
        m.putAll(body);
        send(m);
    }

    private void ok(long id) {
        reply(id, Map.of());
    }

    private Job job(Map<String, Object> req) {
        long id = Json.num(req, "job", -1);
        for (Job j : host.queueSnapshot()) if (j.id == id) return j;
        for (Job j : host.finishedSnapshot()) if (j.id == id) return j;
        return null;
    }

    private void handle(long id, String op, Map<String, Object> req) {
        switch (op) {
            case "state" -> reply(id, state(Json.obj(req, "filter")));
            case "output" -> {
                Job j = job(req);
                reply(id, Map.of("text", j == null ? "" : host.output(j)));
            }
            case "submit" -> back.intake().submit(Json.str(req, "text", ""), () -> reply(id, Map.of("found", false)));
            case "acceptNotice" -> {
                back.intake().acceptNotice();
                ok(id);
            }
            case "dismissNotice" -> {
                back.intake().dismissNotice();
                ok(id);
            }
            case "move", "cancel", "retry", "remove", "deleteFiles", "redownload" -> {
                Job j = job(req);
                if (j != null) {
                    switch (op) {
                        case "move" -> {
                            Object d = req.get("delta");
                            host.move(j, "top".equals(d) ? Integer.MIN_VALUE : (int) Json.num(req, "delta", 0));
                        }
                        case "cancel" -> host.cancel(j);
                        case "retry" -> host.retry(j);
                        case "remove" -> host.remove(j);
                        case "deleteFiles" -> host.deleteFiles(j);
                        default -> host.redownload(j);
                    }
                }
                ok(id);
            }
            case "cancelAll" -> {
                host.cancelAll();
                ok(id);
            }
            case "removeFinished" -> {
                Set<Long> ids = new HashSet<>();
                for (Object o : Json.list(req, "jobs")) if (o instanceof Number n) ids.add(n.longValue());
                host.removeFinished(j -> ids.contains(j.id));
                ok(id);
            }
            case "set" -> {
                String key = Json.str(req, "key", "");
                Object v = req.get("value"); // a string as settings.properties has it; numbers and booleans too
                String value = v == null ? null : String.valueOf(v);
                if (key.equals("paused")) host.setPaused(Boolean.parseBoolean(value));
                else back.prefs().apply(key, value);
                ok(id);
            }
            case "openFolder" -> {
                Opener.openPath(back.prefs().videosDir());
                ok(id);
            }
            case "reveal" -> {
                Opener.reveal(Paths.get(Json.str(req, "path", "")));
                ok(id);
            }
            case "open" -> {
                Opener.open(Json.str(req, "url", ""));
                ok(id);
            }
            case "copy" -> {
                back.intake().copyToClipboardSilently(Json.str(req, "text", ""));
                ok(id);
            }
            case "checkFiles" -> {
                host.checkFiles();
                ok(id);
            }
            case "inspect" -> {
                Job j = job(req);
                if (j == null) {
                    reply(id, Map.of("end", true));
                    return;
                }
                back.actions().inspect(j, i -> {
                    Map<String, Object> m = Wire.inspection(i);
                    m.put("end", i.plannedHeight() != -1); // the second answer, or the only one
                    reply(id, m);
                });
            }
            case "extractAudio" -> {
                Job j = job(req);
                if (j == null) reply(id, Wire.audio(AudioExtract.Result.of(AudioExtract.Outcome.NO_FILE)));
                else back.actions().extractAudio(j, r -> reply(id, Wire.audio(r)));
            }
            case "findResidue" -> back.setup().findResidue(r -> reply(id, Wire.residue(r)));
            case "deleteResidue" -> back.setup().deleteResidue(
                    new SetupHost.Residue(Wire.toPaths(Json.strings(req, "files")), 0, false),
                    text -> reply(id, Map.of("text", text)));
            case "cookiesSummary" -> back.setup().cookiesSummary(text -> reply(id, Map.of("text", text)));
            case "cookieRows" -> back.setup().cookieRows(rows -> {
                List<Object> list = new ArrayList<>();
                for (SetupHost.CookieRow r : rows) list.add(Wire.cookieRow(r));
                reply(id, Map.of("rows", list));
            });
            case "autostart" -> back.setup().autostart(s -> reply(id, Wire.autostart(s)));
            case "setAutostart" -> back.setup().setAutostart(Json.bool(req, "on", false), s -> reply(id, Wire.autostart(s)));
            case "missingTools" -> reply(id, Map.of("tools", back.setup().missingTools()));
            case "installTools" -> back.setup().installTools(text -> reply(id, Map.of("progress", text)),
                    () -> reply(id, Map.of("end", true)));
            default -> reply(id, Map.of("error", "unknown op " + op));
        }
    }

    /** Everything the window shows, with only the rows that changed since the last state on this connection. */
    private Map<String, Object> state(Map<String, Object> filter) {
        List<Job> queue = host.queueSnapshot(), finished = host.finishedSnapshot();
        List<Object> queueIds = new ArrayList<>(), finishedIds = new ArrayList<>(), changed = new ArrayList<>();
        Set<Long> present = new HashSet<>();
        for (List<Job> list : List.of(queue, finished)) {
            for (Job j : list) {
                (list == queue ? queueIds : finishedIds).add(j.id);
                if (!present.add(j.id)) continue;
                Map<String, Object> m = Wire.job(j);
                String text = Json.write(m);
                if (!text.equals(sent.put(j.id, text))) changed.add(m);
            }
        }
        sent.keySet().retainAll(present);

        Map<String, Object> prefs = new LinkedHashMap<>();
        back.prefs().snapshot().forEach((k, v) -> prefs.put(String.valueOf(k), String.valueOf(v)));

        Map<String, Object> m = new LinkedHashMap<>();
        m.put("paused", host.isPaused());
        m.put("toolsBusy", host.toolsBusy());
        m.put("videosFolder", back.prefs().videosFolderLabel());
        m.put("notice", Wire.notice(back.intake().notice()));
        m.put("prefs", prefs);
        m.put("queue", queueIds);
        m.put("finished", finishedIds);
        m.put("jobs", changed);
        if (filter != null) { // the window's chip + search box, answered here (JobQuery)
            JobView.Filter status;
            try {
                status = JobView.Filter.valueOf(Json.str(filter, "status", "ALL"));
            } catch (IllegalArgumentException e) {
                status = JobView.Filter.ALL;
            }
            JobQuery.Result r = host.filter(status, Json.str(filter, "text", ""),
                    JobQuery.Sort.parse(Json.str(filter, "sort", "NEWEST")), JobView.ordered(queue, finished));
            List<Object> shown = new ArrayList<>();
            for (Job j : r.shown()) shown.add(j.id);
            Map<String, Object> counts = new LinkedHashMap<>();
            r.counts().forEach((f, n) -> counts.put(f.name(), n));
            Map<String, Object> fm = new LinkedHashMap<>();
            fm.put("shown", shown);
            fm.put("counts", counts);
            fm.put("summary", r.summary());
            m.put("filtered", fm);
        }
        return m;
    }
}
