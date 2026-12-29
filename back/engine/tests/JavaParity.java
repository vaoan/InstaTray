package instatray.core;

import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;

/**
 * Regenerates java_parity.tsv from the Java library (see java_parity.rs): for each line's input (before "\t=\t")
 * prints the input and what the Java library answers. From the repository root:
 * <pre>
 * javac -d /tmp/jp core/src/instatray/core/*.java back/engine/tests/JavaParity.java
 * java -cp /tmp/jp instatray.core.JavaParity back/engine/tests/java_parity.tsv > /tmp/new.tsv
 * </pre>
 */
final class JavaParity {
    static String esc(String s) {
        if (s == null) return "<null>";
        StringBuilder b = new StringBuilder();
        for (char c : s.toCharArray()) {
            if (c < 0x20 || c > 0x7e || c == '\\' || c == '|') b.append(String.format("\\u%04x", (int) c));
            else b.append(c);
        }
        return b.toString();
    }
    static String list(List<String> l) {
        StringBuilder b = new StringBuilder("[");
        for (String s : l) b.append(esc(s)).append(';');
        return b.append("]").toString();
    }

    public static void main(String[] a) throws Exception {
        for (String full : Files.readAllLines(Path.of(a[0]))) {
            if (full.isEmpty()) continue;
            String line = full.split("\t=\t", 2)[0];
            String[] f = line.split("\t", -1);
            String mode = f[0];
            String x = new String(Base64.getDecoder().decode(f[1]), StandardCharsets.UTF_8);
            String y = f.length > 2 ? new String(Base64.getDecoder().decode(f[2]), StandardCharsets.UTF_8) : null;
            String out;
            try {
                out = switch (mode) {
                    case "text" -> {
                        List<String> links = new ArrayList<>();
                        for (Link l : Links.find(x)) links.add(l.site() + " " + l.key() + " " + l.url());
                        yield "find=" + list(links) + " other=" + list(Links.otherCandidates(x))
                            + " html=" + Links.looksLikeHtml(x)
                            + " host=" + esc(Links.host(x)) + " base=" + esc(Links.baseDomain(Links.host(x)))
                            + " left=" + Fetch.isLeftover(x) + " cc=" + Fetch.isCookieCopy(x)
                            + " up=" + esc(Fetch.uploadDate(x)) + " au=" + esc(Fetch.author(x))
                            + " abs=" + Fetch.isAbsolutePath(x);
                    }
                    case "key" -> {
                        String sk; try { sk = Links.shortKey(x); } catch (RuntimeException e) { sk = "<throws>"; }
                        yield "short=" + esc(sk) + " lib=" + esc(new Link(Site.OTHER, x, "u").libraryName());
                    }
                    case "page" -> {
                        Links.PageVideos pv = Links.pageVideos(x);
                        yield "media=" + list(pv.media()) + " players=" + list(pv.players())
                            + " page=" + esc(pv.page());
                    }
                    case "resolve" -> "r=" + esc(Links.resolveUrl(y, x));
                    case "best" -> "b=" + list(Links.bestQualities(Arrays.asList(x.split("\n", -1))));
                    case "num" -> {
                        double d = Double.parseDouble(x);
                        yield "speed=" + Progress.formatSpeed(d) + " eta=" + Progress.formatEta((long) d)
                            + " pct=" + Progress.percent(d / 1000);
                    }
                    case "prog" -> {
                        Progress p = new Progress();
                        StringBuilder b = new StringBuilder();
                        for (String l : x.split("\n", -1)) {
                            Progress.Update u = p.ytDlp(l);
                            if (u == null) {
                                p.onLine(l);
                                Progress.Update g = Progress.galleryDl(l);
                                b.append(g == null ? "-" : Progress.percent(g.fraction()) + "/" + g.speed());
                            } else b.append(Progress.percent(u.fraction()) + "/" + u.speed() + "/" + u.eta());
                            b.append(',');
                        }
                        yield esc(b.toString());
                    }
                    case "cookie" -> {
                        StringBuilder b = new StringBuilder();
                        for (Site s : Site.values()) if (s.matchesCookieFile(x)) b.append(s).append(',');
                        yield "sites=" + b + " in=" + Cookies.lineIn(x, "youtube.com", "x.com")
                            + " isLine=" + Cookies.isCookieLine(x);
                    }
                    case "site" -> {
                        Site s = Site.valueOf(x);
                        yield "engine=" + s.engine() + " label=" + esc(s.label()) + " template=" + esc(s.template())
                            + " domains=" + list(s.domains()) + " catchAll=" + s.isCatchAll()
                            + " named=" + Site.named().contains(s)
                            + " ownsHost=" + s.ownsHost("m." + (s.domains().isEmpty() ? "x" : s.domains().get(0)));
                    }
                    case "quality" -> {
                        Quality q = Quality.parse(x);
                        yield "q=" + q + " height=" + q.height() + " label=" + q.label()
                            + " format=" + esc(q.ytDlpFormat());
                    }
                    case "cmd" -> {
                        // y: "SITE QUALITY FRAGMENTS TAG(- = none) FFMPEG(0/1) COOKIES(0/1)"
                        String[] o = y.split(" ", -1);
                        Link l = new Link(Site.valueOf(o[0]), "k:1", x);
                        String tag = o[3].equals("-") ? null : o[3];
                        Fetch.Request r = new Fetch.Request(l, Path.of("out"), tag, null, null,
                                Quality.parse(o[1]), Integer.parseInt(o[2]));
                        String ff = o[4].equals("1") ? "bin/ffmpeg" : null;
                        Tools t = new Tools() {
                            public String ytDlp() { return "bin/yt-dlp"; }
                            public String galleryDl() { return "bin/gallery-dl"; }
                            public String ffmpeg() { return ff; }
                        };
                        Path c = o[5].equals("1") ? Path.of("c.txt") : null;
                        yield "dl=" + list(Fetch.command(r, t, c)) + " ph=" + list(Fetch.plannedHeightCommand(r, t, c))
                            + " de=" + list(Fetch.detailsCommand(r, t, c));
                    }
                    case "classify" -> {
                        // y: "SITE EXIT"; x: the output, its last line is the tail
                        String[] o = y.split(" ", -1);
                        String[] lines = x.split("\n", -1);
                        Fetch.Result r = Failure.classify(Site.valueOf(o[0]), Integer.parseInt(o[1]),
                                lines[lines.length - 1], x, "T");
                        yield "outcome=" + r.outcome() + " reason=" + esc(r.reason());
                    }
                    case "env" -> {
                        // x: "yt-dlp|gallery-dl|ffmpeg" paths, "-" = missing; the inherited PATH is left out
                        String[] o = x.split("\\|", -1);
                        Tools t = new Tools() {
                            public String ytDlp() { return o[0].equals("-") ? null : o[0]; }
                            public String galleryDl() { return o[1].equals("-") ? null : o[1]; }
                            public String ffmpeg() { return o[2].equals("-") ? null : o[2]; }
                        };
                        Map<String, String> env = t.environment();
                        String path = env.get("PATH");
                        String inherited = Objects.requireNonNullElse(System.getenv("PATH"), "");
                        if (!inherited.isEmpty() && path.endsWith(inherited)) {
                            path = path.substring(0, path.length() - inherited.length());
                        }
                        path = path.replace(System.getProperty("path.separator"), ";");
                        yield "dirs=" + esc(path) + " utf8=" + env.get("PYTHONUTF8")
                            + " io=" + env.get("PYTHONIOENCODING");
                    }
                    default -> "?";
                };
            } catch (RuntimeException e) {
                out = "<throws " + e.getClass().getSimpleName() + ">";
            }
            System.out.println(line + "\t=\t" + out);
        }
    }
}
