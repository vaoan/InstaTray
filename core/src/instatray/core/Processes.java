package instatray.core;

import java.io.File;
import java.util.List;
import java.util.concurrent.TimeUnit;

/** Starting and stopping the tools. */
final class Processes {
    private Processes() {
    }

    /** The system's empty input ("NUL" on Windows), what a tool reads instead of the app's stdin. */
    private static final File NO_INPUT =
            new File(System.getProperty("os.name", "").startsWith("Windows") ? "NUL" : "/dev/null");

    /**
     * A command for a tool, reading nothing (Rust: {@code Stdio::null()}): a tool that asks something gets the end of
     * its input at once instead of waiting on the app's.
     */
    static ProcessBuilder builder(List<String> command) {
        return new ProcessBuilder(command).redirectInput(ProcessBuilder.Redirect.from(NO_INPUT));
    }

    /** How long a stopping tool gets, in seconds, before it (and then each child) is killed by force. */
    private static final int GRACE_SECONDS = 3;

    /**
     * Stops the tool and its children and waits until they are really gone: a dying yt-dlp can still reopen its
     * .part file for the next fragment, so cleaning up earlier leaves the file behind.
     */
    static void killAndWait(Process p) {
        List<ProcessHandle> children = p.descendants().toList();
        children.forEach(ProcessHandle::destroy);
        p.destroy();
        try {
            if (!p.waitFor(GRACE_SECONDS, TimeUnit.SECONDS)) {
                children.forEach(ProcessHandle::destroyForcibly);
                p.destroyForcibly().waitFor(GRACE_SECONDS, TimeUnit.SECONDS);
            }
            for (ProcessHandle c : children) c.onExit().get(GRACE_SECONDS, TimeUnit.SECONDS);
        } catch (Exception ignored) {
        }
    }
}
