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

    /** "~/Documents/Videos" -> "Documentos/Videos" (Finder's name for Documents in the current language). */
    static String path(Path p) {
        Path home = Platform.HOME, docs = home.resolve("Documents");
        if (p.startsWith(docs)) return Lang.t("Documentos") + "/" + docs.relativize(p);
        if (p.startsWith(home)) return Platform.WINDOWS ? home.relativize(p).toString() : "~/" + home.relativize(p);
        return p.toString();
    }

}
