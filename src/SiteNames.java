import instatray.core.Link;
import instatray.core.Links;
import instatray.core.Site;

/** How sites are called on screen and on disk. The library's labels are English/tool words; these are the app's. */
final class SiteNames {
    private SiteNames() {
    }

    /** A site's name in the current language (only the catch-alls have Spanish names). */
    static String display(Site site) {
        return Lang.t(folderName(site));
    }

    /**
     * Spanish name of a site: its subfolder on disk (never changes with the language) and the key of its English
     * name. Only the catch-alls differ from the library's label.
     */
    static String folderName(Site site) {
        return switch (site) {
            case OTHER, OTHER_GALLERY -> Lang.key("Otros sitios");
            case EMBED -> Lang.key("Video embebido");
            default -> site.label();
        };
    }

    /** What the user sees as a link's site: its name, or the extractor/category name for catch-alls. */
    static String label(Link link) {
        String name = link.libraryName();
        return name != null ? name : display(link.site());
    }

    /** "YouTube dQw4w9WgXcQ": a download in status lines and notifications. */
    static String jobName(Link link) {
        return label(link) + " " + Links.shortKey(link.key());
    }

    /** Where the user should export cookies from, as shown in messages. */
    static String cookieSource(Link link) {
        return link.site().isCatchAll() ? Links.baseDomain(Links.host(link.url())) : display(link.site());
    }
}
