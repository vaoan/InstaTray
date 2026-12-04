import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * "Abrir al iniciar sesión" (Ajustes): whether the system opens InstaTray at login, and from which copy.
 * Windows: a shortcut in the Startup folder (what install.ps1 creates); entries left by other copies are found in
 * that folder and in the registry's Run key. macOS: a LaunchAgent that opens the .app (login items added by hand
 * in System Settings can't be read without the Automation permission, so they are not looked at).
 * Turning it on leaves exactly one entry, for the copy that is running; off removes every entry.
 * The parsing and the texts of the entries are pure (AutostartTest); only current/enable/disable touch the system.
 */
final class Autostart {
    private Autostart() {
    }

    /** OTHER: the system opens InstaTray, but another copy (or also another copy). */
    enum State { OFF, ON, OTHER, UNAVAILABLE }

    /** other: the copy opened instead of this one (OTHER only), as a path to show. */
    record Status(State state, String other) {
    }

    /** kind: "lnk" (id = the shortcut file), "run" (id = the registry value) or "agent" (id = the plist file). */
    record Entry(String kind, String id, String command) {
    }

    static final String RUN_KEY = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    static final String AGENT = "local.instatray.plist";

    // ---------------------------------------------------------------- pure

    /** Prints "lnk<TAB>file<TAB>target arguments" per Startup shortcut and "run<TAB>name<TAB>command" per Run value. */
    static List<String> windowsListCommand() {
        return powershell("[Console]::OutputEncoding = [Text.Encoding]::UTF8; $ErrorActionPreference = 'SilentlyContinue'; "
                + "$sh = New-Object -ComObject WScript.Shell; "
                + "Get-ChildItem ([Environment]::GetFolderPath('Startup')) -Filter *.lnk | ForEach-Object { "
                + "$s = $sh.CreateShortcut($_.FullName); \"lnk`t$($_.FullName)`t$($s.TargetPath) $($s.Arguments)\" }; "
                + "$k = Get-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run'; "
                + "if ($k) { $k.PSObject.Properties | Where-Object { $_.Name -notlike 'PS*' } | ForEach-Object { "
                + "\"run`t$($_.Name)`t$($_.Value)\" } }");
    }

    /** Creates Startup\InstaTray.lnk from the IT_EXE / IT_JAR / IT_ICO environment variables (no quoting issues). */
    static List<String> windowsCreateCommand() {
        return powershell("$s = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path "
                + "([Environment]::GetFolderPath('Startup')) 'InstaTray.lnk')); $s.TargetPath = $env:IT_EXE; "
                + "$s.Arguments = '-jar \"' + $env:IT_JAR + '\"'; $s.WorkingDirectory = (Split-Path $env:IT_JAR); "
                + "if (Test-Path $env:IT_ICO) { $s.IconLocation = $env:IT_ICO }; $s.Save()");
    }

    /** The script goes base64-encoded: Java's quoting of an argument with quotes inside would break it. */
    private static List<String> powershell(String script) {
        String encoded = java.util.Base64.getEncoder().encodeToString(script.getBytes(StandardCharsets.UTF_16LE));
        return List.of("powershell.exe", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
                "-EncodedCommand", encoded);
    }

    /** The entries of windowsListCommand's output that open an InstaTray.jar. */
    static List<Entry> parseWindows(String output) {
        List<Entry> entries = new ArrayList<>();
        for (String line : output.split("\\R")) {
            String[] f = line.split("\t", 3);
            if (f.length < 3 || !(f[0].equals("lnk") || f[0].equals("run"))) continue;
            if (f[2].toLowerCase(Locale.ROOT).contains("instatray.jar")) entries.add(new Entry(f[0], f[1], f[2].strip()));
        }
        return entries;
    }

    /** The LaunchAgent that opens the app at login. */
    static String agentPlist(String app) {
        String path = app.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;");
        return """
                <?xml version="1.0" encoding="UTF-8"?>
                <!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
                <plist version="1.0">
                <dict>
                  <key>Label</key><string>local.instatray</string>
                  <key>ProgramArguments</key>
                  <array><string>/usr/bin/open</string><string>%s</string></array>
                  <key>RunAtLoad</key><true/>
                </dict>
                </plist>
                """.formatted(path);
    }

    private static final Pattern AGENT_APP = Pattern.compile("<string>([^<]*\\.app)/?</string>");

    /** The .app an agentPlist opens; null when the file isn't one of ours. */
    static String agentApp(String plist) {
        Matcher m = AGENT_APP.matcher(plist);
        return m.find() ? m.group(1).replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&") : null;
    }

    /** The InstaTray.app that holds the jar (…/InstaTray.app/Contents/Resources/InstaTray.jar); null otherwise. */
    static Path appOf(Path jar) {
        Path resources = jar.getParent();
        Path contents = resources == null ? null : resources.getParent();
        Path app = contents == null ? null : contents.getParent();
        return app != null && app.getFileName() != null && app.getFileName().toString().endsWith(".app") ? app : null;
    }

