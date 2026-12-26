import instatray.core.Link;
import instatray.core.Site;
import java.time.LocalDateTime;
import java.time.ZoneId;
import java.util.List;

public class JobQueryTest {
    static final ZoneId ZONE = ZoneId.of("America/Bogota");
    static final long NOW = LocalDateTime.of(2026, 12, 26, 15, 0).atZone(ZONE).toInstant().toEpochMilli();
    static final long H = 3_600_000L, D = 24 * H;

    static Job job(Site site, String key, long at, Job.Status st, String title) {
        Job j = new Job(new Link(site, key, "https://example.com/" + key), at);
        j.status = st;
        j.title = title;
        return j;
    }

    public static void main(String[] args) {
        Job pan = job(Site.YOUTUBE, "yt:pan", NOW - 2 * H, Job.Status.DONE, "Cómo hacer Pan casero");
        pan.published = "20261101";
        pan.bytes = 50;
        pan.files = List.of("/Users/me/Documents/Videos/pan_casero [abc].mp4");
        Job baile = job(Site.TIKTOK, "tt:1", NOW - 20 * H, Job.Status.DONE, "Baile viral");  // yesterday 19:00
        baile.published = "20250105";
        baile.bytes = 900;
        Job gato = job(Site.INSTAGRAM, "ig:2", NOW - 3 * D, Job.Status.FAILED, "Gato y pan");
        gato.message = "Faltan las cookies de Instagram";
        Job viejo = job(Site.X, "x:3", NOW - 40 * D, Job.Status.DONE, "");
        viejo.missing = true;
        viejo.bytes = -1;
        Job cola = job(Site.YOUTUBE, "yt:q", NOW - D, Job.Status.QUEUED, "En espera");
        Job bajando = job(Site.TWITCH, "twvod:9", NOW, Job.Status.DOWNLOADING, "Directo");
        List<Job> all = List.of(bajando, cola, pan, baile, gato, viejo);

        T.eq("emptyShowsAll", keys(all), keys(run("", JobView.Filter.ALL, all)));
        T.eq("emptyNoSummary", "", JobQuery.run(JobView.Filter.ALL, " ", JobQuery.Sort.NEWEST, all, NOW, ZONE).summary());
        T.eq("wordAccentCase", List.of("yt:pan", "ig:2"), keys(run("PAN", JobView.Filter.ALL, all)));
        T.eq("accentInQuery", List.of("yt:pan"), keys(run("cómo", JobView.Filter.ALL, all)));
        T.eq("allWords", List.of("ig:2"), keys(run("gato pan", JobView.Filter.ALL, all)));
        T.eq("exclude", List.of("yt:pan"), keys(run("pan -gato", JobView.Filter.ALL, all)));
        T.eq("phrase", List.of("yt:pan"), keys(run("\"pan casero\"", JobView.Filter.ALL, all)));
        T.eq("phraseNotWords", List.of(), keys(run("\"casero pan\"", JobView.Filter.ALL, all)));
        T.eq("site", List.of("yt:q", "yt:pan"), keys(run("youtube", JobView.Filter.ALL, all)));
        T.eq("twoSitesAreOr", List.of("yt:q", "yt:pan", "tt:1"), keys(run("youtube tiktok", JobView.Filter.ALL, all)));
        T.eq("twitterIsX", List.of("x:3"), keys(run("twitter", JobView.Filter.ALL, all)));
        T.eq("today", List.of("twvod:9", "yt:pan"), keys(run("hoy", JobView.Filter.ALL, all)));
        T.eq("yesterday", List.of("yt:q", "tt:1"), keys(run("ayer", JobView.Filter.ALL, all)));
        T.eq("week", List.of("twvod:9", "yt:q", "yt:pan", "tt:1", "ig:2"), keys(run("semana", JobView.Filter.ALL, all)));
        T.eq("englishWeek", keys(run("semana", JobView.Filter.ALL, all)), keys(run("week", JobView.Filter.ALL, all)));
        T.eq("missing", List.of("x:3"), keys(run("borrados", JobView.Filter.ALL, all)));
        T.eq("message", List.of("ig:2"), keys(run("cookies", JobView.Filter.ALL, all)));
        T.eq("fileName", List.of("yt:pan"), keys(run("[abc]", JobView.Filter.ALL, all)));
        T.eq("withChip", List.of("yt:pan"), keys(run("pan", JobView.Filter.DONE, all)));
        T.eq("combined", List.of("tt:1"), keys(run("tiktok ayer baile", JobView.Filter.DONE, all)));

        JobQuery.Result r = JobQuery.run(JobView.Filter.DONE, "pan", JobQuery.Sort.NEWEST, all, NOW, ZONE);
        T.eq("countsWithSearch", 2, r.counts().get(JobView.Filter.ALL));
        T.eq("countsFailed", 1, r.counts().get(JobView.Filter.FAILED));
        T.eq("countsDone", 1, r.counts().get(JobView.Filter.DONE));
        T.check("summary", r.summary().contains("«pan»") && r.summary().endsWith("1 de 6"), r.summary());
        String s2 = JobQuery.run(JobView.Filter.ALL, "youtube tiktok hoy -gato", JobQuery.Sort.NEWEST, all, NOW, ZONE).summary();
        T.check("summaryParts", s2.startsWith("YouTube o TikTok · hoy · sin «gato»"), s2);

        // order: the queue stays on top as it was; finished rows follow the choice
        T.eq("newest", List.of("twvod:9", "yt:q", "yt:pan", "tt:1", "ig:2", "x:3"), keys(sort(JobQuery.Sort.NEWEST, all)));
        T.eq("oldest", List.of("twvod:9", "yt:q", "x:3", "ig:2", "tt:1", "yt:pan"), keys(sort(JobQuery.Sort.OLDEST, all)));
        T.eq("publishedNewest", List.of("twvod:9", "yt:q", "yt:pan", "tt:1", "ig:2", "x:3"), keys(sort(JobQuery.Sort.PUBLISHED_NEWEST, all)));
        T.eq("publishedOldest", List.of("twvod:9", "yt:q", "tt:1", "yt:pan", "ig:2", "x:3"), keys(sort(JobQuery.Sort.PUBLISHED_OLDEST, all)));
        T.eq("title", List.of("twvod:9", "yt:q", "tt:1", "yt:pan", "ig:2", "x:3"), keys(sort(JobQuery.Sort.TITLE, all)));
        T.eq("size", List.of("twvod:9", "yt:q", "tt:1", "yt:pan", "ig:2", "x:3"), keys(sort(JobQuery.Sort.SIZE, all)));
        T.eq("sortParse", JobQuery.Sort.TITLE, JobQuery.Sort.parse("title"));
        T.eq("sortParseUnknown", JobQuery.Sort.NEWEST, JobQuery.Sort.parse("nope"));

        T.eq("publishedShown", "20/12/2026", JobView.publishedDate("20261220"));
        pan.missing = false;
        T.check("subtitleHasPublished", JobView.subtitle(pan, 0, NOW).contains("publicado 01/11/2026"), JobView.subtitle(pan, 0, NOW));
        pan.author = "horse dentist";
        T.check("subtitleHasAuthor", JobView.subtitle(pan, 0, NOW).endsWith("publicado 01/11/2026 por horse dentist"),
                JobView.subtitle(pan, 0, NOW));
        authorsAndMenus();
        T.done();
    }

