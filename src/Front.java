import java.awt.EventQueue;
import java.util.concurrent.CompletableFuture;

/**
 * The interface process: the downloads window, Ajustes and Acciones, talking to the back only through the channel
 * (RemoteHost, PROTOCOL.md). It holds no state of its own: closing it ("Cerrar interfaz", or the back quitting)
 * stops nothing. Windows are built the first time they are shown; until then it is a thread waiting on a socket.
 * Closing the window (red button, ⌘W) ends the front too, giving its memory back; "Mostrar ventana" starts a new
 * one. Only with "Cargar también la ventana" (frontAtStart) does it stay, hidden, so the window shows at once.
 */
final class Front {

    private static RemoteHost host;
    private static DownloadsWindow downloads;
    private static SettingsDialog settings;
    private static boolean ready, showRequested;

    private Front() {
    }

    static void main(int port, boolean show) throws Exception {
        System.setProperty("apple.awt.UIElement", "true"); // no Dock icon
        System.setProperty("apple.awt.application.appearance", "system"); // title bars and dialogs follow dark mode
        if (Platform.WINDOWS) { // the painted windows look the same everywhere; folder picker and dialogs look native
            try {
                javax.swing.UIManager.setLookAndFeel(javax.swing.UIManager.getSystemLookAndFeelClassName());
            } catch (Exception ignored) {
            }
        }
        Log.to(null); // the back logs every change it applies: the front would only write each line twice
        host = RemoteHost.connect(port);
        if (host == null) {
            System.err.println("InstaTray front: no back on port " + port);
            System.exit(1);
        }
        host.start(ev -> EventQueue.invokeLater(() -> event(ev)), () -> System.exit(0), true);
        host.prefs().applyLook();
        CompletableFuture.runAsync(Theme::refresh); // reads the system appearance with a process
        EventQueue.invokeAndWait(() -> {
            ready = true;
            if (show || showRequested) showWindow();
        });
    }

    /** From the back, on the EDT. */
    private static void event(String ev) {
        switch (ev) {
            case "show" -> {
                if (ready) showWindow();
                else showRequested = true;
            }
            case "quit" -> System.exit(0);
            default -> {
            }
        }
    }

    private static void showWindow() {
        if (downloads == null) {
            downloads = new DownloadsWindow(host, host, host.prefs(), () -> settings.open(),
                    job -> new ActionsDialog(downloads.frame(), host, host, job).open());
            settings = new SettingsDialog(downloads.frame(), host.prefs(), host);
            downloads.onClose(Front::closeWindow);
        }
        downloads.show(JobView.Filter.ALL);
        raise();
    }

    private static void closeWindow() {
        if (host.prefs().frontAtStart()) {
            downloads.frame().setVisible(false); // kept loaded on purpose: the next show is instant
        } else {
            System.exit(0); // the back sees the connection close; the work goes on there
        }
    }

    /**
     * macOS doesn't let a process started in the background take the focus (the click was on the back's menu), so
     * the window would open behind the active app. Above every window for a moment, then normal: it shows on top
     * without stealing the keyboard. Twice: right after launch the first ordering-in can be lost.
     */
    private static void raise() {
        java.awt.Frame f = downloads.frame();
        f.setAlwaysOnTop(true);
        javax.swing.Timer later = new javax.swing.Timer(400, e -> {
            f.setVisible(true);
            f.toFront();
            f.setAlwaysOnTop(false);
        });
        later.setRepeats(false);
        later.start();
    }
}
