import java.awt.Desktop;
import java.io.IOException;
import java.net.URI;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.concurrent.CompletableFuture;
import java.util.stream.Stream;

/** Opening things outside the app: a video in its player, a folder, a web page, a file shown in its folder. */
final class Opener {
    private Opener() {
    }

    /** Hidden folder of hard links for "Ver" (see playablePath); emptied on every use. */
    static final Path PLAY_DIR = Platform.HOME.resolve("Movies").resolve(".InstaTray-play");

    /** Shows the file selected in Finder / Explorer. */
    static void reveal(Path file) {
        Proc.start(Platform.revealCommand(Platform.WINDOWS, file.toString()));
    }

    /** A file path or a web address. On macOS a file goes through playablePath, off the calling thread. */
    static void open(String url) {
        if (Platform.WINDOWS) {
            openWithDesktop(url);
            return;
        }
        if (Platform.isAbsolutePath(url)) {
            CompletableFuture.runAsync(() -> runOpen(playablePath(Paths.get(url)).toString()));
            return;
        }
        runOpen(url);
    }

    /** A folder or a file, where it is. */
    static void openPath(Path p) {
        if (Platform.WINDOWS) {
            openWithDesktop(p.toString());
            return;
        }
        runOpen(p.toString());
    }

    /**
     * The path to hand the player. QuickTime is sandboxed: it may read ~/Movies on its own, but a file in ~/Documents
     * only with a permission its opener passes on, and this app can't (TCC), so QuickTime said the video "isn't
     * compatible" while a double-click in Finder played it (asking Finder via AppleScript was refused too). A hard
     * link in ~/Movies is the same file under a second name — no copy, no extra space — that QuickTime may read.
     * Files elsewhere, or when no link can be made (another disk), are opened where they are.
     */
    private static synchronized Path playablePath(Path file) {
        Path home = Platform.HOME;
        Path movies = home.resolve("Movies");
        if (Platform.WINDOWS || !file.startsWith(home.resolve("Documents")) && !file.startsWith(home.resolve("Desktop"))
                && !file.startsWith(home.resolve("Downloads"))) {
            return file;
        }
        try {
            Files.createDirectories(PLAY_DIR);
            try (Stream<Path> old = Files.list(PLAY_DIR)) {
                for (Path p : old.toList()) Files.deleteIfExists(p); // the videos themselves stay: these are links
            }
            Path link = PLAY_DIR.resolve(file.getFileName().toString());
            Files.createLink(link, file);
            return link;
        } catch (IOException | UnsupportedOperationException | SecurityException e) {
            Log.write("No link in " + movies + " for " + file + ": " + e);
            return file;
        }
    }

    private static void runOpen(String target) {
        Proc.start(Platform.openCommand(target));
    }

    /** Windows: a file or folder opens with its default app, anything else goes to the browser. */
    private static void openWithDesktop(String target) {
        try {
            if (Platform.isAbsolutePath(target)) Desktop.getDesktop().open(new java.io.File(target));
            else Desktop.getDesktop().browse(URI.create(target));
        } catch (Exception e) {
            Log.write("ERROR opening " + target + ": " + e);
        }
    }
}