    /** Same cases as back/app/src/query.rs authors_and_menus: both sides answer alike. */
    static void authorsAndMenus() {
        Job x1 = job(Site.X, "x:1", NOW - H, Job.Status.DONE, "uno"), x2 = job(Site.X, "x:2", NOW - 2 * H, Job.Status.DONE, "dos"),
                y3 = job(Site.YOUTUBE, "yt:3", NOW - 3 * H, Job.Status.DONE, "tres"),
                y4 = job(Site.YOUTUBE, "yt:4", NOW - 4 * H, Job.Status.FAILED, "cuatro"),
                t5 = job(Site.TIKTOK, "tt:5", NOW - 5 * H, Job.Status.DONE, "cinco");
        x1.author = "horse dentist";
        x2.author = "Señor Gato";
        y3.author = "horse dentist";
        t5.author = "-";
        List<Job> all = List.of(x1, x2, y3, y4, t5);
        T.eq("@author", List.of("x:1", "yt:3"), keys(run("@horse", JobView.Filter.ALL, all)));
        T.eq("@accents", List.of("x:2"), keys(run("@senor", JobView.Filter.ALL, all)));
        T.eq("@quoted", List.of("x:1", "x:2", "yt:3"), keys(run("@\"horse dentist\" @gato", JobView.Filter.ALL, all)));
        T.check("@summary", JobQuery.run(JobView.Filter.ALL, "@horse youtube", JobQuery.Sort.NEWEST, all, NOW, ZONE)
                .summary().startsWith("YouTube · @horse"), "");
        T.eq("@dash", List.of(), keys(run("@-", JobView.Filter.ALL, all)));
        T.eq("wordFindsAuthor", List.of("x:1", "yt:3"), keys(run("dentist", JobView.Filter.ALL, all)));
        JobQuery.Result r = JobQuery.run(JobView.Filter.ALL, "", JobQuery.Sort.NEWEST, JobQuery.Menus.ALL, all, NOW, ZONE);
        T.eq("sites", List.of(Site.X, Site.YOUTUBE, Site.TIKTOK), List.copyOf(r.sites().keySet()));
        T.eq("siteCounts", List.of(2, 2, 1), List.copyOf(r.sites().values()));
        T.eq("authors", List.of("horse dentist", "Señor Gato"), List.copyOf(r.authors().keySet()));
        T.eq("noMenuNoSummary", "", r.summary());
        r = JobQuery.run(JobView.Filter.ALL, "", JobQuery.Sort.NEWEST, new JobQuery.Menus(Site.X, ""), all, NOW, ZONE);
        T.eq("menuSite", List.of("x:1", "x:2"), keys(r.shown()));
        T.eq("menuSiteAuthors", List.of(1, 1), List.copyOf(r.authors().values()));
        T.check("menuSummary", r.summary().endsWith("2 de 5") && !r.summary().contains("—"), r.summary());
        JobQuery.Menus horse = new JobQuery.Menus(null, "horse dentist");
        r = JobQuery.run(JobView.Filter.ALL, "", JobQuery.Sort.NEWEST, horse, all, NOW, ZONE);
        T.eq("menuAuthor", List.of("x:1", "yt:3"), keys(r.shown()));
        T.eq("menuAuthorSites", List.of(Site.X, Site.YOUTUBE), List.copyOf(r.sites().keySet()));
        r = JobQuery.run(JobView.Filter.FAILED, "", JobQuery.Sort.NEWEST, horse, all, NOW, ZONE);
        T.check("menuChipCounts", r.counts().get(JobView.Filter.DONE) == 2 && r.shown().isEmpty(), "");
    }

    static List<Job> run(String q, JobView.Filter f, List<Job> all) {
        return JobQuery.run(f, q, JobQuery.Sort.NEWEST, all, NOW, ZONE).shown();
    }

    static List<Job> sort(JobQuery.Sort s, List<Job> all) {
        return JobQuery.run(JobView.Filter.ALL, "", s, all, NOW, ZONE).shown();
    }

    static List<String> keys(List<Job> jobs) {
        return jobs.stream().map(j -> j.link.key()).toList();
    }
}
