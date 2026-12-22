import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.nio.file.attribute.FileTime;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Set;
import java.util.TreeSet;
import java.util.stream.Stream;

/**
 * "Limpiar residuos" must delete exactly the leftovers and nothing else (user: "prueba bien que borra lo que debe y
 * nada extra"). Each scenario builds a fake home with traps, snapshots every path under it (links not followed),
 * runs find + delete, and compares what disappeared with the expected set, path by path.
 */
public class ResidueTest {
    static final long NOW = System.currentTimeMillis();
    static final long OLD = NOW - 60 * 60_000; // an hour ago: older than RECENT_MS
    static final Set<String> SITE_FOLDERS = Set.of("Instagram", "YouTube", "Otros sitios");
    /** False once tree() finds it cannot create symbolic links here: their traps are then left out. */
    static boolean symlinks = true;

    public static void main(String[] args) throws Exception {
        idle();
        whileDownloading();
        generalFoldersNeverSearched();
        deleteRefusesWhatFindWouldNot();
        spaceCounted();
        T.done();
    }

    /** Nothing running: every kind of leftover goes, every trap stays. */
    static void idle() throws Exception {
        Path root = tree();
        Path home = root.resolve("home"), videos = home.resolve("Documents/Videos");
        Set<String> before = snapshot(root);
        Residues.Context c = context(root, false, 0, List.of());
        Residues.Found f = Residues.find(c);
        Residues.delete(f.files(), c, s -> { });
        Set<String> gone = minus(before, snapshot(root));
        Set<String> expected = rel(root,
                videos.resolve("half.mp4.part"), videos.resolve("half.mp4.ytdl"), videos.resolve("half.mp4.part.ytdl"),
                videos.resolve("v.mp4.part-Frag3"), videos.resolve("v.mp4.part-Frag4.part"),
                videos.resolve("fix.temp.mp4"), videos.resolve("Instagram/ig.mp4.part"),
                videos.resolve("Otros sitios/o.mp4.ytdl"),
                root.resolve("tmp/instatray-cookies-123.txt"),
                home.resolve("Movies/.InstaTray-play/done.mp4"), home.resolve("Movies/.InstaTray-play/orphan.mp4"));
        T.eq("idleDeletesExactlyLeftovers", expected, gone);
        T.check("idleNotSkipped", !f.videosSkipped(), "");
        // the traps, one by one, so a failure names what was wrongly deleted
        for (String keep : new String[]{"home/Documents/Videos/done.mp4", "home/Documents/Videos/done [abc].mp4",
                "home/Documents/Videos/inter.f137.mp4", "home/Documents/Videos/party.mp4",
                "home/Documents/Videos/a.part.mp4", "home/Documents/Videos/temp.mp4",
                "home/Documents/Videos/notes.ytdl.txt", "home/Documents/Videos/dir.part",
                "home/Documents/Videos/dir.part/inside.mp4", "home/Documents/Videos/link.part",
                "home/Documents/Videos/linkdir", "home/Documents/Videos/Instagram/ig.mp4",
                "home/Documents/Videos/Instagram/deep/x.part", "home/Documents/Videos/Random/other.part",
                "home/Documents/Videos/.hidden.part.mp4", "outside/important.part", "outside/x.part",
                "home/Downloads/firefox.zip.part", "tmp/instatray-cookies-test9", "tmp/instatray-cookies-test9/c.txt",
                "tmp/x.com_cookies.txt", "tmp/other-app.part", "tmp/instatray-cookies-1.txt.bak"}) {
            if (!symlinks && keep.contains("/link")) continue; // the link traps could not be set up
            T.check("idleKeeps " + keep, Files.exists(root.resolve(keep), LinkOption.NOFOLLOW_LINKS), "deleted");
        }
        T.check("symlinkTargetUntouched", Files.exists(root.resolve("outside/important.part")), "");
        deleteTree(root);
    }

