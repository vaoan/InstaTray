import instatray.core.Link;
import instatray.core.Links;
import instatray.core.Probe;
import java.awt.EventQueue;
import java.awt.Toolkit;
import java.awt.datatransfer.Clipboard;
import java.awt.datatransfer.DataFlavor;
import java.awt.datatransfer.StringSelection;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.Executor;
import java.util.function.BooleanSupplier;

/**
 * Where links come in: the clipboard watcher, the window's field, the tray's "download what is copied" and the
 * control channel. Finds the supported links in a text (or in a pasted page), puts the new ones in the queue and
 * keeps a notice of the ones it left alone, for the window to offer.
 */
final class LinkIntake implements IntakeHost {
    private final Prefs prefs;
    private final DownloadQueue queue;
    private final Ui ui;
    private final Executor background;
    /** False when it is known that the clipboard has not changed since the last look (TrayUi's native helper). */
    private final BooleanSupplier clipboardMayHaveChanged;
    /** Asks the libraries about URLs no rule knows (catch-all sites). */
    private final Probe probe = new Probe(ToolSetup::libraryPython, ToolSetup.toolEnvironment(), Log::write);
    private volatile String lastClip = "";
    private volatile JobView.Notice notice;

    LinkIntake(Prefs prefs, DownloadQueue queue, Ui ui, Executor background, BooleanSupplier clipboardMayHaveChanged) {
        this.prefs = prefs;
        this.queue = queue;
        this.ui = ui;
        this.background = background;
        this.clipboardMayHaveChanged = clipboardMayHaveChanged;
    }

    // ---------------------------------------------------------------- clipboard

    /** At startup: whatever is on the clipboard already is not downloaded, but the window offers it. */
    void skipWhatIsCopied() {
        lastClip = read(DataFlavor.stringFlavor);
        List<Link> copiedBefore = Links.find(lastClip).stream()
                .filter(l -> !queue.isDone(l.key()) && !queue.isQueued(l.key()) && prefs.siteOn(l.site())).toList();
        if (!copiedBefore.isEmpty()) notice = new JobView.Notice(JobView.Notice.Kind.COPIED_BEFORE, copiedBefore);
    }

    /** The watcher's look at the clipboard: downloads what is new there. Not on the EDT. */
    void poll() {
        if (!prefs.isWatching()) return;
        // the helper reports pasteboard changes: the 1 s timer then only runs if it died or is an old build
        if (!clipboardMayHaveChanged.getAsBoolean()) return;
        String clip = read(DataFlavor.stringFlavor);
        if (clip.equals(lastClip)) return;
        lastClip = clip;
        handle(clip, read(DataFlavor.allHtmlFlavor), false);
    }

    /** The tray's "Descargar enlace copiado ahora": like the window field, with what is on the clipboard. */
    void downloadCopiedNow() {
        background.execute(() -> {
            if (!handle(read(DataFlavor.stringFlavor), read(DataFlavor.allHtmlFlavor), true)) {
                ui.status(Lang.key("No hay un enlace de video compatible copiado"));
            }
        });
    }

    /** The clipboard as text, or as the HTML of a rich copy (a selection copied in a browser); "" when it has none. */
    private static String read(DataFlavor flavor) {
        try {
            Clipboard cb = Toolkit.getDefaultToolkit().getSystemClipboard();
            if (cb.isDataFlavorAvailable(flavor)) {
                Object data = cb.getData(flavor);
                return data == null ? "" : data.toString();
            }
        } catch (Exception ignored) {
            // Clipboard can be momentarily locked by another app
        }
        return "";
    }

    @Override
    public void copyToClipboardSilently(String text) {
        lastClip = text;
        Toolkit.getDefaultToolkit().getSystemClipboard().setContents(new StringSelection(text), null);
    }

    // ---------------------------------------------------------------- text → downloads

    @Override
    public void submit(String text, Runnable onNothingFound) {
        background.execute(() -> {
            if (!handle(text, true)) EventQueue.invokeLater(onNothingFound);
        });
    }

    /** force: an explicit request, so links already downloaded and sites turned off are taken too. */
    boolean handle(String text, boolean force) {
        return handle(text, "", force);
    }

    /**
     * Queues every supported link found in the text, or in the page when the text is HTML source / the clipboard
     * also carries HTML (rich copy). Returns true if any link was found.
     */
    private boolean handle(String text, String richHtml, boolean force) {
        boolean found = false;
        boolean source = Links.looksLikeHtml(text);
        String plain = source ? "" : text;
        // explicit requests (window field, "Descargar enlace copiado ahora") may use the generic extractor even with embeds off
        List<Link> links = new ArrayList<>(linksIn(plain, prefs.embeds() || force));
        String html = source ? text : richHtml;
        Links.PageVideos pv = html.isEmpty() ? null : Links.pageVideos(html);
        List<Link> fromPage = pv == null ? List.of() : pageLinks(pv, force);
        links.addAll(fromPage);
        List<Link> ignored = new ArrayList<>();
        for (Link link : links) {
            // a site turned off: the watcher leaves its links alone; an explicit request (window field) still works
            if (!force && !prefs.siteOn(link.site())) {
                Log.write("Ignored (site off) " + link.key());
                continue;
            }
            found = true;
            String key = link.key();
            if (queue.isQueued(key)) continue;
            if (queue.isDone(key) && !force) {
                ui.status(Lang.key("Ya descargado: %s %s"), SiteNames.label(link), Links.shortKey(key));
                ignored.add(link);
                continue;
            }
            queue.add(link, pv != null && fromPage.contains(link) ? pv.page() : null);
        }
        if (found) notice = ignored.isEmpty() ? null : new JobView.Notice(JobView.Notice.Kind.ALREADY_DONE, List.copyOf(ignored));
        return found;
    }

    /** The links of the named sites in the text, then what the libraries take of the other URLs (catch-all sites). */
    private List<Link> linksIn(String text, boolean withEmbeds) {
        List<Link> links = new ArrayList<>(Links.find(text));
        links.addAll(probe.links(Links.otherCandidates(text), withEmbeds));
        return links;
    }

    /**
     * Links for the videos of a pasted page. What the page itself plays may go to the generic extractor (copying a
     * page with a video in it is the request); embedded players only through a real extractor unless embeds is on,
     * so ad and widget iframes stay out. Falls back to the page's own canonical URL.
     */
    private List<Link> pageLinks(Links.PageVideos pv, boolean force) {
        if (pv.isEmpty()) return List.of();
        Log.write("Pasted page: " + pv.media().size() + " media, " + pv.players().size() + " players, page " + pv.page());
        boolean withEmbeds = prefs.embeds() || force;
        List<Link> links = linksIn(String.join("\n", pv.media()), true);
        links.addAll(linksIn(String.join("\n", pv.players()), withEmbeds));
        if (links.isEmpty() && pv.page() != null) links.addAll(linksIn(pv.page(), withEmbeds));
        return links;
    }

    // ---------------------------------------------------------------- the notice

    @Override
    public JobView.Notice notice() {
        return notice;
    }

    @Override
    public void acceptNotice() {
        JobView.Notice n = notice;
        notice = null;
        if (n == null) return;
        background.execute(() -> {
            for (Link link : n.links()) {
                if (!queue.isQueued(link.key())) queue.add(link, null);
            }
        });
    }

    @Override
    public void dismissNotice() {
        notice = null;
    }
}
