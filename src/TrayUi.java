import instatray.core.Site;
import java.awt.AWTException;
import java.awt.CheckboxMenuItem;
import java.awt.EventQueue;
import java.awt.MenuItem;
import java.awt.PopupMenu;
import java.awt.SystemTray;
import java.awt.TrayIcon;
import java.awt.image.BufferedImage;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * The icon in the menu bar / notification area: its menu, status line, badge, tooltip and notifications.
 * macOS draws it with the native helper (NativeBar) when there is one; otherwise, and on Windows, AWT's TrayIcon.
 */
final class TrayUi implements Ui {
    /** What the icon and the tooltip show of the queue. */
    interface Source {
        /** The download in progress plus the waiting ones. */
        int pendingCount();

        /** Site downloading (or about to): the icon's colour. Null when idle. */
        Site activeSite();

        /** Progress of the current download, 0..100, or -1 when unknown. */
        int activePercent();

        Job current();

        boolean isPaused();

        boolean toolsBusy();
    }

    private final Prefs prefs;
    private final Runnable showWindow, downloadCopiedLink;
    private Source source;
    /** Told when the native helper sees the pasteboard change (off the EDT work is the listener's business). */
    private Runnable clipboardListener = () -> {};

    private TrayIcon trayIcon;
    /** The native menu-bar item (narrower than TrayIcon); null when the helper is missing or died: then trayIcon shows. */
    private volatile NativeBar bar;
    private MenuItem statusItem;
    private CheckboxMenuItem watchItem, notifyItem;
    /** "Cerrar interfaz": enabled while the front (another process) is connected. */
    private MenuItem closeFrontItem;
    private Runnable closeFront = () -> {}, beforeQuit = () -> {};
    private final Map<String, BufferedImage> iconCache = new ConcurrentHashMap<>();
    private volatile String lastIconKey = "IDLE:null:-1";
    private volatile String lastTooltip = "";
    private volatile long lastTooltipAt = 0;
    /** The status line's Spanish key and arguments, to redo it after a language change. */
    private volatile String statusKey = Lang.key("Listo — copia un enlace de video");
    private volatile Object[] statusArgs = {};

    TrayUi(Prefs prefs, Runnable showWindow, Runnable downloadCopiedLink) {
        this.prefs = prefs;
        this.showWindow = showWindow;
        this.downloadCopiedLink = downloadCopiedLink;
    }

    void onClipboardChange(Runnable listener) {
        clipboardListener = listener;
    }

    /** The front's two menu actions: close it (downloads go on), and what to do before quitting everything. Before build. */
    void frontActions(Runnable closeFront, Runnable beforeQuit) {
        this.closeFront = closeFront;
        this.beforeQuit = beforeQuit;
    }

    /** The front came or went (any thread). */
    void frontConnected(boolean on) {
        EventQueue.invokeLater(() -> {
            if (closeFrontItem == null) return;
            closeFrontItem.setEnabled(on);
            menuChanged();
        });
    }

    /** Puts the icon up (on the EDT). Nothing else here may be called before. */
    void build(Source source) {
        this.source = source;
        PopupMenu menu = menu();
        followPrefs();
        // language changed in Ajustes: fixed labels from their keys, the status line and tooltip anew
        Lang.addListener(() -> {
            Lang.relabel(menu);
            status(statusKey, statusArgs);
            refresh();
            menuChanged();
        });
        trayIcon = new TrayIcon(AeroIcon.render(AeroIcon.TRAY_PX), "InstaTray", menu);
        trayIcon.setImageAutoSize(true);
        if (Platform.WINDOWS) trayIcon.addActionListener(e -> showWindow.run()); // double-click on the notification-area icon
        NativeBar nb = Platform.WINDOWS ? null : NativeBar.start(helperPath(), menu, () -> EventQueue.invokeLater(this::fallBackToAwtTray));
        if (nb == null) addAwtTray();
        else useNativeBar(nb);
    }

    private PopupMenu menu() {
        PopupMenu menu = new PopupMenu();
        statusItem = new MenuItem(Lang.t("Listo — copia un enlace de video"));
        statusItem.setEnabled(false);
        menu.add(statusItem);
        menu.addSeparator();
        watchItem = checkItem(Lang.key("Vigilar portapapeles"), true, prefs::setWatching);
        menu.add(watchItem);
        notifyItem = checkItem(Lang.key("Avisar si una descarga falla"), prefs.notifications(), prefs::setNotifications);
        menu.add(notifyItem);
        menu.add(item(Lang.key("Descargar enlace copiado ahora"), downloadCopiedLink));
        menu.add(item(Lang.key("Mostrar ventana"), showWindow));
        closeFrontItem = item(Lang.key("Cerrar interfaz"), () -> closeFront.run());
        closeFrontItem.setEnabled(false);
        menu.add(closeFrontItem);
        menu.addSeparator();
        menu.add(item(Lang.key("Abrir carpeta de videos"), () -> Opener.openPath(prefs.videosDir())));
        menu.add(item(Lang.key("Ver registro"), () -> Opener.openPath(Log.file())));
        menu.addSeparator();
        menu.add(item(Lang.key("Salir del todo"), () -> {
            beforeQuit.run();
            SystemTray.getSystemTray().remove(trayIcon);
            System.exit(0);
        }));
        return menu;
    }