    /** A download running: its files, recent leftovers and its cookie copy stay; old leftovers go. */
    static void whileDownloading() throws Exception {
        Path root = tree();
        Path videos = root.resolve("home/Documents/Videos");
        Path run = videos.resolve("run [x].mp4");
        Files.writeString(Path.of(run + ".part"), "x");
        Files.writeString(Path.of(run + ".ytdl"), "x");
        Files.writeString(Path.of(run + ".part-Frag1"), "x");
        Files.writeString(Path.of(run + ".part-Frag2.part"), "x");
        for (Path p : List.of(Path.of(run + ".part"), Path.of(run + ".ytdl"), Path.of(run + ".part-Frag1"),
                Path.of(run + ".part-Frag2.part"))) {
            age(p, OLD); // old, but the running download's: must stay anyway
        }
        Files.writeString(videos.resolve("starting.mp4.part"), "x"); // just written by a download starting
        Path newCookies = root.resolve("tmp/instatray-cookies-999.txt");
        Files.writeString(newCookies, "secret");
        age(newCookies, NOW); // the running download's own copy
        Set<String> before = snapshot(root);
        Residues.Context c = context(root, true, NOW - 5 * 60_000, List.of(run.toString()));
        Residues.delete(Residues.find(c).files(), c, s -> { });
        Set<String> gone = minus(before, snapshot(root));
        T.check("runningKeepsItsFiles", Files.exists(Path.of(run + ".part")) && Files.exists(Path.of(run + ".ytdl"))
                && Files.exists(Path.of(run + ".part-Frag1")) && Files.exists(Path.of(run + ".part-Frag2.part")), gone.toString());
        T.check("runningKeepsRecent", Files.exists(videos.resolve("starting.mp4.part")), "");
        T.check("runningKeepsItsCookieCopy", Files.exists(newCookies), "");
        T.check("runningDeletesOldCookieCopy", !Files.exists(root.resolve("tmp/instatray-cookies-123.txt")), "");
        T.check("runningDeletesOldLeftover", !Files.exists(videos.resolve("half.mp4.part")), "");
        T.check("runningNothingElse", gone.stream().allMatch(p -> p.contains("half.mp4") || p.contains("v.mp4.part-Frag")
                || p.contains("fix.temp") || p.contains("ig.mp4.part") || p.contains("o.mp4.ytdl")
                || p.contains("instatray-cookies-123") || p.contains(".InstaTray-play/")), gone.toString());
        deleteTree(root);
    }

    /** Home, Downloads, Desktop, Documents, Movies, a root: other apps' ".part" files live there. Never searched. */
    static void generalFoldersNeverSearched() throws Exception {
        Path root = tree();
        Path home = root.resolve("home");
        Files.writeString(home.resolve("Documents/report.docx.part"), "x");
        Files.writeString(home.resolve("Desktop/a.part"), "x");
        Files.writeString(home.resolve("b.part"), "x");
        for (Path videos : List.of(home, home.resolve("Downloads"), home.resolve("Desktop"), home.resolve("Documents"),
                home.resolve("Movies"), root, Path.of("/"))) {
            Residues.Context c = new Residues.Context(videos, home, SITE_FOLDERS, root.resolve("tmp"),
                    home.resolve("Movies/.InstaTray-play"), false, 0, List.of(), NOW);
            Residues.Found f = Residues.find(c);
            T.check("generalSkipped " + videos,
                    f.videosSkipped() && f.files().stream().noneMatch(p -> p.toString().endsWith(".part")
                            || p.toString().endsWith(".ytdl")), f.files().toString());
        }
        Set<String> before = snapshot(root);
        Residues.Context c = new Residues.Context(home.resolve("Downloads"), home, SITE_FOLDERS, root.resolve("tmp"),
                home.resolve("Movies/.InstaTray-play"), false, 0, List.of(), NOW);
        Residues.delete(Residues.find(c).files(), c, s -> { });
        Set<String> gone = minus(before, snapshot(root));
        T.check("downloadsFolderPartsKept", Files.exists(home.resolve("Downloads/firefox.zip.part")), gone.toString());
        // even handed a list naming them (both checks, find's and delete's, must refuse)
        Residues.delete(List.of(home.resolve("Downloads/firefox.zip.part"), home.resolve("Desktop/a.part")), c, s -> { });
        T.check("generalPartsKeptByDelete", Files.exists(home.resolve("Downloads/firefox.zip.part"))
                && Files.exists(home.resolve("Desktop/a.part")), "");
        T.check("generalOnlyTmpAndPlay", gone.stream().allMatch(p -> p.startsWith("tmp/instatray-cookies-123")
                || p.contains(".InstaTray-play/")), gone.toString());
        deleteTree(root);
    }

