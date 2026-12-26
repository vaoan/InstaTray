import instatray.core.Link;
import instatray.core.Site;
import java.util.List;

public class DownloadsWindowTest {
    static Job job(String id, Job.Status status) {
        Job j = new Job(new Link(Site.YOUTUBE, "yt:" + id, "https://youtu.be/" + id), System.currentTimeMillis());
        j.status = status;
        return j;
    }

    /** What the window does: the back's filter (here JobQuery with no search) decides the shown rows. */
    static void reload(JobRows rows, List<Job> ordered, JobView.Filter f) {
        rows.reload(ordered, JobQuery.run(f, "", JobQuery.Sort.NEWEST, ordered, System.currentTimeMillis(),
                java.time.ZoneId.systemDefault()).shown(), f);
    }

    public static void main(String[] args) {
        Job dl = job("a", Job.Status.DOWNLOADING), q = job("b", Job.Status.QUEUED);

        JobRows rows = new JobRows();
        reload(rows, List.of(dl, q), JobView.Filter.ALL);
        rows.list.setSelectedIndex(0);
        dl.status = Job.Status.DONE; // finishes: now listed after the queued one
        reload(rows, List.of(q, dl), JobView.Filter.ALL);
        T.check("selectionSurvivesReload", rows.list.getSelectedValue() == dl && rows.list.getSelectedIndex() == 1,
                "selected " + rows.list.getSelectedValuesList());

        Job dl2 = job("c", Job.Status.DOWNLOADING), other = job("d", Job.Status.DOWNLOADING);
        reload(rows, List.of(dl2, other), JobView.Filter.DOWNLOADING);
        rows.list.setSelectedIndex(0);
        dl2.status = Job.Status.DONE; // leaves the "Descargando" filter
        reload(rows, List.of(other, dl2), JobView.Filter.DOWNLOADING);
        T.check("selectionDropsWhenFilteredOut", rows.list.isSelectionEmpty() && rows.model.size() == 1,
                "selected " + rows.list.getSelectedValuesList() + " size " + rows.model.size());

        reload(rows, List.of(dl, q), JobView.Filter.FAILED);
        T.check("filterApplied", rows.model.isEmpty(), "size " + rows.model.size());
        T.done();
    }
}
