/**
 * InstaTray's window process (the front): "InstaTray --front [--show]", started by the back (back/, Rust), which is
 * the menu-bar item, the clipboard and the downloads. The front shows DownloadsWindow, Ajustes and Acciones over the
 * channel of PROTOCOL.md and holds no state of its own; it exits when the back closes the connection or says "quit".
 */
public final class InstaTray {
    /** The back's loopback port (single instance + the channel). */
    static final int PORT = 48623;

    private InstaTray() {
    }

    public static void main(String[] args) throws Exception {
        Front.main(PORT, java.util.Arrays.asList(args).contains("--show"));
    }
}
