import instatray.core.Engine;
import instatray.core.Quality;
import instatray.core.Site;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.Arrays;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Properties;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.function.Consumer;

/**
 * What the user chose in Ajustes (and the tray's switches): read once from the store, kept in memory, each change
 * saved at once under its key and told to the listeners. The windows read and change it directly.
 * Not final: the previews override what would otherwise depend on the machine.
 */
class Prefs {
    /** Where the choices are kept: settings.properties for the app, nothing for previews. */
    interface Store {
        Properties load();

        /** value null: the key is removed. */
        void save(String key, String value);

        /** A choice that is not saved ("watching"); the front's store still passes it on to the back. */
        default void session(String key, String value) {
        }
    }

    static final Store DISK = new Store() {
        @Override
        public Properties load() {
            return Settings.load();
        }

        @Override
        public void save(String key, String value) {
            Settings.save(key, value);
        }
    };

    /** A store that forgets: starts from the given choices and saves nothing. */
    static Store memory(Properties start) {
        return new Store() {
            @Override
            public Properties load() {
                return start;
            }

            @Override
            public void save(String key, String value) {
            }
        };
    }

    private final Store store;
    private final List<Consumer<String>> listeners = new CopyOnWriteArrayList<>();

    /** The clipboard is watched. Not saved: every start watches. */
    private volatile boolean watching = true;
    private volatile boolean notifications;
    /** One subfolder per site (Videos/Instagram, Videos/YouTube…) instead of everything together. */
    private volatile boolean subfolders;
    /** Opt-in: pages no extractor knows go to yt-dlp's Generic extractor (embedded players, HLS, video tags). */
    private volatile boolean embeds;
    /** Descarga rápida: fragments in parallel (Fetch.FAST_FRAGMENTS). */
    private volatile boolean fast;
    private volatile int maxRetries;
    private volatile int retryDelaySec;
    /** Downloads window: the "Detalles" panel is open. */
    private volatile boolean detailsOpen;
    private volatile Path videosDir;
    /** Ajustes → Calidad: the general cap, and the sites that have their own (absent = the general one). */
    private volatile Quality quality;
    private final Map<Site, Quality> siteQualities = new ConcurrentHashMap<>();
    /** Sites turned off in Ajustes → Cookies ("site.<SITE>=off"): the watcher ignores their links. */
    private final Set<Site> sitesOff = ConcurrentHashMap.newKeySet();
    /** Cookie files picked in Ajustes → Cookies ("cookies.<SITE>"); they win over the ones in Downloads. */
    private final Map<Site, Path> chosenCookies = new ConcurrentHashMap<>();
    private volatile Lang.Choice language;
    private volatile Theme.Mode appearance;
    /** Ajustes → Inicio → "Cargar también la ventana": the back starts the front (hidden) with itself. */
    private volatile boolean frontAtStart;
    /** The window's list order. */
    private volatile JobQuery.Sort sort;

    Prefs(Store store) {
        this.store = store;
        read(store.load());
    }

    /** The front: the back's choices as they are now (from its state), without saving or passing anything on. */
    void refresh(Properties p) {
        read(p);
        watching = Boolean.parseBoolean(p.getProperty("watching", "true"));
    }

    private void read(Properties p) {
        notifications = Boolean.parseBoolean(p.getProperty("notifications", "true"));
        subfolders = Boolean.parseBoolean(p.getProperty("subfolders", "false"));
        embeds = Boolean.parseBoolean(p.getProperty("embeds", "false"));
        fast = Boolean.parseBoolean(p.getProperty("fast", "true"));
        detailsOpen = Boolean.parseBoolean(p.getProperty("details", "false"));
        maxRetries = Integer.parseInt(p.getProperty("maxRetries", "2"));
        retryDelaySec = Integer.parseInt(p.getProperty("retryDelaySec", "30"));
        videosDir = Paths.get(p.getProperty("videosDir", Platform.defaultVideosDir().toString()));
        quality = Quality.parse(p.getProperty("quality"));
        Map<Site, Quality> qualities = new java.util.EnumMap<>(Site.class);
        for (Site site : Site.values()) {
            String q = p.getProperty("quality." + site.name());
            if (q != null) qualities.put(site, Quality.parse(q));
        }
        siteQualities.keySet().retainAll(qualities.keySet());
        siteQualities.putAll(qualities);
        Set<Site> off = java.util.EnumSet.noneOf(Site.class);
        Map<Site, Path> chosen = new java.util.EnumMap<>(Site.class);
        for (Site site : Site.named()) {
            if ("off".equals(p.getProperty("site." + site.name()))) off.add(site);
            String file = p.getProperty("cookies." + site.name(), "");
            if (!file.isBlank()) chosen.put(site, Paths.get(file));
        }
        sitesOff.retainAll(off);
        sitesOff.addAll(off);
        chosenCookies.keySet().retainAll(chosen.keySet());
        chosenCookies.putAll(chosen);
        frontAtStart = Boolean.parseBoolean(p.getProperty("frontAtStart", "false"));
        sort = JobQuery.Sort.parse(p.getProperty("sort"));
        language = Lang.Choice.parse(p.getProperty("language", "system"));
        appearance = Theme.Mode.parse(p.getProperty("appearance", "system"));
    }

