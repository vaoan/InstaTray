import instatray.core.Site;
import java.awt.EventQueue;
import java.awt.Window;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.concurrent.Executor;
import java.util.function.Consumer;
import java.util.function.Supplier;

/** Ajustes' look at the machine (SetupHost): each slow answer is worked out in the background and given on the EDT. */
final class Setup implements SetupHost {
    private final Prefs prefs;
    private final CookieFiles cookies;
    private final ToolSetup tools;
    private final DownloadQueue queue;
    private final Executor background;

    Setup(Prefs prefs, CookieFiles cookies, ToolSetup tools, DownloadQueue queue, Executor background) {
        this.prefs = prefs;
        this.cookies = cookies;
        this.tools = tools;
        this.queue = queue;
        this.background = background;
    }

    /** Works the answer out in the background and hands it over on the EDT. */
    private <T> void answer(Supplier<T> work, Consumer<T> onEdt) {
        background.execute(() -> {
            T result = work.get();
            EventQueue.invokeLater(() -> onEdt.accept(result));
        });
    }

    @Override
    public void chooseVideosDir(Window owner) {
        Path chosen = Pickers.folder(owner, Lang.t("Elige la carpeta para los videos"), prefs.videosDir());
        if (chosen != null) prefs.setVideosDir(chosen);
    }

    @Override
    public void cookiesSummary(Consumer<String> onEdt) {
        answer(cookies::summary, onEdt);
    }

    @Override
    public void cookieRows(Consumer<List<CookieRow>> onEdt) {
        answer(cookies::rows, onEdt);
    }

    @Override
    public void chooseCookieFile(Window owner, Site site) {
        Path current = cookies.chosen(site);
        Path picked = Pickers.file(owner, Lang.f("Elige el archivo de cookies de %s", SiteNames.display(site)),
                current != null ? current.getParent() : cookies.downloads(), "cookies (*.txt)", "txt");
        if (picked != null) prefs.setChosenCookies(site, picked);
    }

    @Override
    public void findResidue(Consumer<Residue> onEdt) {
        answer(() -> {
            Residues.Found f = Residues.find(residueContext());
            Log.write("Residue: " + f.files().size() + " files, " + Format.bytes(f.bytes())
                    + (f.videosSkipped() ? ", videos folder not searched" : ""));
            return new Residue(f.files(), f.bytes(), f.videosSkipped());
        }, onEdt);
    }

    @Override
    public void deleteResidue(Residue residue, Consumer<String> onEdt) {
        answer(() -> {
            // checked again file by file: one may have become the running download's since the search
            long[] done = Residues.delete(residue.files(), residueContext(), Log::write);
            return done[0] == 1 ? Lang.f("Se borró 1 archivo (%s).", Format.bytes(done[1]))
                    : Lang.f("Se borraron %d archivos (%s).", done[0], Format.bytes(done[1]));
        }, onEdt);
    }

    /** What Residues needs to know now: folders, the per-site subfolders, the running download and its files. */
    private Residues.Context residueContext() {
        Set<String> siteFolders = new HashSet<>();
        for (Site site : Site.values()) siteFolders.add(SiteNames.folderName(site));
        DownloadQueue.Running running = queue.running();
        return new Residues.Context(prefs.videosDir(), Platform.HOME, siteFolders, Paths.get(System.getProperty("java.io.tmpdir")),
                Opener.PLAY_DIR, running.active(), running.startedAt(), running.destinations(), System.currentTimeMillis());
    }

    @Override
    public void autostart(Consumer<Autostart.Status> onEdt) {
        answer(Autostart::current, onEdt);
    }

    @Override
    public void setAutostart(boolean on, Consumer<Autostart.Status> onEdt) {
        answer(() -> {
            Autostart.Status status = Autostart.set(on);
            Log.write("Open at login " + (on ? "on" : "off") + " -> " + status.state());
            return status;
        }, onEdt);
    }

    @Override
    public List<String> missingTools() {
        return tools.missingTools();
    }

    @Override
    public void installTools(Consumer<String> progress, Runnable done) {
        tools.installTools(progress, done);
    }
}
