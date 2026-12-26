import instatray.core.Link;
import instatray.core.Quality;
import instatray.core.Site;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/**
 * The JSON shapes of the back/front channel (PROTOCOL.md), as the front reads them (the back writes them in
 * back/app/src/wire.rs). Keep the field names in step with the document: either side is written from it alone.
 */
final class Wire {

    static final int VERSION = 1;

    private Wire() {
    }

    // ---------------------------------------------------------------- job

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
        j.author = Json.str(m, "author", "");
        j.speed = Json.str(m, "speed", "");
        j.eta = Json.str(m, "eta", "");
        j.bytes = Json.num(m, "bytes", -1);
        j.missing = Json.bool(m, "missing", false);
        j.notBefore = Json.num(m, "notBefore", 0);
    }

    // ---------------------------------------------------------------- notice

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

    static Link link(Map<String, Object> m) {
        Site site = site(Json.str(m, "site"));
        return site == null ? null : new Link(site, Json.str(m, "key", ""), Json.str(m, "url", ""));
    }

    // ---------------------------------------------------------------- Acciones, Limpiar residuos, Cookies, Inicio

    static ActionsHost.Inspection inspection(Map<String, Object> m) {
        String file = Json.str(m, "file");
        return new ActionsHost.Inspection(file == null ? null : Paths.get(file), Json.bool(m, "exists", false),
                (int) Json.num(m, "fileHeight", 0), Quality.parse(Json.str(m, "setting")),
                Json.bool(m, "ownSetting", false), (int) Json.num(m, "plannedHeight", 0),
                Json.bool(m, "original", false));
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

    static SetupHost.Residue residue(Map<String, Object> m) {
        return new SetupHost.Residue(toPaths(Json.strings(m, "files")), Json.num(m, "bytes", 0),
                Json.bool(m, "folderUnreadable", false));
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
