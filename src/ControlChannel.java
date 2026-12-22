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
    private static final int PORT = 48623;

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

    /** Answers each line with the command's reply, forever. */
    static void serve(ServerSocket server, Function<String, String> command) {
        Thread t = new Thread(() -> {
            while (true) {
                try (Socket s = server.accept()) {
                    s.setSoTimeout(2000);
                    BufferedReader in = new BufferedReader(new InputStreamReader(s.getInputStream(), StandardCharsets.UTF_8));
                    String cmd = in.readLine();
                    String reply = command.apply(cmd == null ? "" : cmd.trim());
                    s.getOutputStream().write((reply + "\n").getBytes(StandardCharsets.UTF_8));
                } catch (IOException ignored) {
                }
            }
        }, "instance");
        // not a daemon: it is what keeps the app alive. Nothing else would: the windows are built only when opened,
        // and the native menu-bar item (unlike AWT's TrayIcon) holds no AWT resource, so AWT would shut the JVM down
        t.setDaemon(false);
        t.start();
    }
}