    /** Called after a change with the key that changed ("watching", "notifications", …), on the changing thread. */
    void onChange(Consumer<String> listener) {
        listeners.add(listener);
    }

    private void changed(String key, Object value) {
        if (value != SESSION_ONLY) store.save(key, value == null ? null : value.toString());
        else store.session(key, snapshot().getProperty(key));
        listeners.forEach(l -> l.accept(key));
    }

    private static final Object SESSION_ONLY = new Object();

    private static String onOff(boolean on) {
        return on ? "on" : "off";
    }

    // ---------------------------------------------------------------- switches

    boolean isWatching() {
        return watching;
    }

    void setWatching(boolean on) {
        watching = on;
        changed("watching", SESSION_ONLY);
    }

    boolean notifications() {
        return notifications;
    }

    void setNotifications(boolean on) {
        notifications = on;
        changed("notifications", on);
        Log.write("Notifications " + onOff(on));
    }

    boolean subfolders() {
        return subfolders;
    }

    void setSubfolders(boolean on) {
        subfolders = on;
        changed("subfolders", on);
        Log.write("Subfolders " + onOff(on));
    }

    boolean embeds() {
        return embeds;
    }

    void setEmbeds(boolean on) {
        embeds = on;
        changed("embeds", on);
        Log.write("Embedded-video pages " + onOff(on));
    }

    boolean fast() {
        return fast;
    }

    void setFast(boolean on) {
        fast = on;
        changed("fast", on);
    }

    boolean detailsOpen() {
        return detailsOpen;
    }

    void setDetailsOpen(boolean open) {
        detailsOpen = open;
        changed("details", open);
    }

    // ---------------------------------------------------------------- retries

    int maxRetries() {
        return maxRetries;
    }

    void setMaxRetries(int n) {
        maxRetries = n;
        changed("maxRetries", n);
    }

    int retryDelaySec() {
        return retryDelaySec;
    }

    void setRetryDelaySec(int sec) {
        retryDelaySec = sec;
        changed("retryDelaySec", sec);
    }

    // ---------------------------------------------------------------- quality

    Quality quality() {
        return quality;
    }

    void setQuality(Quality q) {
        quality = q;
        changed("quality", q.name());
    }

    /** The sites a quality applies to (yt-dlp's; gallery-dl takes the original file). */
    List<Site> qualitySites() {
        return Arrays.stream(Site.values()).filter(s -> s.engine() == Engine.YT_DLP).toList();
    }

    /** The site's own cap, null when it follows the general one. */
    Quality siteQuality(Site site) {
        return siteQualities.get(site);
    }

    /** q null: back to the general one. */
    void setSiteQuality(Site site, Quality q) {
        if (q == null) siteQualities.remove(site);
        else siteQualities.put(site, q);
        changed("quality." + site.name(), q == null ? null : q.name());
    }

    /** The cap a download of this site uses: its own, else the general one. */
    Quality qualityFor(Site site) {
        return siteQualities.getOrDefault(site, quality);
    }

    // ---------------------------------------------------------------- folder

    Path videosDir() {
        return videosDir;
    }

    void setVideosDir(Path chosen) {
        videosDir = chosen;
        changed("videosDir", chosen);
        Log.write("Videos folder -> " + chosen);
    }

    /** Folder for a site's videos. */
    Path outDir(Site site) {
        return subfolders ? videosDir.resolve(SiteNames.folderName(site)) : videosDir;
    }

    /** "Documentos/Videos" (+ "/<red social>" with subfolders). */
    String videosFolderLabel() {
        return Format.path(videosDir) + (subfolders ? "/" + Lang.t("<red social>") : "");
    }

    // ---------------------------------------------------------------- sites and their cookies

    boolean siteOn(Site site) {
        return !sitesOff.contains(site);
    }

    /** Off: the clipboard watcher ignores the site's links (with or without cookies); the window field still works. */
    void setSiteOn(Site site, boolean on) {
        if (on) sitesOff.remove(site);
        else sitesOff.add(site);
        changed("site." + site.name(), on ? null : "off");
        Log.write("Site " + site + (on ? " on" : " off"));
    }

    /** The cookie file picked for the site, or null: then the one in Downloads is used. */
    Path chosenCookies(Site site) {
        return chosenCookies.get(site);
    }