    /** delete() checks every path again: a list with other files (or files changed since) deletes only leftovers. */
    static void deleteRefusesWhatFindWouldNot() throws Exception {
        Path root = tree();
        Path videos = root.resolve("home/Documents/Videos");
        Set<String> before = snapshot(root);
        Residues.Context c = context(root, false, 0, List.of());
        List<Path> tampered = new ArrayList<>(List.of(videos.resolve("done.mp4"), videos.resolve("dir.part"),
                videos.resolve("link.part"), root.resolve("outside/important.part"), videos.resolve("Random/other.part"),
                root.resolve("home/Downloads/firefox.zip.part"), videos.resolve("Instagram/deep/x.part"),
                root.resolve("tmp/x.com_cookies.txt"), videos.resolve("../Videos/half.mp4.part"),
                videos.resolve("missing.part")));
        long[] done = Residues.delete(tampered, c, s -> { });
        Set<String> gone = minus(before, snapshot(root));
        T.eq("tamperedOnlyTheLeftover", rel(root, videos.resolve("half.mp4.part")), gone);
        T.eq("tamperedCount", 1L, done[0]);
        // a leftover that became the running download's between find and delete stays
        Residues.Found f = Residues.find(c);
        Residues.Context nowRunning = context(root, true, NOW, List.of(videos.resolve("v.mp4").toString()));
        Residues.delete(f.files(), nowRunning, s -> { });
        T.check("becameBusyKept", Files.exists(videos.resolve("v.mp4.part-Frag3")), "");
        deleteTree(root);
    }

    /** The space shown: sizes of the leftovers; a "Ver" link to a video still there frees nothing. */
    static void spaceCounted() throws Exception {
        Path root = tree();
        Residues.Found f = Residues.find(context(root, false, 0, List.of()));
        long expected = 0;
        for (Path p : f.files()) {
            // the "Ver" link of a video still there frees nothing, where links can be told apart (not Windows)
            if (!Residues.HAS_LINK_COUNT || !p.getFileName().toString().equals("done.mp4")) expected += Files.size(p);
        }
        T.eq("spaceSkipsHardLink", expected, f.bytes());
        T.check("spaceCountsSomething", f.bytes() > 0, "every leftover counted as 0 bytes");
        if (Residues.HAS_LINK_COUNT) {
            T.eq("hardLinkFreesNothing", 0L, Residues.freedBy(root.resolve("home/Movies/.InstaTray-play/done.mp4")));
        } else {
            System.out.println("SKIP hardLinkFreesNothing: this system does not say how many names a file has");
        }
        T.eq("orphanLinkFreesItsSize", 6L, Residues.freedBy(root.resolve("home/Movies/.InstaTray-play/orphan.mp4")));
        deleteTree(root);
    }

    // ---------------------------------------------------------------- the fake home