    private static CheckboxMenuItem checkItem(String key, boolean on, java.util.function.Consumer<Boolean> save) {
        CheckboxMenuItem item = new CheckboxMenuItem("", on);
        Lang.item(item, key);
        item.addItemListener(e -> save.accept(item.getState()));
        return item;
    }

    /** The two switches can also be flipped in the windows. */
    private void followPrefs() {
        prefs.onChange(key -> {
            if (key.equals("watching")) {
                check(watchItem, prefs.isWatching());
                statusIdle();
            } else if (key.equals("notifications")) {
                check(notifyItem, prefs.notifications());
            }
        });
    }

    private void useNativeBar(NativeBar nb) {
        bar = nb;
        Log.write("Menu-bar item: native helper");
        nb.setIcon(AeroIcon.renderTrayArrow(AeroIcon.TRAY_PX), true);
        nb.setTooltip("InstaTray");
        nb.syncMenu();
        // the AWT menu stays the model, mirrored when it changes (menuChanged); this slow timer only catches a
        // change made somewhere that forgot to say so
        new javax.swing.Timer(15_000, e -> menuChanged()).start();
        // the helper watches the pasteboard's change count (nearly free); Java reads the clipboard only then
        nb.onClipboardChange(() -> clipboardListener.run());
    }

    /** es: the Spanish text (Lang.key), shown in the current language. */
    private static MenuItem item(String es, Runnable action) {
        MenuItem item = new MenuItem();
        Lang.item(item, es);
        item.addActionListener(e -> action.run());
        return item;
    }

    private void check(CheckboxMenuItem item, boolean on) {
        EventQueue.invokeLater(() -> {
            item.setState(on);
            menuChanged();
        });
    }

    /** The menu's labels or check marks changed: mirror them to the native item (cheap when nothing did). EDT. */
    private void menuChanged() {
        NativeBar b = bar;
        if (b != null) b.syncMenu();
    }

    private void addAwtTray() {
        try {
            SystemTray.getSystemTray().add(trayIcon);
        } catch (AWTException e) {
            throw new RuntimeException(e);
        }
    }

    /** The helper died: show the plain Java icon instead (on the EDT). */
    private void fallBackToAwtTray() {
        if (bar == null) return;
        bar = null;
        Log.write("Native menu-bar helper exited; using the Java tray icon");
        lastIconKey = null;
        addAwtTray();
        refresh();
    }

    /** Contents/Resources/InstaTrayBar, next to the jar; null when running from classes (tests, previews). */
    private static Path helperPath() {
        try {
            Path jar = Paths.get(TrayUi.class.getProtectionDomain().getCodeSource().getLocation().toURI());
            return Files.isRegularFile(jar) ? jar.getParent().resolve("InstaTrayBar") : null;
        } catch (Exception e) {
            return null;
        }
    }

    /**
     * False when the native helper is watching the pasteboard and has seen no change since the last call: reading
     * the clipboard would find nothing new. True whenever that is not known (no helper, or an old one).
     */
    boolean clipboardMayHaveChanged() {
        NativeBar b = bar;
        return b == null || !b.watchesClipboard() || b.takeClipboardChange();
    }

    /** Opens the menu-bar menu as a click would, or closes it. False without the native item. */
    boolean toggleMenu() {
        NativeBar b = bar;
        if (b == null) return false;
        b.open();
        return true;
    }

    String lastTooltip() {
        return lastTooltip;
    }

    // ---------------------------------------------------------------- Ui

    @Override
    public void status(String es, Object... args) {
        statusKey = es;
        statusArgs = args;
        String text = Lang.f(es, args);
        EventQueue.invokeLater(() -> {
            statusItem.setLabel(text);
            menuChanged();
        });
    }

    /** Nothing happening: what to do next (the clipboard switch itself is the menu's next line). */
    @Override
    public void statusIdle() {
        status(prefs.isWatching() ? Lang.key("Listo — copia un enlace de video") : Lang.key("Listo — pega un enlace en la ventana"));
    }

