import instatray.core.Site;
import java.text.Normalizer;
import java.time.LocalDate;
import java.time.ZoneId;
import java.util.ArrayList;
import java.util.EnumMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * The window's search, run by the back (PROTOCOL.md, "Filters"): one box of plain words, understood as
 * - a site name ("youtube", "tiktok", "x"…): only those sites (several = any of them);
 * - a time word: hoy/today, ayer/yesterday, semana/week (7 days), mes/month (30 days), año/year (365 days);
 * - borrados/borrado/missing: finished downloads whose file is gone;
 * - -word: rows that do NOT contain it; "two words": that exact phrase;
 * - anything else: must appear in the title, link, file name, message or site (accents and case ignored).
 * Combined with the status chip. Pure: tested in JobQueryTest.
 */
final class JobQuery {

    enum Since { ALL, TODAY, YESTERDAY, WEEK, MONTH, YEAR }

    /** Order of the finished rows (what is downloading and waiting keeps the queue's order, on top). */
    enum Sort {
        NEWEST(Lang.key("Más recientes")), OLDEST(Lang.key("Más antiguas")),
        PUBLISHED_NEWEST(Lang.key("Publicadas hace poco")), PUBLISHED_OLDEST(Lang.key("Publicadas hace más")),
        TITLE(Lang.key("Título (A–Z)")), SIZE(Lang.key("Más pesadas"));

        final String label; // Spanish key

        Sort(String label) {
            this.label = label;
        }

        static Sort parse(String s) {
            for (Sort o : values()) if (o.name().equalsIgnoreCase(s)) return o;
            return NEWEST;
        }
    }

    record Parsed(Set<Site> sites, Since since, boolean missing, List<String> words, List<String> excluded) {
        boolean isEmpty() {
            return sites.isEmpty() && since == Since.ALL && !missing && words.isEmpty() && excluded.isEmpty();
        }
    }

    /** shown: the rows to list, in order; counts: per chip, with the search applied; summary: "" when no search. */
    record Result(List<Job> shown, Map<JobView.Filter, Integer> counts, String summary) {
    }

    private static final Pattern TOKEN = Pattern.compile("(-?)\"([^\"]*)\"?|(\\S+)");

    private JobQuery() {
    }

    static Result run(JobView.Filter status, String text, Sort sort, List<Job> ordered, long now, ZoneId zone) {
        Parsed p = parse(text);
        Map<JobView.Filter, Integer> counts = new EnumMap<>(JobView.Filter.class);
        for (JobView.Filter f : JobView.Filter.values()) counts.put(f, 0);
        List<Job> shown = new ArrayList<>();
        for (Job j : ordered) {
            if (!matches(p, j, now, zone)) continue;
            for (JobView.Filter f : JobView.Filter.values()) if (JobView.matches(f, j)) counts.merge(f, 1, Integer::sum);
            if (JobView.matches(status, j)) shown.add(j);
        }
        return new Result(sorted(shown, sort), counts, p.isEmpty() ? "" : summary(p, shown.size(), ordered.size()));
    }

    /** The unfinished rows first as they came (queue order), then the finished ones in the chosen order. */
    static List<Job> sorted(List<Job> rows, Sort sort) {
        List<Job> out = new ArrayList<>(), finished = new ArrayList<>();
        for (Job j : rows) (j.isFinished() ? finished : out).add(j);
        java.util.Comparator<Job> newest = java.util.Comparator.comparingLong((Job j) -> j.createdAt).reversed();
        java.util.Comparator<Job> c = switch (sort == null ? Sort.NEWEST : sort) {
            case NEWEST -> newest;
            case OLDEST -> java.util.Comparator.comparingLong((Job j) -> j.createdAt);
            // unknown publication dates last either way, newest download first among them
            case PUBLISHED_NEWEST -> java.util.Comparator.comparing((Job j) -> !j.hasPublished())
                    .thenComparing(java.util.Comparator.comparing((Job j) -> j.published).reversed()).thenComparing(newest);
            case PUBLISHED_OLDEST -> java.util.Comparator.comparing((Job j) -> !j.hasPublished())
                    .thenComparing((Job j) -> j.published).thenComparing(newest);
            case TITLE -> java.util.Comparator.comparing((Job j) -> j.title.isBlank())
                    .thenComparing((Job j) -> fold(j.title.strip())).thenComparing(newest);
            case SIZE -> java.util.Comparator.comparingLong((Job j) -> j.bytes).reversed().thenComparing(newest);
        };
        finished.sort(c);
        out.addAll(finished);
        return out;
    }

