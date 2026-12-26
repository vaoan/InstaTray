import instatray.core.Link;
import instatray.core.Site;
public class JobTsvTest {
    public static void main(String[] args) {
        Link link = new Link(Site.YOUTUBE, "yt:abc", "https://youtu.be/abc");

        Job job = new Job(link, 1_700_000_000_000L);
        job.status = Job.Status.DONE;
        job.title = "Pan casero";
        T.eq("titleRoundTrips", "Pan casero", Job.fromLine(job.toLine()).title);

        job.title = "a\tb\nc";
        T.eq("titleWithTabsRoundTrips", "a b c", Job.fromLine(job.toLine()).title);
        T.eq("titleWithTabsRoundTrips columns", 10, job.toLine().split("\t", -1).length);
        job.published = "20261220";
        T.eq("publishedRoundTrips", "20261220", Job.fromLine(job.toLine()).published);

        // lines written before the title column existed
        String seven = "1700000000000\tyt:abc\thttps://youtu.be/abc\tYOUTUBE\tDONE\t\t/v/a.mp4";
        String eight = seven + "\thttps://page.example/x";
        Job old7 = Job.fromLine(seven), old8 = Job.fromLine(eight);
        T.check("oldLinesStillLoad", old7 != null && old8 != null && old7.title.isEmpty() && old8.title.isEmpty()
                && "https://page.example/x".equals(old8.page), "7=" + old7 + " 8=" + old8);
        T.done();
    }
}
