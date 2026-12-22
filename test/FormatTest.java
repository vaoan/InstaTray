import instatray.core.Link;
import instatray.core.Site;

public class FormatTest {
    public static void main(String[] args) {
        T.eq("kb", "512 KB", Format.bytes(512 * 1024));
        T.eq("mb", "12.0 MB", Format.bytes(12_582_912));
        T.eq("gb", "1.50 GB", Format.bytes(1.5 * 1024 * 1024 * 1024));

        T.eq("shortStays", "corto", Format.shorten("corto", 10));
        T.eq("longIsCut", "un título…", Format.shorten("un título larguísimo", 10));

        T.eq("inDocuments", "Documentos/Videos", Format.path(Platform.HOME.resolve("Documents").resolve("Videos")));
        T.eq("elsewhere", Platform.HOME.getRoot().resolve("otra").toString(), Format.path(Platform.HOME.getRoot().resolve("otra")));

        String found = Format.found("Generic · hls-1080 · m3u8_native · 1920x1080 · 734003200 · https://cdn.example/v.m3u8");
        T.eq("found", "Encontrado por Generic: formato hls-1080, HLS (fragmentos .ts/.m4s), 1920x1080, 700.0 MB\n"
                + "  origen: https://cdn.example/v.m3u8", found);
        T.check("foundUnknowns", Format.found("Generic · mp4 · https · NA · NA · https://x/v.mp4")
                .contains("archivo directo por HTTP, resolución desconocida, tamaño desconocido"), "");
        T.eq("foundOdd", "Encontrado: algo raro", Format.found("algo raro"));

        // names: the library's label, except the catch-alls, which show the extractor that took the link
        T.eq("named", "YouTube", SiteNames.display(Site.YOUTUBE));
        T.eq("catchAllFolder", "Otros sitios", SiteNames.folderName(Site.OTHER));
        T.eq("embedFolder", "Video embebido", SiteNames.folderName(Site.EMBED));
        Link yt = new Link(Site.YOUTUBE, "yt:abc", "https://www.youtube.com/watch?v=abc");
        Link other = new Link(Site.OTHER, "ytdl:Vimeo:123", "https://vimeo.com/123");
        T.eq("label", "YouTube", SiteNames.label(yt));
        T.eq("catchAllLabel", "Vimeo", SiteNames.label(other));
        T.eq("jobName", "YouTube abc", SiteNames.jobName(yt));
        T.eq("cookiesFromSite", "YouTube", SiteNames.cookieSource(yt));
        T.eq("cookiesFromDomain", "vimeo.com", SiteNames.cookieSource(other));

        T.done();
    }
}
