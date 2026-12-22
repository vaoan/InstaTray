import java.util.List;
import java.util.function.Predicate;

/** The download list as the windows see it: what is running, what waits, what finished, and what can be done to each. */
interface QueueHost {

    /** What is downloading now followed by what waits, in order. */
    List<Job> queueSnapshot();

    List<Job> finishedSnapshot();

    /** The queue is on hold while the download tools are being installed or replaced. */
    boolean toolsBusy();

    /** delta -1 = up, +1 = down, Integer.MIN_VALUE = to the top. */
    void move(Job job, int delta);

    void cancel(Job job);

    /** Cancels the download in progress and takes the waiting ones out of the list. */
    void cancelAll();

    void retry(Job job);

    /** Takes a waiting or finished job out of the list; the download in progress is never removed. */
    void remove(Job job);

    void removeFinished(Predicate<Job> which);

    boolean isPaused();

    void setPaused(boolean on);

    /** Re-checks off the EDT whether finished downloads' files are still there (Job.missing, Job.bytes). */
    void checkFiles();

    /**
     * Deletes the download's files for good (not to the Trash), and the "Ver" link to them, so the space is freed.
     * The row stays in the list, shown as gone (Reintentar downloads it again).
     */
    void deleteFiles(Job job);

    /** Deletes the download's files and downloads the link again with the current settings (quality included). */
    void redownload(Job job);
}
