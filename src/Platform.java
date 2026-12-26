import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * What differs between macOS and Windows for the window: folders, how to open things, the system appearance.
 * Everything takes the OS as an argument so both sides are testable on either system; the no-argument shortcuts use
 * the running OS. Finding and installing the download tools is the back's (back/app/src/platform.rs, toolsetup.rs).
 */
final class Platform {

    private Platform() {
    }

    static final boolean WINDOWS = isWindows(System.getProperty("os.name", ""));
    static final Path HOME = Paths.get(System.getProperty("user.home"));

    static boolean isWindows(String osName) {
        return osName.toLowerCase(Locale.ROOT).startsWith("windows");
    }

    // ---------------------------------------------------------------- folders

    /** Settings, history, log: ~/Library/Application Support/InstaTray or %APPDATA%\InstaTray. */
    static Path stateDir(boolean windows, Path home, Map<String, String> env) {
        if (!windows) return home.resolve("Library/Application Support/InstaTray");
        String appData = env.get("APPDATA");
        return (appData != null ? Paths.get(appData) : home.resolve("AppData").resolve("Roaming")).resolve("InstaTray");
    }

    static Path stateDir() {
        return stateDir(WINDOWS, HOME, System.getenv());
    }

    /** macOS: ~/Documents/Videos (as always). Windows: the user's Videos folder, in its own InstaTray subfolder. */
    static Path defaultVideosDir(boolean windows, Path home) {
        return windows ? home.resolve("Videos").resolve("InstaTray") : home.resolve("Documents").resolve("Videos");
    }

    static Path defaultVideosDir() {
        return defaultVideosDir(WINDOWS, HOME);
    }

    /** The registry value that holds the Downloads folder (Windows lets the user move it to another drive). */
    static List<String> downloadsQuery() {
        return List.of("reg", "query", "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders",
                "/v", "{374DE290-123F-4565-9164-39C4925E467B}");
    }

    /**
     * `reg query` prints "{374DE290-…}    REG_EXPAND_SZ    %USERPROFILE%\Downloads" (or a full path such as
     * "Z:\Downloads"). The folder with its %VARIABLES% replaced; null when the value isn't there.
     */
    static String parseWindowsDownloads(String regOutput, Map<String, String> env) {
        for (String line : regOutput.split("\\R")) {
            int type = line.indexOf("REG_EXPAND_SZ");
            int skip = "REG_EXPAND_SZ".length();
            if (type < 0) {
                type = line.indexOf("REG_SZ");
                skip = "REG_SZ".length();
            }
            if (type < 0 || !line.strip().startsWith("{374DE290")) continue;
            String value = line.substring(type + skip).strip();
            for (Map.Entry<String, String> e : env.entrySet()) {
                value = value.replaceAll("(?i)" + java.util.regex.Pattern.quote("%" + e.getKey() + "%"),
                        java.util.regex.Matcher.quoteReplacement(e.getValue()));
            }
            return value.isEmpty() || value.contains("%") ? null : value;
        }
        return null;
    }

    /** Where the browser saves the cookie exports: ~/Downloads, or wherever Windows says Downloads is. */
    static Path downloadsDir() {
        Path fallback = HOME.resolve("Downloads");
        if (!WINDOWS) return fallback;
        try {
            Proc.Output query = Proc.run(downloadsQuery(), Map.of(), java.nio.charset.Charset.defaultCharset());
            String dir = query.ok() ? parseWindowsDownloads(query.text(), System.getenv()) : null;
            if (dir != null && Files.isDirectory(Paths.get(dir))) return Paths.get(dir);
        } catch (IOException | RuntimeException e) { // no reg.exe, odd path: the usual folder
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
        return fallback;
    }

    // ---------------------------------------------------------------- tool output

    /** "/Users/x/a.mp4", "C:\Users\x\a.mp4" or "\\server\share\a.mp4": a full file path printed by a tool. */
    static boolean isAbsolutePath(String s) {
        return instatray.core.Fetch.isAbsolutePath(s);
    }

    // ---------------------------------------------------------------- appearance

    /** `reg query …\Personalize /v AppsUseLightTheme` prints "AppsUseLightTheme    REG_DWORD    0x0" in dark mode. */
    static boolean parseWindowsDark(String regOutput) {
        for (String line : regOutput.split("\\R")) {
            String t = line.strip();
            if (!t.startsWith("AppsUseLightTheme")) continue;
            String[] parts = t.split("\\s+");
            return parts.length >= 3 && parts[parts.length - 1].equalsIgnoreCase("0x0");
        }
        return false;
    }

    static List<String> darkModeQuery(boolean windows) {
        return windows
                ? List.of("reg", "query", "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
                "/v", "AppsUseLightTheme")
                : List.of("defaults", "read", "-g", "AppleInterfaceStyle");
    }

    // ---------------------------------------------------------------- opening things

    /**
     * Shows the file selected in Finder / Explorer. Explorer wants only the path in quotes, after "/select,". As
     * one argument Java would quote all of it when the path has a space (a "My Videos" folder), which Explorer
     * doesn't understand: it opened Documents instead. So the path goes as its own argument, already quoted (Java
     * leaves those alone; a comma needs the quotes too), with backslashes only.
     */
    static List<String> revealCommand(boolean windows, String file) {
        return windows ? List.of("explorer.exe", "/select,", '"' + file.replace('/', '\\') + '"')
                : List.of("open", "-R", file);
    }

    /** Opens a file, a folder or a web address with its default app (macOS; Windows uses java.awt.Desktop). */
    static List<String> openCommand(String target) {
        return List.of("open", target);
    }

    /** "Mostrar en Finder" / "Mostrar en carpeta" (fits the button column; "…en el Explorador" did not). */
    static String revealLabel(boolean windows) {
        return windows ? Lang.key("Mostrar en carpeta") : Lang.key("Mostrar en Finder"); // Spanish key
    }

    // ---------------------------------------------------------------- Windows installs

}