    /** file null: forgets the choice. */
    void setChosenCookies(Site site, Path file) {
        if (file == null) chosenCookies.remove(site);
        else chosenCookies.put(site, file);
        changed("cookies." + site.name(), file);
        Log.write("Cookies of " + site.name() + " -> " + (file == null ? "Downloads" : file));
    }

    // ---------------------------------------------------------------- look

    Lang.Choice language() {
        return language;
    }

    /** Saves the choice and applies it (Lang.set): every window and the tray menu relabel themselves. */
    void setLanguage(Lang.Choice choice) {
        language = choice;
        Lang.set(choice);
        changed("language", choice.name().toLowerCase(Locale.ROOT));
    }

    Theme.Mode appearance() {
        return appearance;
    }

    /** Saves the choice and applies it (Theme.setMode). */
    void setAppearance(Theme.Mode mode) {
        appearance = mode;
        Theme.setMode(mode);
        changed("appearance", mode.name().toLowerCase(Locale.ROOT));
    }

    // ---------------------------------------------------------------- the front (PROTOCOL.md: "prefs" and "set")

    boolean frontAtStart() {
        return frontAtStart;
    }

    void setFrontAtStart(boolean on) {
        frontAtStart = on;
        changed("frontAtStart", on);
    }

    JobQuery.Sort sort() {
        return sort;
    }

    void setSort(JobQuery.Sort s) {
        sort = s;
        changed("sort", s.name());
    }

    /** Every choice as settings.properties writes it ("watching" too, which is not saved). */
    Properties snapshot() {
        Properties p = new Properties();
        p.setProperty("watching", String.valueOf(watching));
        p.setProperty("notifications", String.valueOf(notifications));
        p.setProperty("subfolders", String.valueOf(subfolders));
        p.setProperty("embeds", String.valueOf(embeds));
        p.setProperty("fast", String.valueOf(fast));
        p.setProperty("details", String.valueOf(detailsOpen));
        p.setProperty("maxRetries", String.valueOf(maxRetries));
        p.setProperty("retryDelaySec", String.valueOf(retryDelaySec));
        p.setProperty("videosDir", videosDir.toString());
        p.setProperty("quality", quality.name());
        siteQualities.forEach((site, q) -> p.setProperty("quality." + site.name(), q.name()));
        for (Site site : sitesOff) p.setProperty("site." + site.name(), "off");
        chosenCookies.forEach((site, file) -> p.setProperty("cookies." + site.name(), file.toString()));
        p.setProperty("language", language.name().toLowerCase(Locale.ROOT));
        p.setProperty("appearance", appearance.name().toLowerCase(Locale.ROOT));
        p.setProperty("frontAtStart", String.valueOf(frontAtStart));
        p.setProperty("sort", sort.name());
        return p;
    }

    /**
     * The back: a choice the front made (its "set"), in settings.properties form; value null = removed. Goes through
     * the setter, so it is saved, logged and told to the listeners (the tray menu) as if made here. Unknown keys are
     * ignored (a newer front).
     */
    void apply(String key, String value) {
        try {
            boolean on = Boolean.parseBoolean(value);
            switch (key) {
                case "watching" -> setWatching(on);
                case "notifications" -> setNotifications(on);
                case "subfolders" -> setSubfolders(on);
                case "embeds" -> setEmbeds(on);
                case "fast" -> setFast(on);
                case "details" -> setDetailsOpen(on);
                case "maxRetries" -> setMaxRetries(Integer.parseInt(value));
                case "retryDelaySec" -> setRetryDelaySec(Integer.parseInt(value));
                case "videosDir" -> {
                    if (value != null && !value.isBlank()) setVideosDir(Paths.get(value));
                }
                case "quality" -> setQuality(Quality.parse(value));
                case "language" -> setLanguage(Lang.Choice.parse(value));
                case "appearance" -> setAppearance(Theme.Mode.parse(value));
                case "frontAtStart" -> setFrontAtStart(on);
                case "sort" -> setSort(JobQuery.Sort.parse(value));
                default -> {
                    int dot = key.indexOf('.');
                    Site site = dot < 0 ? null : Wire.site(key.substring(dot + 1));
                    if (site == null) return;
                    switch (key.substring(0, dot)) {
                        case "quality" -> setSiteQuality(site, value == null ? null : Quality.parse(value));
                        case "site" -> setSiteOn(site, !"off".equals(value));
                        case "cookies" -> setChosenCookies(site, value == null || value.isBlank() ? null : Paths.get(value));
                        default -> {
                        }
                    }
                }
            }
        } catch (NumberFormatException ignored) {
        }
    }

    /** At startup: the saved language and theme take effect. */
    void applyLook() {
        Lang.set(language);
        Theme.setMode(appearance); // LIGHT/DARK apply at once
    }
}
