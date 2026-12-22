import instatray.core.Site;
import java.awt.Window;
import java.nio.file.Path;
import java.util.List;
import java.util.function.Consumer;

/**
 * What Ajustes needs beyond the preferences themselves (those are Prefs): things that look at the machine — cookie
 * files, leftovers, the login entry, the download tools. Everything slow answers on the EDT through a callback.
 */
interface SetupHost {

    /** Asks for the videos folder and remembers it. */
    void chooseVideosDir(Window owner);

    /** Cookie files found in Downloads, computed off the EDT (it may trigger the privacy prompt). */
    void cookiesSummary(Consumer<String> onEdt);

    /**
     * One site's cookies in Ajustes → Cookies. name: the site as shown; file: the cookie file in use (null when
     * none); chosen: the user picked it (otherwise it was found in Downloads); on: its links are downloaded.
     */
    record CookieRow(Site site, String name, Path file, boolean chosen, boolean on) {
    }

    /** Every site with its cookie file, computed off the EDT like cookiesSummary. */
    void cookieRows(Consumer<List<CookieRow>> onEdt);

    /** Asks for the site's cookie file and remembers it; that file is used instead of the one in Downloads. */
    void chooseCookieFile(Window owner, Site site);

    /**
     * Ajustes → Limpiar residuos. files: leftovers of downloads that are not running (partial files, fragments,
     * temporary cookie copies, "Ver" links); bytes: the space deleting them frees; folderUnreadable: the videos
     * folder was not searched (a general folder, or macOS did not let the app list it), so its partial files were
     * not looked for.
     */
    record Residue(List<Path> files, long bytes, boolean folderUnreadable) {
    }

    /** Looks for leftovers off the EDT. */
    void findResidue(Consumer<Residue> onEdt);

    /** Deletes them for good (still leftovers by then; never the running download's) and says what was freed. */
    void deleteResidue(Residue residue, Consumer<String> onEdt);

    /** Whether the system opens InstaTray at login and from which copy (Autostart), read off the EDT. */
    void autostart(Consumer<Autostart.Status> onEdt);

    /** On: this copy opens at login and entries of other copies are removed. Off: none does. Then the new status. */
    void setAutostart(boolean on, Consumer<Autostart.Status> onEdt);

    /** Download tools not found (yt-dlp, gallery-dl, ffmpeg, deno), empty when all are there. */
    List<String> missingTools();

    /**
     * Installs what is missing and upgrades all the tools with Homebrew (installing Homebrew first when there is
     * none); on Windows with winget and the app's own Python venv. Runs in the background; progress and done run
     * on the EDT.
     */
    void installTools(Consumer<String> progress, Runnable done);
}
