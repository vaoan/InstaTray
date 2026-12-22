import instatray.core.Link;
import instatray.core.Site;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Properties;
import java.util.stream.Stream;

/** The queue's bookkeeping, without the worker thread: nothing here downloads anything. */
public class DownloadQueueTest {
    static final class FakeUi implements Ui {
        final List<String> statuses = new ArrayList<>(), notifications = new ArrayList<>();
        int refreshes;

        @Override public void status(String es, Object... args) { statuses.add(String.format(es, args)); }
        @Override public void statusIdle() { statuses.add("idle"); }
        @Override public void notify(String title, String text) { notifications.add(title); }
        @Override public void refresh() { refreshes++; }
        @Override public void refreshTooltip() {}
    }

    static Link link(Site site, String key) {
        return new Link(site, key, "https://example.com/" + key);
    }

    static List<String> keys(List<Job> jobs) {
        return jobs.stream().map(j -> j.link.key()).toList();
    }

    static DownloadQueue queue(Path dir, FakeUi ui) {
        Prefs prefs = new Prefs(Prefs.memory(new Properties()));
        return new DownloadQueue(dir, prefs, new CookieFiles(prefs, dir), null, ui, Runnable::run);
    }

    public static void main(String[] args) throws Exception {
        Log.to(null);
        Path dir = Files.createTempDirectory("instatray-queue");
        Runtime.getRuntime().addShutdownHook(new Thread(() -> {
            try (Stream<Path> s = Files.walk(dir)) {
                s.sorted(Comparator.reverseOrder()).forEach(p -> p.toFile().delete());
            } catch (Exception ignored) {
            }
        }));
        FakeUi ui = new FakeUi();
        DownloadQueue q = queue(dir, ui);
        q.load(); // nothing saved yet

        T.check("startsEmpty", q.queueSnapshot().isEmpty() && q.pendingCount() == 0 && q.activeSite() == null, "");
        q.add(link(Site.YOUTUBE, "yt:a"), null);
        q.add(link(Site.INSTAGRAM, "ig:b"), "https://page.example/b");
        q.add(link(Site.X, "x:c"), null);
        T.eq("inOrder", List.of("yt:a", "ig:b", "x:c"), keys(q.queueSnapshot()));
        T.eq("pendingCount", 3, q.pendingCount());
        T.eq("firstSiteColorsTheIcon", Site.YOUTUBE, q.activeSite());
        T.check("queuedNotDone", q.isQueued("ig:b") && !q.isDone("ig:b") && !q.isQueued("zz"), "");
        T.eq("statusSaysQueued", "En cola: X c", ui.statuses.get(ui.statuses.size() - 1));
        T.eq("pageKept", "https://page.example/b", q.queueSnapshot().get(1).page);
        T.check("nothingRunning", !q.downloading() && q.current() == null && !q.running().active(), "");

        // order
        Job a = q.queueSnapshot().get(0), b = q.queueSnapshot().get(1), c = q.queueSnapshot().get(2);
        q.move(c, Integer.MIN_VALUE);
        T.eq("toTop", List.of("x:c", "yt:a", "ig:b"), keys(q.queueSnapshot()));
        q.move(c, 1);
        T.eq("oneDown", List.of("yt:a", "x:c", "ig:b"), keys(q.queueSnapshot()));
        q.move(b, 5);
        T.eq("pastTheEndStaysLast", List.of("yt:a", "x:c", "ig:b"), keys(q.queueSnapshot()));

        // cancel keeps the row, remove takes it away
        q.cancel(c);
        T.eq("cancelledLeavesQueue", List.of("yt:a", "ig:b"), keys(q.queueSnapshot()));
        T.check("cancelledIsFinished", c.status == Job.Status.CANCELLED && !q.isQueued("x:c"), c.status.toString());
        T.eq("cancelledStaysListed", List.of("x:c"), keys(q.finishedSnapshot()));
        q.remove(b);
        T.eq("removedIsGone", List.of("x:c", "yt:a"), keys(q.jobsSnapshot()));
        T.eq("pendingAfter", 1, q.pendingCount());

        // retry puts a finished job back; one that is already waiting is left alone
        q.retry(c);
        q.retry(a);
        T.eq("retried", List.of("yt:a", "x:c"), keys(q.queueSnapshot()));
        T.check("retryResets", c.status == Job.Status.QUEUED && c.attempt == 0 && c.message.isEmpty(), c.status.toString());

        // a new download of a link replaces its finished rows
        q.cancel(c);
        q.add(link(Site.X, "x:c"), null);
        T.eq("replacesFinishedRow", List.of("x:c", "yt:a"), keys(q.jobsSnapshot()));
        T.eq("oneRowPerLink", 1L, q.jobsSnapshot().stream().filter(j -> j.link.key().equals("x:c")).count());

        // pause and the tools' hold only gate the worker
        q.setPaused(true);
        T.check("paused", q.isPaused(), "");
        T.check("pauseStatus", ui.statuses.get(ui.statuses.size() - 1).startsWith("Cola en pausa"), ui.statuses.toString());
        q.setPaused(false);
        T.eq("resumeStatus", "idle", ui.statuses.get(ui.statuses.size() - 1));
        q.hold(true);
        T.check("held", q.toolsBusy(), "");
        q.hold(false);
        T.check("released", !q.toolsBusy(), "");

        // cancelAll: nothing is downloading, so the waiting ones are simply taken out
        q.cancelAll();
        T.check("allGone", q.queueSnapshot().isEmpty() && q.pendingCount() == 0 && q.activeSite() == null, keys(q.queueSnapshot()).toString());

        // saved and read back: a job that was waiting when the app closed is still there
        q.add(link(Site.TIKTOK, "tt:d"), null);
        T.check("savedToDisk", Files.readString(dir.resolve("jobs.tsv"), StandardCharsets.UTF_8).contains("tt:d"), "");
        Files.writeString(dir.resolve("downloaded.txt"), "yt:old\n", StandardCharsets.UTF_8);
        DownloadQueue again = queue(dir, new FakeUi());
        again.load();
        T.eq("loaded", List.of("tt:d"), keys(again.jobsSnapshot()));
        T.check("historyLoaded", again.isDone("yt:old") && !again.isDone("tt:d"), "");
        T.check("notQueuedUntilStarted", again.queueSnapshot().isEmpty(), "");

        // removeFinished only touches finished rows
        again.removeFinished(j -> true);
        T.eq("waitingRowsStay", List.of("tt:d"), keys(again.jobsSnapshot()));

        T.done();
    }
}