    /**
     * root/home/Documents/Videos with leftovers and look-alikes, site subfolders, a deeper and a foreign subfolder,
     * symbolic links (file and folder) pointing outside, root/tmp with cookie copies and others, the "Ver" folder.
     */
    static Path tree() throws IOException {
        Path root = Files.createTempDirectory("instatray-residue-test").toRealPath();
        Runtime.getRuntime().addShutdownHook(new Thread(() -> deleteTree(root)));
        Path home = root.resolve("home"), videos = Files.createDirectories(home.resolve("Documents/Videos"));
        Files.createDirectories(home.resolve("Downloads"));
        Files.createDirectories(home.resolve("Desktop"));
        Path outside = Files.createDirectories(root.resolve("outside"));
        Path tmp = Files.createDirectories(root.resolve("tmp"));
        Path play = Files.createDirectories(home.resolve("Movies/.InstaTray-play"));
        for (String leftover : new String[]{"half.mp4.part", "half.mp4.ytdl", "half.mp4.part.ytdl", "v.mp4.part-Frag3",
                "v.mp4.part-Frag4.part", "fix.temp.mp4"}) {
            write(videos.resolve(leftover));
        }
        for (String keep : new String[]{"done.mp4", "done [abc].mp4", "inter.f137.mp4", "party.mp4", "a.part.mp4",
                "temp.mp4", "notes.ytdl.txt", ".hidden.part.mp4"}) {
            write(videos.resolve(keep));
        }
        Files.createDirectories(videos.resolve("dir.part"));
        write(videos.resolve("dir.part/inside.mp4"));
        write(outside.resolve("important.part"));
        write(outside.resolve("x.part"));
        try {
            Files.createSymbolicLink(videos.resolve("link.part"), outside.resolve("important.part"));
            Files.createSymbolicLink(videos.resolve("linkdir"), outside);
        } catch (IOException | UnsupportedOperationException e) {
            // Windows without the privilege to create symbolic links (no developer mode, not administrator)
            if (symlinks) System.out.println("SKIP symbolic-link traps: this system does not let the test create links");
            symlinks = false;
        }
        Files.createDirectories(videos.resolve("Instagram/deep"));
        write(videos.resolve("Instagram/ig.mp4.part"));
        write(videos.resolve("Instagram/ig.mp4"));
        write(videos.resolve("Instagram/deep/x.part"));
        Files.createDirectories(videos.resolve("Otros sitios"));
        write(videos.resolve("Otros sitios/o.mp4.ytdl"));
        Files.createDirectories(videos.resolve("Random"));
        write(videos.resolve("Random/other.part"));
        write(home.resolve("Downloads/firefox.zip.part"));
        write(tmp.resolve("instatray-cookies-123.txt"));
        Files.createDirectories(tmp.resolve("instatray-cookies-test9"));
        write(tmp.resolve("instatray-cookies-test9/c.txt"));
        write(tmp.resolve("x.com_cookies.txt"));
        write(tmp.resolve("other-app.part"));
        write(tmp.resolve("instatray-cookies-1.txt.bak"));
        Files.createLink(play.resolve("done.mp4"), videos.resolve("done.mp4")); // "Ver" link, video still there
        write(play.resolve("orphan.mp4")); // a link whose video was deleted elsewhere
        return root;
    }

    /** Six bytes, an hour old (older than RECENT_MS). */
    static void write(Path p) throws IOException {
        Files.writeString(p, "123456");
        age(p, OLD);
    }

    static void age(Path p, long millis) throws IOException {
        Files.setLastModifiedTime(p, FileTime.fromMillis(millis));
    }

    static Residues.Context context(Path root, boolean running, long since, List<String> busy) {
        Path home = root.resolve("home");
        return new Residues.Context(home.resolve("Documents/Videos"), home, SITE_FOLDERS, root.resolve("tmp"),
                home.resolve("Movies/.InstaTray-play"), running, since, busy, NOW);
    }

    /** Every path under root, relative, symbolic links not followed. */
    static Set<String> snapshot(Path root) throws IOException {
        try (Stream<Path> s = Files.walk(root)) {
            Set<String> all = new TreeSet<>();
            s.forEach(p -> all.add(name(root, p)));
            return all;
        }
    }

    static Set<String> minus(Set<String> a, Set<String> b) {
        Set<String> r = new TreeSet<>(a);
        r.removeAll(b);
        return r;
    }

    static Set<String> rel(Path root, Path... paths) {
        Set<String> r = new TreeSet<>();
        for (Path p : paths) r.add(name(root, p));
        return r;
    }

    /** A path under root as the checks write it: with "/" on every system. */
    static String name(Path root, Path p) {
        return root.relativize(p).toString().replace('\\', '/');
    }

    static void deleteTree(Path root) {
        if (!Files.exists(root, LinkOption.NOFOLLOW_LINKS)) return;
        try (Stream<Path> s = Files.walk(root)) {
            s.sorted(Comparator.reverseOrder()).forEach(p -> p.toFile().delete());
        } catch (IOException ignored) {
        }
    }
}