    static Parsed parse(String text) {
        Set<Site> sites = new LinkedHashSet<>();
        Since since = Since.ALL;
        boolean missing = false;
        List<String> words = new ArrayList<>(), excluded = new ArrayList<>();
        Matcher m = TOKEN.matcher(text == null ? "" : text);
        while (m.find()) {
            if (m.group(2) != null) { // "a phrase", or -"a phrase"
                String phrase = fold(m.group(2)).trim();
                if (!phrase.isEmpty()) (m.group(1).isEmpty() ? words : excluded).add(phrase);
                continue;
            }
            String raw = m.group(3);
            if (raw.length() > 1 && raw.startsWith("-")) {
                excluded.add(fold(raw.substring(1)));
                continue;
            }
            String w = fold(raw);
            Site site = site(w);
            Since s = since(w);
            if (site != null) sites.add(site);
            else if (s != null) since = s;
            else if (w.equals("borrados") || w.equals("borrado") || w.equals("missing")) missing = true;
            else if (!w.equals("-")) words.add(w);
        }
        return new Parsed(sites, since, missing, words, excluded);
    }

    static boolean matches(Parsed p, Job j, long now, ZoneId zone) {
        if (!p.sites().isEmpty() && !p.sites().contains(j.link.site())) return false;
        if (p.missing() && !j.missing) return false;
        if (p.since() != Since.ALL) {
            long[] range = range(p.since(), now, zone);
            if (j.createdAt < range[0] || j.createdAt >= range[1]) return false;
        }
        if (p.words().isEmpty() && p.excluded().isEmpty()) return true;
        String hay = haystack(j);
        for (String w : p.words()) if (!hay.contains(w)) return false;
        for (String w : p.excluded()) if (hay.contains(w)) return false;
        return true;
    }

    /** [from, to) in epoch ms. */
    static long[] range(Since s, long now, ZoneId zone) {
        long startOfToday = LocalDate.ofInstant(java.time.Instant.ofEpochMilli(now), zone).atStartOfDay(zone)
                .toInstant().toEpochMilli();
        long day = 24L * 3600 * 1000;
        return switch (s) {
            case ALL -> new long[]{Long.MIN_VALUE, Long.MAX_VALUE};
            case TODAY -> new long[]{startOfToday, Long.MAX_VALUE};
            case YESTERDAY -> new long[]{LocalDate.ofInstant(java.time.Instant.ofEpochMilli(now), zone).minusDays(1)
                    .atStartOfDay(zone).toInstant().toEpochMilli(), startOfToday};
            case WEEK -> new long[]{now - 7 * day, Long.MAX_VALUE};
            case MONTH -> new long[]{now - 30 * day, Long.MAX_VALUE};
            case YEAR -> new long[]{now - 365 * day, Long.MAX_VALUE};
        };
    }

    private static String haystack(Job j) {
        StringBuilder sb = new StringBuilder();
        sb.append(j.title).append(' ').append(j.link.url()).append(' ').append(j.link.key()).append(' ')
                .append(j.page).append(' ').append(j.message).append(' ').append(Lang.t(j.message)).append(' ')
                .append(j.link.site().label()).append(' ').append(SiteNames.folderName(j.link.site()));
        for (String f : j.files) {
            int slash = Math.max(f.lastIndexOf('/'), f.lastIndexOf('\\'));
            sb.append(' ').append(f.substring(slash + 1));
        }
        return fold(sb.toString());
    }

    static Site site(String folded) {
        for (Site s : Site.named()) {
            if (folded.equals(fold(s.name())) || folded.equals(compact(s.label()))
                    || folded.equals(compact(SiteNames.folderName(s)))) {
                return s;
            }
        }
        if (folded.equals("twitter")) return Site.X;
        return null;
    }

    private static Since since(String w) {
        return switch (w) {
            case "hoy", "today" -> Since.TODAY;
            case "ayer", "yesterday" -> Since.YESTERDAY;
            case "semana", "week" -> Since.WEEK;
            case "mes", "month" -> Since.MONTH;
            case "ano", "year" -> Since.YEAR; // "año" folded
            default -> null;
        };
    }

    /** Lower case without accents: "Canción" matches "cancion". */
    static String fold(String s) {
        return Normalizer.normalize(s, Normalizer.Form.NFD).replaceAll("\\p{M}+", "").toLowerCase(Locale.ROOT);
    }

    private static String compact(String s) {
        return fold(s).replaceAll("[\\s.]+", "");
    }

    /** "YouTube o TikTok · hoy · borrados · «pan» · sin «gato» — 3 de 120", in the current language. */
    static String summary(Parsed p, int shown, int total) {
        List<String> parts = new ArrayList<>();
        if (!p.sites().isEmpty()) {
            List<String> names = new ArrayList<>();
            for (Site s : p.sites()) names.add(Lang.t(SiteNames.folderName(s)));
            parts.add(String.join(Lang.t(" o "), names));
        }
        switch (p.since()) {
            case TODAY -> parts.add(Lang.t("hoy"));
            case YESTERDAY -> parts.add(Lang.t("ayer"));
            case WEEK -> parts.add(Lang.t("últimos 7 días"));
            case MONTH -> parts.add(Lang.t("últimos 30 días"));
            case YEAR -> parts.add(Lang.t("último año"));
            default -> {
            }
        }
        if (p.missing()) parts.add(Lang.t("video borrado"));
        for (String w : p.words()) parts.add("«" + w + "»");
        for (String w : p.excluded()) parts.add(Lang.f("sin «%s»", w));
        return String.join(" · ", parts) + " — " + Lang.f("%d de %d", shown, total);
    }
}
