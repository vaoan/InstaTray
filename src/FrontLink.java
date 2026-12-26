import java.io.BufferedReader;
import java.io.IOException;
import java.lang.management.ManagementFactory;
import java.net.Socket;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.TimeUnit;

/**
 * The back's side of the interface process (the front: window, Ajustes, Acciones; PROTOCOL.md). Starts it with
 * this JVM's own java and options, takes its connection from the control channel, tells it to show or quit, and
 * says when it comes and goes (the tray's "Cerrar interfaz"). The back works the same with no front at all.
 */
final class FrontLink implements ControlChannel.Handoff {
    private final Path stateDir;
    private final BackLink.Back back;
    private final Runnable onChange;

    /** The connected front, null when none is. */
    private volatile BackLink front;
    /** The front this back started (guarded by this), until it connects, or for good. */
    private Process process;
    private long startedAt;
    /** "Mostrar ventana" while the started front was not connected yet: shown when it connects. */
    private boolean showOnConnect;

    /** onChange: a front connected or went away (any thread). */
    FrontLink(Path stateDir, BackLink.Back back, Runnable onChange) {
        this.stateDir = stateDir;
        this.back = back;
        this.onChange = onChange;
    }

    boolean connected() {
        BackLink f = front;
        return f != null && f.isOpen();
    }

    /** The window: shown by the connected front, else by a new one. */
    void show() {
        BackLink f = front;
        if (f != null && f.isOpen()) f.event("show");
        else start(true);
    }

    /** Starts the front (same Java, same classes) unless one was started a moment ago and is still connecting. */
    synchronized void start(boolean show) {
        if (process != null && process.isAlive() && System.currentTimeMillis() - startedAt < 15_000) {
            if (show) showOnConnect = true;
            return;
        }
        List<String> cmd = command(show);
        if (cmd == null) {
            Log.write("ERROR starting the interface: no java command");
            return;
        }
        try {
            ProcessBuilder pb = new ProcessBuilder(cmd);
            pb.redirectOutput(ProcessBuilder.Redirect.DISCARD);
            pb.redirectError(stateDir.resolve("front.log").toFile()); // its last run only
            process = pb.start();
            startedAt = System.currentTimeMillis();
            Log.write("Interface started" + (show ? " (window)" : " (hidden)") + ", pid " + process.pid());
        } catch (IOException e) {
            Log.write("ERROR starting the interface: " + e);
        }
    }

    /** "Cerrar interfaz": the front exits (its memory goes back to the system); downloads go on here. */
    void close() {
        BackLink f = front;
        if (f != null) f.event("quit");
        Process p;
        synchronized (this) {
            p = process;
        }
        if (p == null || !p.isAlive()) return;
        Thread t = new Thread(() -> {
            try {
                if (!p.waitFor(3, TimeUnit.SECONDS)) p.destroy();
            } catch (InterruptedException ignored) {
            }
        }, "front-close");
        t.setDaemon(true);
        t.start();
    }

    /** This JVM's own command and options (its class-data archive excepted: each process keeps its own). */
    private List<String> command(boolean show) {
        String javaCmd = ProcessHandle.current().info().command().orElse(null);
        if (javaCmd == null) return null;
        List<String> cmd = new ArrayList<>(List.of(javaCmd));
        for (String arg : ManagementFactory.getRuntimeMXBean().getInputArguments()) {
            if (arg.startsWith("-XX:SharedArchiveFile=")) {
                cmd.add("-XX:SharedArchiveFile=" + stateDir.resolve("instatray-front.jsa"));
            } else {
                cmd.add(arg);
            }
        }
        cmd.addAll(List.of("-cp", System.getProperty("java.class.path"), "InstaTray", "--front"));
        if (show) cmd.add("--show");
        return cmd;
    }

    /** A first line that is the front's hello (PROTOCOL.md): the connection becomes the front's. */
    @Override
    public boolean take(Socket s, BufferedReader in, String hello) throws IOException {
        Map<String, Object> m;
        try {
            m = Json.object(hello);
        } catch (IllegalArgumentException e) {
            return false;
        }
        if (!"front".equals(Json.str(m, "hello"))) return false;
        s.setSoTimeout(0);
        BackLink link = new BackLink(s, back, Log::write);
        BackLink old = front;
        front = link;
        if (old != null) old.event("quit"); // one interface at a time
        boolean show;
        synchronized (this) {
            show = showOnConnect;
            showOnConnect = false;
        }
        Thread t = new Thread(() -> {
            Log.write("Interface connected (protocol " + Json.num(m, "v", 0) + ")");
            onChange.run();
            link.serve(in, show ? () -> link.event("show") : () -> { });
            if (front == link) front = null;
            Log.write("Interface closed");
            onChange.run();
        }, "front-link");
        t.setDaemon(true);
        t.start();
        return true;
    }
}
