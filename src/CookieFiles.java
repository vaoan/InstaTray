import instatray.core.Cookies;
import instatray.core.Link;
import instatray.core.Site;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/**
 * Which cookie file each site uses: the one picked in Ajustes → Cookies while it still exists, else the newest one
 * in Downloads that names the site. Never call it on the EDT: the first look into Downloads triggers the macOS
 * privacy prompt and would block the windows.
 */
final class CookieFiles {
    private final Prefs prefs;
    private final Path downloads;

    CookieFiles(Prefs prefs, Path downloads) {
        this.prefs = prefs;
        this.downloads = downloads;
    }

    Path downloads() {
        return downloads;
    }

    /** The file picked for the site in Ajustes, while it still exists; null otherwise. */
    Path chosen(Site site) {
        Path chosen = prefs.chosenCookies(site);
        return chosen != null && Files.isRegularFile(chosen) ? chosen : null;
    }

    /** The site's cookies; null when none. */
    Path of(Site site) {
        Path chosen = chosen(site);
        return chosen != null ? chosen : Cookies.find(downloads, site);
    }

    /** Like of(Site), for a link (catch-all sites go by the link's domain and have no file of their own). */
    Path of(Link link) {
        Path chosen = link.site().isCatchAll() ? null : chosen(link.site());
        return chosen != null ? chosen : Cookies.forLink(downloads, link);
    }

    /** One row per named site for Ajustes → Cookies. */
    List<SetupHost.CookieRow> rows() {
        List<SetupHost.CookieRow> rows = new ArrayList<>();
        for (Site site : Site.named()) {
            rows.add(new SetupHost.CookieRow(site, SiteNames.display(site), of(site), chosen(site) != null, prefs.siteOn(site)));
        }
        return rows;
    }

    /** "Cookies: Instagram, YouTube" */
    String summary() {
        List<String> with = new ArrayList<>();
        for (Site site : Site.named()) {
            if (of(site) != null) with.add(SiteNames.display(site));
        }
        return with.isEmpty() ? Lang.t("Cookies: ninguna en Descargas") : Lang.f("Cookies: %s", String.join(", ", with));
    }
}
