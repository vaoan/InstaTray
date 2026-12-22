package instatray.core;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;

/**
 * The cookie file a tool is given for one run: a temporary copy holding only the link's cookies, deleted when
 * closed. yt-dlp rewrites the cookie jar on exit, so the original stays intact, and a full-browser export never
 * leaks other sites' sessions.
 */
final class CookieCopy implements AutoCloseable {
    private final Path file;

    private CookieCopy(Path file) {
        this.file = file;
    }

    /** For the request's cookies; without any, a copy with no file. */
    static CookieCopy of(Fetch.Request r) throws IOException {
        if (r.cookies() == null) return new CookieCopy(null);
        Path copy = Files.createTempFile("instatray-cookies-", ".txt"); // owner-only on POSIX
        try {
            Cookies.writeDomain(r.cookies(), copy, Cookies.domainsFor(r.link()));
        } catch (IOException | RuntimeException e) {
            Files.deleteIfExists(copy);
            throw e;
        }
        return new CookieCopy(copy);
    }

    /** Null when the request has no cookies. */
    Path file() {
        return file;
    }

    @Override
    public void close() {
        if (file == null) return;
        try {
            Files.deleteIfExists(file);
        } catch (IOException ignored) {
        }
    }
}
