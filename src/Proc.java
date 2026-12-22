import java.io.IOException;
import java.nio.charset.Charset;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Map;

/** Running other programs: to the end for their answer, or started and left alone. */
final class Proc {
    private Proc() {
    }

    /** How a program ended and everything it printed (standard output and error together). */
    record Output(int exit, String text) {
        boolean ok() {
            return exit == 0;
        }
    }

    /** Runs the command to its end with nothing to read, and gives what it printed as UTF-8. */
    static Output run(List<String> command) throws IOException, InterruptedException {
        return run(command, Map.of(), StandardCharsets.UTF_8);
    }

    /** env: variables added to this process's own. charset: how the program writes (Windows tools: the console's). */
    static Output run(List<String> command, Map<String, String> env, Charset charset) throws IOException, InterruptedException {
        ProcessBuilder pb = new ProcessBuilder(command).redirectErrorStream(true);
        pb.environment().putAll(env);
        Process p = pb.start();
        p.getOutputStream().close();
        String text = new String(p.getInputStream().readAllBytes(), charset);
        return new Output(p.waitFor(), text);
    }

    /** Starts the command and does not wait for it. False when it could not be started. */
    static boolean start(List<String> command) {
        return start(command, Map.of());
    }

    static boolean start(List<String> command, Map<String, String> env) {
        try {
            ProcessBuilder pb = new ProcessBuilder(command);
            pb.environment().putAll(env);
            pb.start();
            return true;
        } catch (IOException e) {
            return false;
        }
    }
}
