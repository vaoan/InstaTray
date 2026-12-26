import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.util.function.Function;

/**
 * The loopback port that makes the app single-instance and lets it be driven from a terminal: one line in, one
 * line out. A second launch sends an empty line (show the window) and quits.
 */
final class ControlChannel {
    static final int PORT = 48623;

    private ControlChannel() {
    }

    /** The port, for the first copy to run. Null when another copy has it: that one was asked to show its window. */
    static ServerSocket claim() {
        try {
            return new ServerSocket(PORT, 5, InetAddress.getLoopbackAddress());
        } catch (IOException alreadyRunning) {
            try (Socket s = new Socket(InetAddress.getLoopbackAddress(), PORT)) {
                s.getOutputStream().write('\n');
            } catch (IOException ignored) {
            }
            return null;
        }
    }

    /** A connection whose first line may be the front's hello: true = taken (it stays open on its own thread). */
    interface Handoff {
        boolean take(Socket socket, BufferedReader in, String firstLine) throws IOException;
    }

    /**
     * Answers each line with the command's reply, forever. A first line starting with "{" is offered to the front
     * link first (PROTOCOL.md); the old one-line text commands keep working next to it.
     */
    static void serve(ServerSocket server, Function<String, String> command, Handoff front) {
        Thread t = new Thread(() -> {
            while (true) {
                Socket s = null;
                try {
                    s = server.accept();
                    s.setSoTimeout(2000);
                    BufferedReader in = new BufferedReader(new InputStreamReader(s.getInputStream(), StandardCharsets.UTF_8));
                    String cmd = in.readLine();
                    if (cmd != null && cmd.startsWith("{") && front.take(s, in, cmd)) {
                        s = null;
                        continue;
                    }
                    String reply = command.apply(cmd == null ? "" : cmd.trim());
                    s.getOutputStream().write((reply + "\n").getBytes(StandardCharsets.UTF_8));
                } catch (IOException ignored) {
                } finally {
                    if (s != null) {
                        try {
                            s.close();
                        } catch (IOException ignored) {
                        }
                    }
                }
            }
        }, "instance");
        // not a daemon: it is what keeps the app alive. Nothing else would: the windows live in another process (the
        // front), and the native menu-bar item (unlike AWT's TrayIcon) holds no AWT resource
        t.setDaemon(false);
        t.start();
    }
}