    private static final Pattern JAR = Pattern.compile("([^\"]*instatray\\.jar)", Pattern.CASE_INSENSITIVE);

    /** What to show of an entry: the jar (or .app) it opens. */
    static String target(String command) {
        Matcher m = JAR.matcher(command);
        String found = null;
        while (m.find()) found = m.group(1).strip(); // the last one: the target may be quoted before it
        if (found == null) return command;
        int jarFlag = found.toLowerCase(Locale.ROOT).lastIndexOf("-jar ");
        return jarFlag >= 0 ? found.substring(jarFlag + 5).strip() : found;
    }

    /**
     * mine: what an entry for the running copy contains (the jar's path on Windows, the .app's on macOS).
     * ON only when every entry is for this copy; any entry for another copy makes it OTHER.
     */
    static Status status(List<Entry> entries, String mine, boolean windows) {
        if (mine == null) return new Status(State.UNAVAILABLE, "");
        if (entries.isEmpty()) return new Status(State.OFF, "");
        for (Entry e : entries) {
            if (!same(target(e.command()), mine, windows)) return new Status(State.OTHER, target(e.command()));
        }
        return new Status(State.ON, "");
    }

    private static boolean same(String a, String b, boolean windows) {
        if (!windows) return a.equals(b);
        return a.replace('/', '\\').equalsIgnoreCase(b.replace('/', '\\'));
    }

    // ---------------------------------------------------------------- the system

    /** The jar this app runs from; null when it runs from loose classes (tests, previews). */
    static Path runningJar() {
        try {
            Path jar = Paths.get(Autostart.class.getProtectionDomain().getCodeSource().getLocation().toURI());
            return Files.isRegularFile(jar) ? jar.toAbsolutePath() : null;
        } catch (Exception e) {
            return null;
        }
    }

    /** What identifies this copy in an entry; null when it can't be opened at login (not a jar, not in a .app). */
    private static String mine() {
        Path jar = runningJar();
        if (jar == null) return null;
        if (Platform.WINDOWS) return jar.toString();
        Path app = appOf(jar);
        return app == null ? null : app.toString();
    }

    private static Path agentFile() {
        return Platform.HOME.resolve("Library/LaunchAgents").resolve(AGENT);
    }

    private static List<Entry> entries() throws IOException, InterruptedException {
        if (Platform.WINDOWS) return parseWindows(run(windowsListCommand(), Map.of()));
        Path agent = agentFile();
        if (!Files.isRegularFile(agent)) return List.of();
        String app = agentApp(Files.readString(agent, StandardCharsets.UTF_8));
        return app == null ? List.of() : List.of(new Entry("agent", agent.toString(), app));
    }

    /** Slow on Windows (PowerShell): never on the EDT. */
    static Status current() {
        try {
            return status(entries(), mine(), Platform.WINDOWS);
        } catch (IOException e) {
            return new Status(State.UNAVAILABLE, "");
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            return new Status(State.UNAVAILABLE, "");
        }
    }

    /** On: removes every entry and creates the one for this copy. Off: removes every entry. Returns the new status. */
    static Status set(boolean on) {
        String mine = mine();
        if (mine == null) return new Status(State.UNAVAILABLE, "");
        try {
            for (Entry e : entries()) {
                if (e.kind().equals("run")) run(List.of("reg", "delete", RUN_KEY, "/v", e.id(), "/f"), Map.of());
                else Files.deleteIfExists(Paths.get(e.id()));
            }
            if (on && Platform.WINDOWS) {
                Path jar = Paths.get(mine);
                run(windowsCreateCommand(), Map.of("IT_EXE", javaw(), "IT_JAR", mine,
                        "IT_ICO", jar.resolveSibling("InstaTray.ico").toString()));
            } else if (on) {
                Files.createDirectories(agentFile().getParent());
                Files.writeString(agentFile(), agentPlist(mine), StandardCharsets.UTF_8);
            }
        } catch (IOException e) {
            // falls through: the status read below says what is really there
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
        return current();
    }

    /** The java that runs this app, as javaw.exe (no console window) when it is next to it. */
    private static String javaw() {
        Path java = ProcessHandle.current().info().command().map(Paths::get)
                .orElse(Paths.get(System.getProperty("java.home"), "bin", "javaw.exe"));
        Path javaw = java.resolveSibling("javaw.exe");
        return (Files.isRegularFile(javaw) ? javaw : java).toString();
    }

    private static String run(List<String> command, Map<String, String> env) throws IOException, InterruptedException {
        ProcessBuilder pb = new ProcessBuilder(command).redirectErrorStream(true);
        pb.environment().putAll(env);
        Process p = pb.start();
        p.getOutputStream().close();
        String out = new String(p.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
        p.waitFor();
        return out;
    }
}
