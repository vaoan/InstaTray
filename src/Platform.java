import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.stream.Stream;

/**
 * What differs between macOS and Windows: folders, where the download tools live, how to open things.
 * Everything takes the OS as an argument so both sides are testable on either system; the no-argument
 * shortcuts use the running OS.
 *
 * <p>macOS: tools from Homebrew. Windows: Java, Python, ffmpeg and deno from winget; yt-dlp and gallery-dl in the
 * app's own Python venv (the catch-all probes import their Python packages, which the standalone .exe builds don't
 * allow).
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

    /** Windows only: %LOCALAPPDATA%\InstaTray (the tools venv lives in "tools"); null on macOS. */
    static Path localDir(boolean windows, Path home, Map<String, String> env) {
        if (!windows) return null;
        String local = env.get("LOCALAPPDATA");
        return (local != null ? Paths.get(local) : home.resolve("AppData").resolve("Local")).resolve("InstaTray");
    }

    /** The venv holding yt-dlp and gallery-dl on Windows; null on macOS. */
    static Path venv(boolean windows, Path home, Map<String, String> env) {
        Path local = localDir(windows, home, env);
        return local == null ? null : local.resolve("tools");
    }

    static Path venv() {
        return venv(WINDOWS, HOME, System.getenv());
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

    // ---------------------------------------------------------------- finding the tools

    private static final String[] MAC_BIN_DIRS = {"/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"};

    /**
     * Where to look for a tool, in order. A .app started from Finder has a minimal PATH, so macOS lists them
     * explicitly; Windows checks the venv, winget's links, scoop, then PATH.
     */
    static List<Path> binDirs(boolean windows, Path home, Map<String, String> env) {
        List<Path> dirs = new ArrayList<>();
        if (!windows) {
            for (String d : MAC_BIN_DIRS) dirs.add(Paths.get(d));
            return dirs;
        }
        dirs.add(venv(true, home, env).resolve("Scripts"));
        Path local = localDir(true, home, env).getParent(); // %LOCALAPPDATA%
        dirs.add(local.resolve("Microsoft").resolve("WinGet").resolve("Links"));
        dirs.add(home.resolve("scoop").resolve("shims"));
        String path = env.getOrDefault("PATH", env.getOrDefault("Path", ""));
        for (String d : path.split(";")) {
            if (d.isBlank()) continue;
            try {
                dirs.add(Paths.get(d.strip().replace("\"", "")));
            } catch (Exception ignored) { // malformed PATH entry
            }
        }
        return dirs;
    }

    static List<Path> binDirs() {
        List<Path> dirs = binDirs(WINDOWS, HOME, System.getenv());
        if (WINDOWS) {
            Path local = localDir(true, HOME, System.getenv()).getParent();
            dirs.addAll(wingetPackageDirs(local.resolve("Microsoft").resolve("WinGet").resolve("Packages")));
        }
        return dirs;
    }

    /**
     * The folders of winget's portable packages (ffmpeg, deno) that hold a program. winget links them from
     * WinGet\Links only when it may create symbolic links (administrator or developer mode); otherwise it adds each
     * package's folder to the user's PATH, which a program already running (the installer, this app) doesn't see.
     */
    static List<Path> wingetPackageDirs(Path packages) {
        List<Path> dirs = new ArrayList<>();
        if (!Files.isDirectory(packages)) return dirs;
        try (Stream<Path> files = Files.walk(packages, 4)) { // Packages\<package>\<build>\bin\ffmpeg.exe
            files.filter(p -> p.getFileName().toString().toLowerCase(Locale.ROOT).endsWith(".exe"))
                    .map(Path::getParent).distinct().sorted().forEach(dirs::add);
        } catch (IOException | UncheckedIOException ignored) { // unreadable folder: the tools count as missing
        }
        return dirs;
    }

    /** File names a tool can have: "yt-dlp" on macOS; yt-dlp.exe / .cmd / .bat on Windows. */
    static List<String> exeNames(boolean windows, String tool) {
        return windows ? List.of(tool + ".exe", tool + ".cmd", tool + ".bat") : List.of(tool);
    }

    /** The PATH handed to yt-dlp (it finds ffmpeg and deno through it). */
    static String pathEnv(List<Path> dirs, boolean windows) {
        List<String> parts = new ArrayList<>();
        for (Path d : dirs) parts.add(d.toString());
        return String.join(windows ? ";" : ":", parts);
    }

    /**
     * Python installs that can create the venv (Windows), newest first. The python.exe under WindowsApps is only a
     * Microsoft Store shortcut, so it is never used.
     */
    static List<Path> pythonCandidates(Path home, Map<String, String> env) {
        List<Path> found = new ArrayList<>();
        Path local = localDir(true, home, env).getParent();
        String pf = env.getOrDefault("ProgramFiles", "C:\\Program Files");
        for (Path base : List.of(local.resolve("Programs").resolve("Python"), Paths.get(pf))) {
            for (int minor = 14; minor >= 9; minor--) found.add(base.resolve("Python3" + minor).resolve("python.exe"));
        }
        return found;
    }

    /** The venv's interpreter (Windows): the probes run with it. */
    static Path venvPython(Path venv) {
        return venv.resolve("Scripts").resolve("python.exe");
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

    /** Text to put between the quotes of an AppleScript string (osascript -e): backslashes and quotes escaped. */
    static String appleScriptText(String s) {
        return s == null ? "" : s.replace("\\", "\\\\").replace("\"", "\\\"");
    }

    /** Opens a file, a folder or a web address with its default app (macOS; Windows uses java.awt.Desktop). */
    static List<String> openCommand(String target) {
        return List.of("open", target);
    }

    /** A visible console running a command and staying open (the Pixiv login). */
    static List<String> consoleCommand(boolean windows, String title, String... command) {
        if (!windows) throw new IllegalArgumentException("macOS uses Terminal via osascript");
        List<String> cmd = new ArrayList<>(List.of("cmd.exe", "/c", "start", title, "cmd.exe", "/k"));
        cmd.addAll(List.of(command));
        return cmd;
    }

    /** "Mostrar en Finder" / "Mostrar en carpeta" (fits the button column; "…en el Explorador" did not). */
    static String revealLabel(boolean windows) {
        return windows ? Lang.key("Mostrar en carpeta") : Lang.key("Mostrar en Finder"); // Spanish key
    }

    // ---------------------------------------------------------------- Windows installs

    /** winget package of each tool that winget installs (yt-dlp and gallery-dl go in the venv with pip). */
    static String wingetId(String tool) {
        return switch (tool) {
            case "ffmpeg" -> "Gyan.FFmpeg";
            case "deno" -> "DenoLand.Deno";
            case "python" -> "Python.Python.3.12";
            default -> null;
        };
    }

    /** Tools that live in the venv on Windows. */
    static boolean inVenv(String tool) {
        return tool.equals("yt-dlp") || tool.equals("gallery-dl");
    }

    static List<String> wingetInstall(String winget, String id) {
        return List.of(winget, "install", "--id", id, "-e", "--silent", "--disable-interactivity",
                "--accept-source-agreements", "--accept-package-agreements");
    }

    static List<String> wingetUpgrade(String winget, String id) {
        return List.of(winget, "upgrade", "--id", id, "-e", "--silent", "--disable-interactivity",
                "--accept-source-agreements", "--accept-package-agreements");
    }

    /**
     * yt-dlp is installed as "yt-dlp[default]": the extra brings yt-dlp-ejs, the scripts that solve YouTube's JS
     * challenges with deno. Without it YouTube offers only storyboards ("Requested format is not available").
     */
    static List<String> pipInstall(Path venv, boolean upgrade, List<String> packages) {
        List<String> cmd = new ArrayList<>(List.of(venvPython(venv).toString(), "-m", "pip", "install",
                "--disable-pip-version-check", "--quiet"));
        if (upgrade) cmd.add("--upgrade");
        for (String p : packages) cmd.add(p.equals("yt-dlp") ? "yt-dlp[default]" : p);
        return cmd;
    }
}
