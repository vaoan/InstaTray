package instatray.core;

import java.util.List;
import java.util.concurrent.TimeUnit;

/** Stopping the tools. */
final class Processes {
    private Processes() {
    }

    /** How long a stopping tool gets, in seconds, before it (and then each child) is killed by force. */
    private static final int GRACE_SECONDS = 3;

    /**
     * Stops the tool and its children and waits until they are really gone: a dying yt-dlp can still reopen its
     * .part file for the next fragment, so cleaning up earlier leaves the file behind.
     */
    static void killAndWait(Process p) {
        if (p == null) return;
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
