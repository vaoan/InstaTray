import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * The English tables (lang/en/*.tsv, "spanish<TAB>english") against every Spanish literal of the Rust sources and
 * .slint files: each literal has its line, each line is used, and both sides have the same %-placeholders. Run from
 * the repository root as a single source file (test.sh: {@code java test/LangTest.java}); exits 1 on a failure.
 * The window's lang_check.rs does the same for the window alone.
 */
public class LangTest {
    /** The back and shared: the Spanish literal given to t, lang::t/f/key, Message::new or a Ui's status. */
    static final Pattern RUST_CALL = Pattern.compile(
            "(?:(?<![\\w:])t|lang::(?:t|f|key)|Message::new|\\.status)\\(\\s*\"((?:[^\"\\\\]|\\\\.)*)\"");
    /** The window: t / lang::t/f/key / key / Message::new in .rs (as its lang_check.rs). */
    static final Pattern WINDOW_RUST_CALL = Pattern.compile(
            "(?:(?:^|[^\\w:])t|lang::(?:t|f|key)|Message::new|[^\\w:]key)\\(\\s*\"((?:[^\"\\\\]|\\\\.)*)\"");
    /** The window's .slint files: @tr("…"). */
    static final Pattern SLINT_CALL = Pattern.compile("@tr\\(\\s*\"((?:[^\"\\\\]|\\\\.)*)\"");
    static final Pattern PLACEHOLDER = Pattern.compile("%(?:\\d+\\$)?[-#+ 0,(]*\\d*(?:\\.\\d+)?[a-zA-Z%]");

    static int failures = 0;

    public static void main(String[] args) throws IOException {
        List<String> twice = new ArrayList<>();
        Map<String, String> en = table(Paths.get("lang", "en"), twice);
        check("tableLoaded", !en.isEmpty(), "no lines in lang/en/*.tsv");
        check("noDuplicateLines", twice.isEmpty(), "\n  " + String.join("\n  ", twice));

        Set<String> used = new HashSet<>();
        List<String> missing = new ArrayList<>();
        scan(Paths.get("back", "app", "src"), ".rs", RUST_CALL, en, used, missing);
        scan(Paths.get("back", "shared", "src"), ".rs", RUST_CALL, en, used, missing);
        scan(Paths.get("back", "window", "src"), ".rs", WINDOW_RUST_CALL, en, used, missing);
        scan(Paths.get("back", "window", "ui"), ".slint", SLINT_CALL, en, used, missing);
        check("everyTextTranslated", missing.isEmpty(), "\n  " + String.join("\n  ", missing));

        List<String> stale = en.keySet().stream().filter(k -> !used.contains(k)).sorted().toList();
        check("noUnusedTranslations", stale.isEmpty(), "\n  " + String.join("\n  ", stale));

        List<String> badFormat = new ArrayList<>();
        en.forEach((es, eng) -> {
            if (!placeholders(es).equals(placeholders(eng))) badFormat.add(es + " -> " + eng);
        });
        check("samePlaceholders", badFormat.isEmpty(), "\n  " + String.join("\n  ", badFormat));

        if (failures > 0) System.exit(1);
    }

    static void check(String name, boolean ok, String detail) {
        if (ok) {
            System.out.println("PASS " + name);
        } else {
            failures++;
            System.out.println("FAIL " + name + ": " + detail);
        }
    }

    /**
     * Spanish → English from every .tsv in dir, as lang.rs `parse` reads them: \n and \t escaped; # comments. A
     * Spanish text with a second line (in the same table or another) goes into twice: which line wins would depend on
     * the reader (the build scripts refuse it too, back/shared/lang_tables.rs).
     */
    static Map<String, String> table(Path dir, List<String> twice) throws IOException {
        Map<String, String> map = new HashMap<>();
        Map<String, String> from = new HashMap<>();
        for (Path p : files(dir, ".tsv", false)) {
            String name = p.getFileName().toString();
            for (String line : Files.readAllLines(p, StandardCharsets.UTF_8)) {
                if (line.isBlank() || line.startsWith("#")) continue;
                int tab = line.indexOf('\t');
                if (tab < 0) continue;
                String es = unescape(line.substring(0, tab));
                String first = from.putIfAbsent(es, name);
                if (first != null) twice.add(es + " (" + first + ", " + name + ")");
                map.put(es, unescape(line.substring(tab + 1)));
            }
        }
        return map;
    }

    /** Every literal `call` finds in the `ext` files under `dir` (up to #[cfg(test)]): used, or missing a line. */
    static void scan(Path dir, String ext, Pattern call, Map<String, String> en, Set<String> used, List<String> missing)
            throws IOException {
        for (Path p : files(dir, ext, true)) {
            String code = Files.readString(p, StandardCharsets.UTF_8);
            int tests = code.indexOf("#[cfg(test)]");
            Matcher m = call.matcher(tests < 0 ? code : code.substring(0, tests));
            while (m.find()) {
                String es = unescapeLiteral(m.group(1));
                used.add(es);
                if (!en.containsKey(es)) missing.add(p.getFileName() + ": " + es);
            }
        }
    }

    /** The `ext` files of dir (also in its subfolders when deep), sorted. */
    static List<Path> files(Path dir, String ext, boolean deep) throws IOException {
        try (var all = deep ? Files.walk(dir) : Files.list(dir)) {
            return all.filter(f -> f.toString().endsWith(ext)).sorted().toList();
        }
    }

    static List<String> placeholders(String s) {
        List<String> out = new ArrayList<>();
        Matcher m = PLACEHOLDER.matcher(s);
        while (m.find()) out.add(m.group());
        return out;
    }

    /** A table cell: \n and \t escaped (nothing else is), in one pass from left to right. */
    static String unescape(String s) {
        return unescape(s, false);
    }

    /** A Rust or Slint string literal's text: \n, \t, \" and \\ in one pass, so "\\n" stays a backslash and an n. */
    static String unescapeLiteral(String s) {
        return unescape(s, true);
    }

    static String unescape(String s, boolean literal) {
        StringBuilder out = new StringBuilder(s.length());
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            char next = i + 1 < s.length() ? s.charAt(i + 1) : 0;
            if (c == '\\' && (next == 'n' || next == 't' || literal && (next == '"' || next == '\\'))) {
                out.append(next == 'n' ? '\n' : next == 't' ? '\t' : next);
                i++;
            } else {
                out.append(c);
            }
        }
        return out.toString();
    }
}
