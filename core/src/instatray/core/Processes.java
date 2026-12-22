package instatray.core;

import java.util.List;
import java.util.concurrent.TimeUnit;

/** Stopping the tools. */
final class Processes {
    private Processes() {
    }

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
            if (!p.waitFor(3, TimeUnit.SECONDS)) {
                children.forEach(ProcessHandle::destroyForcibly);
                p.destroyForcibly().waitFor(3, TimeUnit.SECONDS);
            }
            for (ProcessHandle c : children) c.onExit().get(3, TimeUnit.SECONDS);
        } catch (Exception ignored) {
        }
    }
}
