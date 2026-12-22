package instatray.core;

import java.util.Objects;

/** Minimal assertions for the library's test mains (run by test.sh; no JUnit). */
final class Check {
    private static int failures = 0;

    private Check() {
    }

    /** A temporary folder deleted with everything in it when the test ends (tests used to leave them behind). */
    static java.nio.file.Path tempDir(String prefix) throws java.io.IOException {
        java.nio.file.Path dir = java.nio.file.Files.createTempDirectory(prefix);
        Runtime.getRuntime().addShutdownHook(new Thread(() -> deleteTree(dir)));
        return dir;
    }

    static void deleteTree(java.nio.file.Path dir) {
        try (java.util.stream.Stream<java.nio.file.Path> s = java.nio.file.Files.walk(dir)) {
            s.sorted(java.util.Comparator.reverseOrder()).forEach(p -> {
                try {
                    java.nio.file.Files.deleteIfExists(p);
                } catch (java.io.IOException ignored) {
                }
            });
        } catch (java.io.IOException ignored) {
        }
    }

    /**
     * Shell scripts can stand in for the tools and "#!" lines mean something: macOS and Linux, not Windows. The
     * tests that need it call {@link #skip} there instead of failing for the wrong reason.
     */
    static final boolean POSIX = java.nio.file.FileSystems.getDefault().supportedFileAttributeViews().contains("posix");

    /** A test that cannot run on this system: said out loud, never counted as passed or failed. */
    static void skip(String name, String why) {
        System.out.println("SKIP " + name + ": " + why);
    }

    static void that(String name, boolean ok, String detail) {
        if (ok) {
            System.out.println("PASS " + name);
        } else {
            failures++;
            System.out.println("FAIL " + name + ": " + detail);
        }
    }

    static void eq(String name, Object expected, Object actual) {
        that(name, Objects.equals(expected, actual), "expected <" + expected + "> got <" + actual + ">");
    }

    /** Call last in each test main. */
    static void done() {
        if (failures > 0) System.exit(1);
    }
}
