import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Set;
import java.util.stream.Stream;
import instatray.core.Fetch;

/**
 * Which files "Limpiar residuos" may delete, and deleting them. Pure: the folders, the running download and the
 * time come in a {@link Context}, so ResidueTest checks it on a fake tree. The rule is narrow on purpose (user: "que
 * borra lo que debe y nada extra"):
 * <ul>
 * <li>only regular files, never through a symbolic link, never a folder;</li>
 * <li>in the videos folder itself and in the app's own per-site subfolders (not any subfolder, not deeper), only the
 * names the tools leave while working ({@link Fetch#isLeftover}); and not at all when the videos folder is a general
 * one (home, Downloads, Desktop, Documents, a filesystem root), where other apps keep their own ".part" files;</li>
 * <li>in the temporary folder, only the app's cookie copies ({@link Fetch#isCookieCopy});</li>
 * <li>in the hidden "Ver" folder, its links;</li>
 * <li>while a download runs: none of its files, no leftover written in the last {@link #RECENT_MS}, no cookie copy
 * newer than its start.</li>
 * </ul>
 */
final class Residues {
    /** A leftover this recent may belong to a download that is starting: it stays while one runs. */
    static final long RECENT_MS = 10 * 60_000;

    /**
     * videosDir/home: as configured; siteFolders: names of the per-site subfolders the app creates; running: a download
     * is in progress, started at runningSince (epoch ms), writing busy (the paths it announced); now: epoch ms.
     */
    record Context(Path videosDir, Path home, Set<String> siteFolders, Path tmpDir, Path playDir, boolean running,
                   long runningSince, List<String> busy, long now) {
        Context {
            videosDir = videosDir.toAbsolutePath().normalize();
            home = home.toAbsolutePath().normalize();
            tmpDir = tmpDir.toAbsolutePath().normalize();
            playDir = playDir.toAbsolutePath().normalize();
        }

        /** The videos folder may be searched: not a general folder other apps write into too. */
        boolean videosDirSearchable() {
            if (videosDir.getParent() == null || videosDir.equals(home) || home.startsWith(videosDir)) return false;
            for (String general : new String[]{"Downloads", "Desktop", "Documents", "Movies", "Library"}) {
                if (videosDir.equals(home.resolve(general))) return false;
            }
            return true;
        }
    }

    /** Found files, the space deleting them frees, and whether the videos folder was left out or unreadable. */
    record Found(List<Path> files, long bytes, boolean videosSkipped) {
    }

    private Residues() {
    }

    static Found find(Context c) {
        List<Path> found = new ArrayList<>();
        boolean skipped = !c.videosDirSearchable();
        if (!skipped) {
            List<Path> dirs = new ArrayList<>(List.of(c.videosDir()));
            for (String site : c.siteFolders()) dirs.add(c.videosDir().resolve(site));
            for (Path dir : dirs) {
                if (!Files.isDirectory(dir, LinkOption.NOFOLLOW_LINKS)) continue;
                try {
                    addFrom(dir, c, found);
                } catch (IOException | UncheckedIOException | SecurityException e) {
                    skipped = true; // macOS may refuse to list ~/Documents to this app
                }
            }
        }
        for (Path dir : List.of(c.tmpDir(), c.playDir())) {
            if (!Files.isDirectory(dir, LinkOption.NOFOLLOW_LINKS)) continue;
            try {
                addFrom(dir, c, found);
            } catch (IOException | UncheckedIOException | SecurityException ignored) {
                // nothing found there
            }
        }
        long bytes = 0;
        for (Path p : found) bytes += freedBy(p);
        return new Found(List.copyOf(found), bytes, skipped);
    }

    private static void addFrom(Path dir, Context c, List<Path> found) throws IOException {
        try (Stream<Path> s = Files.list(dir)) {
            s.map(p -> p.toAbsolutePath().normalize()).filter(p -> isResidue(p, c)).forEach(found::add);
        }
    }

    /** Whether this exact path is a leftover that may be deleted now. */
    static boolean isResidue(Path path, Context c) {
        Path p = path.toAbsolutePath().normalize();
        if (!Files.isRegularFile(p, LinkOption.NOFOLLOW_LINKS)) return false; // no folders, no symbolic links
        Path parent = p.getParent();
        String name = p.getFileName().toString();
        if (parent == null) return false;
        if (parent.equals(c.playDir())) return true; // "Ver" links: the hidden folder is the app's own
        if (parent.equals(c.tmpDir())) {
            return Fetch.isCookieCopy(name) && (!c.running() || modified(p) < c.runningSince());
        }
        if (!c.videosDirSearchable() || !Fetch.isLeftover(name)) return false;
        boolean inVideos = parent.equals(c.videosDir())
                || parent.getParent() != null && parent.getParent().equals(c.videosDir())
                && c.siteFolders().contains(parent.getFileName().toString());
        if (!inVideos) return false;
        if (!c.running()) return true;
        for (String d : c.busy()) if (p.toString().startsWith(d)) return false;
        return c.now() - modified(p) > RECENT_MS;
    }

    /** Deletes those still leftovers by now (a list from find; anything else is refused). Returns {count, bytes}. */
    static long[] delete(List<Path> files, Context c, java.util.function.Consumer<String> log) {
        long n = 0, freed = 0;
        for (Path p : files) {
            if (!isResidue(p, c)) {
                log.accept("Not a leftover (kept) " + p);
                continue;
            }
            long size = freedBy(p);
            try {
                if (Files.deleteIfExists(p)) {
                    n++;
                    freed += size;
                    log.accept("Deleted residue " + p);
                }
            } catch (IOException | RuntimeException e) {
                log.accept("ERROR deleting residue " + p + ": " + e);
            }
        }
        return new long[]{n, freed};
    }

    /**
     * Whether files say how many names they have ("unix:nlink"): macOS and Linux. Windows doesn't, and asking threw,
     * which counted every leftover as 0 bytes; there every file counts its size (the app makes no "Ver" links on
     * Windows anyway).
     */
    static final boolean HAS_LINK_COUNT = java.nio.file.FileSystems.getDefault().supportedFileAttributeViews().contains("unix");

    /** Space deleting the file frees: its size, nothing for a hard link whose video is still elsewhere. */
    static long freedBy(Path p) {
        try {
            if (HAS_LINK_COUNT) {
                Object links = Files.getAttribute(p, "unix:nlink", LinkOption.NOFOLLOW_LINKS);
                if (links instanceof Integer n && n > 1) return 0;
            }
            return Files.size(p);
        } catch (IOException | RuntimeException e) {
            return 0;
        }
    }

    private static long modified(Path p) {
        try {
            return Files.getLastModifiedTime(p, LinkOption.NOFOLLOW_LINKS).toMillis();
        } catch (IOException e) {
            return Long.MAX_VALUE; // unknown: treated as just written
        }
    }
}
