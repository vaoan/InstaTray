import instatray.core.Quality;
import instatray.core.Site;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Properties;

public class PrefsTest {
    /** Keeps what was saved, in order ("<removed>" for a removed key). */
    static final class Recorder implements Prefs.Store {
        final Properties start = new Properties();
        final Map<String, String> saved = new LinkedHashMap<>();

        @Override
        public Properties load() {
            return start;
        }

        @Override
        public void save(String key, String value) {
            saved.put(key, value == null ? "<removed>" : value);
        }
    }

    public static void main(String[] args) {
        Log.to(null);

        // nothing saved yet: the defaults
        Prefs fresh = new Prefs(new Recorder());
        T.check("defaultSwitches", fresh.isWatching() && fresh.notifications() && fresh.fast() && !fresh.subfolders()
                && !fresh.embeds() && !fresh.detailsOpen(), "");
        T.eq("defaultRetries", List.of(2, 30), List.of(fresh.maxRetries(), fresh.retryDelaySec()));
        T.eq("defaultQuality", Quality.BEST, fresh.quality());
        T.eq("defaultFolder", Platform.defaultVideosDir(), fresh.videosDir());
        T.eq("defaultLook", List.of(Lang.Choice.SYSTEM, Theme.Mode.SYSTEM), List.of(fresh.language(), fresh.appearance()));
        T.check("everySiteOn", Site.named().stream().allMatch(fresh::siteOn), "");

        // what settings.properties holds is what the app starts with
        Recorder store = new Recorder();
        Path videos = Paths.get("videos").toAbsolutePath(), cookieFile = Paths.get("yt.txt").toAbsolutePath();
        store.start.setProperty("notifications", "false");
        store.start.setProperty("subfolders", "true");
        store.start.setProperty("maxRetries", "5");
        store.start.setProperty("videosDir", videos.toString());
        store.start.setProperty("quality", "P1080");
        store.start.setProperty("quality.YOUTUBE", "P720");
        store.start.setProperty("site.TIKTOK", "off");
        store.start.setProperty("cookies.YOUTUBE", cookieFile.toString());
        Prefs p = new Prefs(store);
        T.check("loaded", !p.notifications() && p.subfolders() && p.maxRetries() == 5, "");
        T.eq("loadedFolder", videos, p.videosDir());
        T.eq("generalCap", Quality.P1080, p.qualityFor(Site.INSTAGRAM));
        T.eq("siteCap", Quality.P720, p.qualityFor(Site.YOUTUBE));
        T.eq("siteCapAlone", Quality.P720, p.siteQuality(Site.YOUTUBE));
        T.eq("noSiteCap", null, p.siteQuality(Site.INSTAGRAM));
        T.check("siteOff", !p.siteOn(Site.TIKTOK) && p.siteOn(Site.YOUTUBE), "");
        T.eq("chosenCookies", cookieFile, p.chosenCookies(Site.YOUTUBE));
        T.eq("subfolderPerSite", videos.resolve("YouTube"), p.outDir(Site.YOUTUBE));
        T.eq("catchAllFolder", videos.resolve("Otros sitios"), p.outDir(Site.OTHER));

        // every change is saved under its key and told to the listeners
        List<String> told = new ArrayList<>();
        p.onChange(told::add);
        p.setSubfolders(false);
        p.setEmbeds(true);
        p.setMaxRetries(0);
        p.setRetryDelaySec(300);
        p.setQuality(Quality.P480);
        p.setSiteQuality(Site.YOUTUBE, null);
        p.setSiteQuality(Site.TWITCH, Quality.P360);
        p.setSiteOn(Site.TIKTOK, true);
        p.setSiteOn(Site.X, false);
        p.setChosenCookies(Site.YOUTUBE, null);
        p.setDetailsOpen(true);
        p.setFast(false);
        p.setNotifications(true);
        Map<String, String> expected = new LinkedHashMap<>();
        expected.put("subfolders", "false");
        expected.put("embeds", "true");
        expected.put("maxRetries", "0");
        expected.put("retryDelaySec", "300");
        expected.put("quality", "P480");
        expected.put("quality.YOUTUBE", "<removed>");
        expected.put("quality.TWITCH", "P360");
        expected.put("site.TIKTOK", "<removed>");
        expected.put("site.X", "off");
        expected.put("cookies.YOUTUBE", "<removed>");
        expected.put("details", "true");
        expected.put("fast", "false");
        expected.put("notifications", "true");
        T.eq("saved", expected, store.saved);
        T.eq("told", new ArrayList<>(expected.keySet()), told);
        T.eq("oneFolder", videos, p.outDir(Site.YOUTUBE));
        T.eq("backToGeneral", Quality.P480, p.qualityFor(Site.YOUTUBE));
        T.check("sitesFlipped", p.siteOn(Site.TIKTOK) && !p.siteOn(Site.X), "");
        T.eq("cookiesForgotten", null, p.chosenCookies(Site.YOUTUBE));

        // the clipboard switch lasts for the session only
        store.saved.clear();
        told.clear();
        p.setWatching(false);
        T.check("watchingNotSaved", !p.isWatching() && store.saved.isEmpty(), "saved " + store.saved);
        T.eq("watchingTold", List.of("watching"), told);

        T.done();
    }
}
