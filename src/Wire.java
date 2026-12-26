import instatray.core.Link;
import instatray.core.Quality;
import instatray.core.Site;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * The JSON shapes of the back/front channel (PROTOCOL.md), both ways. Keep the field names in step with the
 * document: another implementation of either side is meant to be written from it alone.
 */
final class Wire {

    static final int VERSION = 1;

    private Wire() {
    }

    // ---------------------------------------------------------------- job

    static Map<String, Object> job(Job j) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("id", j.id);
        m.put("created", j.createdAt);
        m.put("site", j.link.site().name());
        m.put("key", j.link.key());
        m.put("url", j.link.url());
        m.put("status", j.status.name());
        m.put("percent", j.percent);
        m.put("message", j.message);
        m.put("files", j.files);
        m.put("page", j.page);
        m.put("attempt", j.attempt);
        m.put("title", j.title);
        m.put("published", j.published);
        m.put("speed", j.speed);
        m.put("eta", j.eta);
        m.put("bytes", j.bytes);
        m.put("missing", j.missing);
        m.put("notBefore", j.notBefore);
        return m;
    }

    /** A new front copy of the row, or null when the site is unknown (a newer back). */
    static Job newJob(Map<String, Object> m) {
        Site site = site(Json.str(m, "site"));
        if (site == null) return null;
        Job j = new Job(Json.num(m, "id", 0), new Link(site, Json.str(m, "key", ""), Json.str(m, "url", "")),
                Json.num(m, "created", 0));
        update(j, m);
        return j;
    }

    /** The mutable fields, in place: the window keeps its selection on the same Job object. */
    static void update(Job j, Map<String, Object> m) {
        try {
            j.status = Job.Status.valueOf(Json.str(m, "status", "QUEUED"));
        } catch (IllegalArgumentException ignored) {
        }
        j.percent = (int) Json.num(m, "percent", -1);
        j.message = Json.str(m, "message", "");
        j.files = List.copyOf(Json.strings(m, "files"));
        j.page = Json.str(m, "page", "");
        j.attempt = (int) Json.num(m, "attempt", 0);
        j.title = Json.str(m, "title", "");
        j.published = Json.str(m, "published", "");
        j.speed = Json.str(m, "speed", "");
        j.eta = Json.str(m, "eta", "");
        j.bytes = Json.num(m, "bytes", -1);
        j.missing = Json.bool(m, "missing", false);
        j.notBefore = Json.num(m, "notBefore", 0);
    }

    // ---------------------------------------------------------------- notice

    static Map<String, Object> notice(JobView.Notice n) {
        if (n == null) return null;
        List<Object> links = new ArrayList<>();
        for (Link l : n.links()) links.add(link(l));
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("kind", n.kind().name());
        m.put("links", links);
        return m;
    }

    @SuppressWarnings("unchecked")
    static JobView.Notice notice(Map<String, Object> m) {
        if (m == null) return null;
        List<Link> links = new ArrayList<>();
        for (Object o : Json.list(m, "links")) {
            if (o instanceof Map<?, ?> lm) {
                Link l = link((Map<String, Object>) lm);
                if (l != null) links.add(l);
            }
        }
        if (links.isEmpty()) return null;
        try {
            return new JobView.Notice(JobView.Notice.Kind.valueOf(Json.str(m, "kind", "")), links);
        } catch (IllegalArgumentException e) {
            return null;
        }
    }

    static Map<String, Object> link(Link l) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("site", l.site().name());
        m.put("key", l.key());
        m.put("url", l.url());
        return m;
    }

    static Link link(Map<String, Object> m) {
        Site site = site(Json.str(m, "site"));
        return site == null ? null : new Link(site, Json.str(m, "key", ""), Json.str(m, "url", ""));
    }

    // ---------------------------------------------------------------- Acciones, Limpiar residuos, Cookies, Inicio

    static Map<String, Object> inspection(ActionsHost.Inspection i) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("file", i.file() == null ? null : i.file().toString());
        m.put("exists", i.exists());
        m.put("fileHeight", i.fileHeight());
        m.put("setting", i.setting().name());
        m.put("ownSetting", i.ownSetting());
        m.put("plannedHeight", i.plannedHeight());
        m.put("original", i.original());
        return m;
    }

    static ActionsHost.Inspection inspection(Map<String, Object> m) {
        String file = Json.str(m, "file");
        return new ActionsHost.Inspection(file == null ? null : Paths.get(file), Json.bool(m, "exists", false),
                (int) Json.num(m, "fileHeight", 0), Quality.parse(Json.str(m, "setting")),
                Json.bool(m, "ownSetting", false), (int) Json.num(m, "plannedHeight", 0),
                Json.bool(m, "original", false));
    }

    static Map<String, Object> audio(AudioExtract.Result r) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("outcome", r.outcome().name());
        m.put("file", r.file() == null ? null : r.file().toString());
        m.put("codec", r.codec());
        m.put("encoder", r.encoder());
        m.put("tried", r.tried());
        return m;
    }

    static AudioExtract.Result audio(Map<String, Object> m) {
        AudioExtract.Outcome outcome;
        try {
            outcome = AudioExtract.Outcome.valueOf(Json.str(m, "outcome", ""));
        } catch (IllegalArgumentException e) {
            outcome = AudioExtract.Outcome.FAILED;
        }
        String file = Json.str(m, "file");
        return new AudioExtract.Result(outcome, file == null ? null : Paths.get(file), Json.str(m, "codec", ""),
                Json.str(m, "encoder", ""), (int) Json.num(m, "tried", 0));
    }

    static Map<String, Object> residue(SetupHost.Residue r) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("files", paths(r.files()));
        m.put("bytes", r.bytes());
        m.put("folderUnreadable", r.folderUnreadable());
        return m;
    }

    static SetupHost.Residue residue(Map<String, Object> m) {
        return new SetupHost.Residue(toPaths(Json.strings(m, "files")), Json.num(m, "bytes", 0),
                Json.bool(m, "folderUnreadable", false));
    }

    static Map<String, Object> cookieRow(SetupHost.CookieRow r) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("site", r.site().name());
        m.put("name", r.name());
        m.put("file", r.file() == null ? null : r.file().toString());
        m.put("chosen", r.chosen());
        m.put("on", r.on());
        return m;
    }

    @SuppressWarnings("unchecked")
    static List<SetupHost.CookieRow> cookieRows(List<Object> list) {
        List<SetupHost.CookieRow> rows = new ArrayList<>();
        for (Object o : list) {
            if (!(o instanceof Map<?, ?> om)) continue;
            Map<String, Object> m = (Map<String, Object>) om;
            Site site = site(Json.str(m, "site"));
            if (site == null) continue;
            String file = Json.str(m, "file");
            rows.add(new SetupHost.CookieRow(site, Json.str(m, "name", site.label()),
                    file == null ? null : Paths.get(file), Json.bool(m, "chosen", false), Json.bool(m, "on", true)));
        }
        return rows;
    }

    static Map<String, Object> autostart(Autostart.Status s) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("state", s.state().name());
        m.put("other", s.other());
        return m;
    }

    static Autostart.Status autostart(Map<String, Object> m) {
        Autostart.State state;
        try {
            state = Autostart.State.valueOf(Json.str(m, "state", ""));
        } catch (IllegalArgumentException e) {
            state = Autostart.State.UNAVAILABLE;
        }
        return new Autostart.Status(state, Json.str(m, "other"));
    }

    // ---------------------------------------------------------------- helpers

    static Site site(String name) {
        if (name == null) return null;
        try {
            return Site.valueOf(name);
        } catch (IllegalArgumentException e) {
            return null;
        }
    }

    static List<String> paths(List<Path> files) {
        List<String> out = new ArrayList<>();
        for (Path p : files) out.add(p.toString());
        return out;
    }

    static List<Path> toPaths(List<String> files) {
        List<Path> out = new ArrayList<>();
        for (String f : files) out.add(Paths.get(f));
        return out;
    }
}
