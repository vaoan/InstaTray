import java.awt.Desktop;
import java.awt.EventQueue;
import java.awt.SystemTray;
import java.awt.desktop.AppReopenedListener;
import java.net.ServerSocket;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;

/**
 * Tray app (macOS menu bar, Windows notification area) that watches the clipboard for video links and downloads
 * them in the background with yt-dlp / gallery-dl, using each site's cookies found in Downloads.
 *
 * This class only starts the app and puts its parts together:
 * Prefs (what the user chose), TrayUi (the icon), DownloadQueue (the downloads), LinkIntake (clipboard and typed
 * links), ToolSetup (the download tools), and the windows, built the first time they are opened.
 */
public final class InstaTray {
    private static final Path STATE_DIR = Platform.stateDir();

    /** One background thread for the clipboard watcher and every short job that must stay off the EDT. */
    private final ScheduledExecutorService background = Executors.newSingleThreadScheduledExecutor(r -> {
        Thread t = new Thread(r, "clipboard");
        t.setDaemon(true);
        return t;
    });
    private final Prefs prefs = new Prefs(Prefs.DISK);
    private final CookieFiles cookies = new CookieFiles(prefs, Platform.downloadsDir());
    private final TrayUi tray = new TrayUi(prefs, () -> EventQueue.invokeLater(this::showWindow), this::downloadCopiedNow);
    private final ToolSetup tools;
    private final DownloadQueue queue;
    private final LinkIntake intake;
    private DownloadsWindow downloads;
    private SettingsDialog settingsDialog;

    private InstaTray() {
        // the tools hold the queue while they replace one, and the queue asks the tools for a missing one
        tools = new ToolSetup(tray, new ToolSetup.Gate() {
            @Override
            public void hold(boolean hold) {
                queue.hold(hold);
            }

            @Override
            public boolean downloading() {
                return queue.downloading();
            }
        });
        queue = new DownloadQueue(STATE_DIR, prefs, cookies, tools, tray, background);
        intake = new LinkIntake(prefs, queue, tray, background, tray::clipboardMayHaveChanged);
    }

    public static void main(String[] args) throws Exception {
        System.setProperty("apple.awt.UIElement", "true"); // no Dock icon
        System.setProperty("apple.awt.application.appearance", "system"); // title bars and dialogs follow dark mode
        if (Platform.WINDOWS) { // the painted windows look the same everywhere; folder picker and dialogs look native
            try {
                javax.swing.UIManager.setLookAndFeel(javax.swing.UIManager.getSystemLookAndFeelClassName());
            } catch (Exception ignored) {
            }
        }
        if (!SystemTray.isSupported()) {
            System.err.println("System tray not supported");
            System.exit(1);
        }
        // Single instance: if another copy is running, it was asked to show its window; quit
        ServerSocket server = ControlChannel.claim();
        if (server == null) {
            System.exit(0);
            return;
        }
        Files.createDirectories(STATE_DIR);
        InstaTray app = new InstaTray();
        app.start();
        ControlChannel.serve(server, app::control);
    }

    private void start() throws Exception {
        Files.createDirectories(prefs.videosDir());
        queue.load();
        prefs.applyLook();
        Theme.refresh(); // reads the appearance with a process: never on the EDT
        // the windows are built the first time they are opened: the app starts silently in the menu bar, and an
        // unopened Swing window would only cost memory
        tray.onClipboardChange(() -> background.execute(intake::poll));
        EventQueue.invokeAndWait(() -> tray.build(queue));
        // Double-click on the app while it is already running -> show the window again
        if (Desktop.isDesktopSupported() && Desktop.getDesktop().isSupported(Desktop.Action.APP_EVENT_REOPENED)) {
            Desktop.getDesktop().addAppEventListener((AppReopenedListener) e -> EventQueue.invokeLater(this::showWindow));
        }

        Thread maintenance = new Thread(() -> {
            tools.ensureTools();
            tools.upgradeYtDlpIfStale();
        }, "maintenance");
        maintenance.setDaemon(true);
        maintenance.start();

        tray.refresh(); // initial tooltip
        queue.start();
        intake.skipWhatIsCopied();
        tray.statusIdle();
        background.scheduleWithFixedDelay(intake::poll, 1, 1, TimeUnit.SECONDS);
        Log.write("InstaTray started. Output: " + prefs.videosDir() + (prefs.subfolders() ? "/<Site>" : ""));
    }

    private void downloadCopiedNow() {
        intake.downloadCopiedNow();
    }

    /** On the EDT. */
    private void showWindow() {
        if (downloads == null) {
            downloads = new DownloadsWindow(queue, intake, prefs, () -> settingsDialog.open(),
                    job -> new ActionsDialog(downloads.frame(), new JobFiles(prefs, cookies), queue, job).open());
            settingsDialog = new SettingsDialog(downloads.frame(), prefs, new Setup(prefs, cookies, tools, queue, background));
            Log.write("Window built");
        }
        downloads.show(JobView.Filter.ALL);
    }

    /**
     * The control channel's commands. An empty line (a second launch) shows the window; the others exist so the
     * queue can be exercised from a terminal: queue, tooltip, notice, accept, get TEXT, pause, resume, top KEY,
     * cancel KEY, remove KEY, menu.
     */
    private String control(String cmd) {
        String[] parts = cmd.split("\\s+", 2);
        String arg = parts.length > 1 ? parts[1] : "";
        Job job = find(queue.queueSnapshot(), arg);
        switch (parts[0]) {
            case "" -> EventQueue.invokeLater(this::showWindow);
            case "queue" -> {
                StringBuilder sb = new StringBuilder(queue.isPaused() ? "paused" : "running");
                for (Job j : queue.queueSnapshot()) sb.append(" | ").append(j.link.key()).append(' ').append(j.statusText());
                return sb.toString();
            }
            case "tooltip" -> { return tray.lastTooltip(); }
            case "notice" -> { JobView.Notice n = intake.notice(); return n == null ? "none" : n.kind() + " | " + n.text() + " | " + n.action(); }
            case "accept" -> intake.acceptNotice();
            case "get" -> { return intake.handle(arg, true) ? "ok" : "no supported link"; } // like the window field
            case "menu" -> { if (!tray.toggleMenu()) return "no native bar"; } // to capture the click highlight
            case "pause" -> queue.setPaused(true);
            case "resume" -> queue.setPaused(false);
            case "top" -> { if (job != null) queue.move(job, Integer.MIN_VALUE); else return "no such job"; }
            case "cancel" -> { if (job != null) queue.cancel(job); else return "no such job"; }
            case "remove" -> {
                Job any = job != null ? job : find(queue.jobsSnapshot(), arg);
                if (any != null) queue.remove(any); else return "no such job";
            }
            default -> { return "unknown command"; }
        }
        return "ok";
    }

    private static Job find(java.util.List<Job> jobs, String key) {
        return jobs.stream().filter(j -> j.link.key().equals(key)).findFirst().orElse(null);
    }
}
