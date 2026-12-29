package instatray.core;

import java.io.IOException;
import java.nio.file.FileSystems;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.attribute.PosixFilePermissions;
import java.util.Comparator;
import java.util.Objects;
import java.util.stream.Stream;

/** Minimal assertions for the library's test mains (run by test.sh; no JUnit). */
final class Check {
    private static int failures = 0;

    private Check() {
    }

    /** A temporary folder deleted with everything in it when the test ends (tests used to leave them behind). */
    static Path tempDir(String prefix) throws IOException {
        Path dir = Files.createTempDirectory(prefix);
        Runtime.getRuntime().addShutdownHook(new Thread(() -> deleteTree(dir)));
        return dir;
    }

    static void deleteTree(Path dir) {
        try (Stream<Path> s = Files.walk(dir)) {
            s.sorted(Comparator.reverseOrder()).forEach(p -> {
                try {
                    Files.deleteIfExists(p);
                } catch (IOException ignored) {
                }
            });
        } catch (IOException ignored) {
        }
    }

    /**
     * Shell scripts can stand in for the tools and "#!" lines mean something: macOS and Linux, not Windows. The
     * tests that need it call {@link #skip} there instead of failing for the wrong reason.
     */
    static final boolean POSIX = FileSystems.getDefault().supportedFileAttributeViews().contains("posix");

    /** An executable shell script standing in for a tool ({@link #POSIX} systems only). */
    static Path script(Path dir, String name, String body) throws IOException {
        Path p = dir.resolve(name);
        Files.writeString(p, "#!/bin/sh\n" + body);
        Files.setPosixFilePermissions(p, PosixFilePermissions.fromString("rwx------"));
        return p;
    }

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