    @Override
    public void notify(String title, String text) {
        if (!prefs.notifications()) { // the tray icon and the window still show progress
            Log.write("Notification muted: " + title + " — " + text);
            return;
        }
        Log.write("Notification: " + title + " — " + text);
        if (Platform.WINDOWS) { // the tray icon's balloon is a regular Windows notification
            trayIcon.displayMessage(title, text, TrayIcon.MessageType.INFO);
            return;
        }
        String script = "display notification \"" + Platform.appleScriptText(text) + "\" with title \"" + Platform.appleScriptText(title) + "\"";
        if (!Proc.start(List.of("osascript", "-e", script))) trayIcon.displayMessage(title, text, TrayIcon.MessageType.INFO);
    }

    /**
     * Idle: the download arrow. Busy: tile in the active site's color with the number of pending downloads
     * (current one + queue), or the percentage when there is only one.
     */
    @Override
    public void refresh() {
        int pending = source.pendingCount();
        Site site = source.activeSite();
        AeroIcon.Palette palette = pending == 0 || site == null ? AeroIcon.Palette.IDLE : AeroIcon.palette(site);
        int pct = palette == AeroIcon.Palette.IDLE ? -1 : source.activePercent();
        // One item: the number is its download percentage. Several: the number is how many are pending.
        // (one item with unknown progress, e.g. gallery-dl: the site-colored tile shows the download arrow)
        String badge = palette == AeroIcon.Palette.IDLE ? null
                : pending == 1 ? (pct < 0 ? null : pct + "%")
                : pending > 9 ? "9+" : String.valueOf(pending);
        int step = pct < 0 ? -1 : pct / 5 * 5; // 5% steps keep the icon cache small (fill level)
        String key = palette + ":" + badge + ":" + step;
        NativeBar b = bar;
        float level = step < 0 ? -1f : step / 100f;
        // only the native item can be tinted to suit the bar; a fixed white arrow would vanish on a light one
        boolean template = b != null && palette == AeroIcon.Palette.IDLE;
        BufferedImage img = iconCache.computeIfAbsent(template ? "ARROW" : key,
                k -> template ? AeroIcon.renderTrayArrow(AeroIcon.TRAY_PX) : AeroIcon.render(AeroIcon.TRAY_PX, palette, badge, level));
        if (!key.equals(lastIconKey)) Log.write("Tray icon -> " + key);
        lastIconKey = key;
        String tip = tooltip(pending);
        lastTooltip = tip;
        lastTooltipAt = System.currentTimeMillis();
        EventQueue.invokeLater(() -> {
            if (b != null) b.setIcon(img, template);
            else trayIcon.setImage(img);
            setTooltip(tip);
        });
    }

    @Override
    public void refreshTooltip() {
        long now = System.currentTimeMillis();
        if (now - lastTooltipAt < 900) return;
        String tip = tooltip(source.pendingCount());
        if (tip.equals(lastTooltip)) return;
        lastTooltip = tip;
        lastTooltipAt = now;
        EventQueue.invokeLater(() -> setTooltip(tip));
    }

    private void setTooltip(String tip) {
        NativeBar b = bar;
        if (b != null) b.setTooltip(tip);
        else trayIcon.setToolTip(tip);
    }

    /** "YouTube · Me at the zoo — 45% · 2.1 MB/s · quedan 0:12 · +2 en cola" */
    private String tooltip(int pending) {
        if (source.isPaused() && pending > 0) {
            return pending == 1 ? Lang.t("InstaTray — cola en pausa, 1 pendiente") : Lang.f("InstaTray — cola en pausa, %d pendientes", pending);
        }
        Job j = source.current();
        if (j == null || j.isFinished()) {
            if (pending == 0) return Lang.t("InstaTray — sin descargas");
            return source.toolsBusy() ? Lang.f("InstaTray — %d en cola, actualizando herramientas", pending) : Lang.f("InstaTray — %d en cola", pending);
        }
        StringBuilder sb = new StringBuilder(SiteNames.label(j.link));
        if (!j.title.isBlank()) sb.append(" · ").append(Format.shorten(j.title, 50));
        sb.append(" — ").append(j.percent >= 0 ? j.percent + "%" : Lang.t("preparando…"));
        if (!j.speed.isBlank()) sb.append(" · ").append(j.speed);
        if (!j.eta.isBlank()) sb.append(" · ").append(Lang.f("quedan %s", j.eta));
        if (pending > 1) sb.append(" · ").append(Lang.f("+%d en cola", pending - 1));
        if (j.attempt > 0) sb.append(" · ").append(Lang.f("reintento %d", j.attempt));
        return sb.toString();
    }
}
