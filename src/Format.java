import java.nio.file.Path;
import java.util.Locale;

/** Small texts built from numbers, paths and tool output. */
final class Format {
    private Format() {
    }

    static String bytes(double bytes) {
        if (bytes >= 1024L * 1024 * 1024) return String.format(Locale.ROOT, "%.2f GB", bytes / (1024L * 1024 * 1024));
        if (bytes >= 1024 * 1024) return String.format(Locale.ROOT, "%.1f MB", bytes / (1024 * 1024));
        return String.format(Locale.ROOT, "%.0f KB", bytes / 1024);
    }

    static String shorten(String s, int max) {
        return s.length() <= max ? s : s.substring(0, max - 1) + "…";
    }

    /** "~/Documents/Videos" -> "Documentos/Videos" (Finder's name for Documents in the current language). */
    static String path(Path p) {
        Path home = Platform.HOME, docs = home.resolve("Documents");
        if (p.startsWith(docs)) return Lang.t("Documentos") + "/" + docs.relativize(p);
        if (p.startsWith(home)) return Platform.WINDOWS ? home.relativize(p).toString() : "~/" + home.relativize(p);
        return p.toString();
    }

    /** "Generic · hls-1080 · m3u8_native · 1920x1080 · 734003200 · https://…" → readable line for "Detalles". */
    static String found(String raw) {
        String[] f = raw.split(" · ", 6);
        if (f.length < 6) return Lang.f("Encontrado: %s", raw);
        String size = f[4].equals("NA") ? Lang.t("tamaño desconocido") : bytes(parseOr(f[4], 0));
        String how = f[2].startsWith("m3u8") ? Lang.t("HLS (fragmentos .ts/.m4s)")
                : f[2].startsWith("http_dash") || f[2].contains("dash") ? Lang.t("DASH (fragmentos)")
                : f[2].startsWith("http") ? Lang.t("archivo directo por HTTP") : f[2];
        return Lang.f("Encontrado por %s: formato %s, %s, %s, %s\n  origen: %s", f[0], f[1], how,
                f[3].equals("NA") ? Lang.t("resolución desconocida") : f[3], size, f[5]);
    }

    private static double parseOr(String s, double fallback) {
        try {
            return Double.parseDouble(s);
        } catch (NumberFormatException e) {
            return fallback;
        }
    }
}
