import java.nio.file.Path;
import java.util.List;
import java.util.function.Consumer;
import java.util.function.Predicate;

/**
 * What the downloads window and the Ajustes dialog need from the app. InstaTray implements it; the windows'
 * --preview mode uses a stub so they can be rendered without a running app.
 */
interface WindowHost {

    /** What is downloading now followed by what waits, in order. */
    List<Job> queueSnapshot();

    List<Job> finishedSnapshot();

    /** Downloads every link in text (like the clipboard, re-downloads allowed); runs onNothingFound on the EDT. */
    void submit(String text, Runnable onNothingFound);

    /** The queue is on hold while the download tools are being installed or replaced. */
    boolean toolsBusy();

    /** Links the clipboard watcher did not download, or null. */
    JobView.Notice notice();

    /** Downloads the links of the notice and clears it. */
    void acceptNotice();

    void dismissNotice();

    /** delta -1 = up, +1 = down, Integer.MIN_VALUE = to the top. */
    void move(Job job, int delta);

    void cancel(Job job);

    /** Cancels the download in progress and takes the waiting ones out of the list. */
    void cancelAll();

    void retry(Job job);

    /** Takes a waiting or finished job out of the list; the download in progress is never removed. */
    void remove(Job job);

    void removeFinished(Predicate<Job> which);

    boolean isPaused();

    void setPaused(boolean on);

    boolean isWatching();

    void setWatching(boolean on);

    /** "Documentos/Videos" (+ "/<red social>" with subfolders). */
    String videosFolderLabel();

    void openVideosFolder();

    void revealInFinder(Path file);

    void openUrl(String url);

    void copyToClipboardSilently(String text);

    boolean subfolders();

    void setSubfolders(boolean on);

    boolean embeds();

    void setEmbeds(boolean on);

    /** Descarga rápida: the pieces of a fragmented video (Twitch, Kick…) download in parallel. */
    boolean fast();

    void setFast(boolean on);

    boolean notifications();

    void setNotifications(boolean on);

    int maxRetries();

    void setMaxRetries(int n);

    int retryDelaySec();

    void setRetryDelaySec(int sec);

    /** Ajustes → Calidad: the cap every site uses unless it has its own. */
    instatray.core.Quality quality();

    void setQuality(instatray.core.Quality q);

    /** The sites a quality applies to (yt-dlp's; gallery-dl takes the original file). */
    List<instatray.core.Site> qualitySites();

    /** The site's own cap, null when it follows the general one. */
    instatray.core.Quality siteQuality(instatray.core.Site site);

    /** q null: back to the general one. */
    void setSiteQuality(instatray.core.Site site, instatray.core.Quality q);

    /**
     * What the Acciones window shows of a download. file: its first file (null when it has none); exists: still at
     * that path; fileHeight: the file's video height (0 unknown); setting: the cap Ajustes gives its site now
     * (ownSetting: the site has its own, else the general one); plannedHeight: what a download today would get, -1
     * while still asking the site, 0 unknown; original: gallery-dl site (always the original file, no quality).
     */
    record Inspection(Path file, boolean exists, int fileHeight, instatray.core.Quality setting, boolean ownSetting,
                      int plannedHeight, boolean original) {
        /**
         * Downloading again would give another quality: compared with what the site offers today when known,
         * otherwise only a file above the cap counts (whether the site has more than the file is unknown).
         */
        boolean differs() {
            if (original || fileHeight <= 0) return false;
            if (plannedHeight > 0) return plannedHeight != fileHeight;
            return setting.height() > 0 && fileHeight > setting.height();
        }

        /** Both conditions for "Borrar y volver a bajar": the file is there and its quality differs. */
        boolean canRedownload() {
            return exists && differs();
        }
    }

    /**
     * Reads the download's file and qualities off the EDT. onEdt runs twice: first with plannedHeight -1 (the file
     * is known), then with the site's answer.
     */
    void inspect(Job job, Consumer<Inspection> onEdt);

    /** Re-checks off the EDT whether finished downloads' files are still there (Job.missing, Job.bytes). */
    void checkFiles();

    /**
     * Deletes the download's files for good (not to the Trash), and the "Ver" link to them, so the space is freed.
     * The row stays in the list, shown as gone (Reintentar downloads it again).
     */
    void deleteFiles(Job job);

    /**
     * Ajustes → Limpiar residuos. files: leftovers of downloads that are not running (partial files, fragments,
     * temporary cookie copies, "Ver" links); bytes: the space deleting them frees; folderUnreadable: the videos folder was not searched (a general folder, or macOS did not let
     * the app list the videos folder, so its partial files were not looked for.
     */
    record Residue(List<Path> files, long bytes, boolean folderUnreadable) {
    }

    /** Looks for leftovers off the EDT. */
    void findResidue(Consumer<Residue> onEdt);

    /** Deletes them for good (still leftovers by then; never the running download's) and says what was freed. */
    void deleteResidue(Residue residue, Consumer<String> onEdt);

    /** Deletes the download's files and downloads the link again with the current settings (quality included). */
    void redownload(Job job);

    /** The site's name as a Spanish Lang key (catch-alls are translated where shown). */
    String siteName(instatray.core.Site site);

    void chooseVideosDir(java.awt.Window owner);

    /** Cookie files found in Downloads, computed off the EDT (it may trigger the privacy prompt). */
    void cookiesSummary(Consumer<String> onEdt);

    /**
     * One site's cookies in Ajustes → Cookies. name: the site as shown; file: the cookie file in use (null when
     * none); chosen: the user picked it (otherwise it was found in Downloads); on: its links are downloaded.
     */
    record CookieRow(instatray.core.Site site, String name, Path file, boolean chosen, boolean on) {
    }

    /** Off: the clipboard watcher ignores the site's links (with or without cookies); the window field still works. */
    void setSiteOn(instatray.core.Site site, boolean on);

    /** Every site with its cookie file, computed off the EDT like cookiesSummary. */
    void cookieRows(Consumer<List<CookieRow>> onEdt);

    /** Asks for the site's cookie file and remembers it; that file is used instead of the one in Downloads. */
    void chooseCookieFile(java.awt.Window owner, instatray.core.Site site);

    /** Forgets the chosen file: the site goes back to the cookies found in Downloads. */
    void clearCookieFile(instatray.core.Site site);

    /** Whether the system opens InstaTray at login and from which copy (Autostart), read off the EDT. */
    void autostart(Consumer<Autostart.Status> onEdt);

    /** On: this copy opens at login and entries of other copies are removed. Off: none does. Then the new status. */
    void setAutostart(boolean on, Consumer<Autostart.Status> onEdt);

    /** Download tools not found (yt-dlp, gallery-dl, ffmpeg, deno), empty when all are there. */
    List<String> missingTools();

    /**
     * Installs what is missing and upgrades all the tools with Homebrew (or opens the Homebrew installer in Terminal
     * when there is no Homebrew); on Windows with winget and the app's own Python venv. Runs in the background; progress and done run on the EDT.
     */
    void installTools(Consumer<String> progress, Runnable done);

    Theme.Mode appearance();

    /** Saves the choice and applies it (Theme.setMode). */
    void setAppearance(Theme.Mode mode);

    Lang.Choice language();

    /** Saves the choice and applies it (Lang.set): every window and the tray menu relabel themselves. */
    void setLanguage(Lang.Choice choice);

    boolean detailsOpen();

    void setDetailsOpen(boolean open);
}
