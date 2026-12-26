import instatray.core.Link;
import instatray.core.Site;

public class FormatTest {
    public static void main(String[] args) {
        T.eq("kb", "512 KB", Format.bytes(512 * 1024));
        T.eq("mb", "12.0 MB", Format.bytes(12_582_912));
        T.eq("gb", "1.50 GB", Format.bytes(1.5 * 1024 * 1024 * 1024));

        T.eq("inDocuments", "Documentos/Videos", Format.path(Platform.HOME.resolve("Documents").resolve("Videos")));
        T.eq("elsewhere", Platform.HOME.getRoot().resolve("otra").toString(), Format.path(Platform.HOME.getRoot().resolve("otra")));

        // names: the library's label, except the catch-alls, which show the extractor that took the link
        T.eq("named", "YouTube", SiteNames.display(Site.YOUTUBE));
        T.eq("catchAllFolder", "Otros sitios", SiteNames.folderName(Site.OTHER));
        T.eq("embedFolder", "Video embebido", SiteNames.folderName(Site.EMBED));
        Link yt = new Link(Site.YOUTUBE, "yt:abc", "https://www.youtube.com/watch?v=abc");
        Link other = new Link(Site.OTHER, "ytdl:Vimeo:123", "https://vimeo.com/123");
        T.eq("label", "YouTube", SiteNames.label(yt));
        T.eq("catchAllLabel", "Vimeo", SiteNames.label(other));

        T.done();
    }
}
