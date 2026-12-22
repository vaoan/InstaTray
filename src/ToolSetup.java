import instatray.core.Probe;
import instatray.core.Tools;
import java.awt.EventQueue;
import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.Consumer;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * The download tools (yt-dlp, gallery-dl, ffmpeg, deno): where they are, installing the missing ones and keeping
 * them up to date. macOS: Homebrew (installing Homebrew itself too). Windows: winget, plus the app's own Python
 * environment for yt-dlp and gallery-dl.
 */
final class ToolSetup {
    /** The queue, as far as installing cares: it must wait while a tool is replaced. */
    interface Gate {
        /** true: no download may start (the tray says so); false: the queue goes on. */
        void hold(boolean hold);

        /** A download is running right now. */
        boolean downloading();
    }

    /** Where the tools are right now (for Fetch), with the app's tool environment. */
    record Located(String ytDlp, String galleryDl, String ffmpeg) implements Tools {
        @Override
        public Map<String, String> environment() {
            return toolEnvironment();
        }
    }

    static Located locate() {
        return new Located(findBin("yt-dlp"), findBin("gallery-dl"), findBin("ffmpeg"));
    }

    private static final String[] TOOLS = {"yt-dlp", "gallery-dl", "ffmpeg", "deno"};
    private static final long UPGRADE_EVERY_MS = 7L * 24 * 3600 * 1000;
    private static final String UPGRADED_AT = "ytdlpUpgradedAt";
    private final Ui ui;
    private final Gate gate;
    private final AtomicBoolean installingTools = new AtomicBoolean();
    /** Set once Terminal was opened for the Pixiv login, so repeated failures don't keep opening it. */
    private volatile boolean pixivLoginOpened;

    ToolSetup(Ui ui, Gate gate) {
        this.ui = ui;
        this.gate = gate;
    }

    /**
     * Windows: yt-dlp and gallery-dl go into the app's venv with pip (Python from winget if there is none);
     * ffmpeg and deno come from winget. With upgrade, everything already there is updated too.
     * Returns true when every requested tool is there afterwards.
     */
    private boolean windowsTools(List<String> tools, boolean upgrade, Consumer<String> say) {
        Path venv = Platform.venv();
        boolean ok = true;
        List<String> venvTools = tools.stream().filter(Platform::inVenv).toList();
        if (!venvTools.isEmpty()) {
            if (!Files.isRegularFile(Platform.venvPython(venv))) {
                String python = pythonOrInstallIt(say);
                if (python == null) return false;
                say.accept(Lang.t("Preparando yt-dlp y gallery-dl…"));
                ok = runInstall(List.of(python, "-m", "venv", venv.toString()), "python -m venv " + venv);
            }
            if (ok) ok = pip(venv, venvTools, upgrade, say);
        }
        ok &= winget(tools.stream().filter(t -> Platform.wingetId(t) != null).toList(), upgrade, say);
        return ok && tools.stream().allMatch(t -> findBin(t) != null);
    }

    /** A Python to create the tools' venv with, installed through winget when there is none; null = no way. */
    private String pythonOrInstallIt(Consumer<String> say) {
        String python = findPython();
        if (python != null) return python;
        say.accept(Lang.t("Instalando Python… (la cola espera)"));
        String winget = findWinget();
        if (winget != null) runInstall(Platform.wingetInstall(winget, Platform.wingetId("python")), "winget install python");
        python = findPython();
        if (python == null) Log.write("No Python to create the tools venv (winget " + (winget == null ? "missing" : "failed") + ")");
        return python;
    }

    /** yt-dlp and gallery-dl into the venv: the missing ones, or all of them when upgrading. */
    private boolean pip(Path venv, List<String> tools, boolean upgrade, Consumer<String> say) {
        List<String> need = upgrade ? tools : tools.stream().filter(t -> findBin(t) == null).toList();
        if (need.isEmpty()) return true;
        String names = String.join(", ", need);
        say.accept(upgrade ? Lang.f("Actualizando %s… (la cola espera)", names) : Lang.f("Instalando %s… (la cola espera)", names));
        return runInstall(Platform.pipInstall(venv, upgrade, need), "pip " + (upgrade ? "upgrade " : "install ") + need);
    }

    /** The tools winget brings: installs the missing ones and, when upgrading, upgrades the rest. True = all there. */
    private boolean winget(List<String> tools, boolean upgrade, Consumer<String> say) {
        if (tools.isEmpty()) return true;
        String winget = findWinget();
        List<String> missing = tools.stream().filter(t -> findBin(t) == null).toList();
        if (winget == null) {
            if (!missing.isEmpty()) Log.write("winget is missing: cannot install " + missing);
            return missing.isEmpty();
        }
        boolean ok = true;
        for (String t : tools) {
            boolean isMissing = missing.contains(t);
            if (!isMissing && !upgrade) continue;
            say.accept(isMissing ? Lang.f("Instalando %s… (la cola espera)", t) : Lang.f("Actualizando %s… (la cola espera)", t));
            String id = Platform.wingetId(t);
            // "no newer version" is a non-zero exit too, so an upgrade only fails if the tool is gone
            runInstall(isMissing ? Platform.wingetInstall(winget, id) : Platform.wingetUpgrade(winget, id),
                    "winget " + (isMissing ? "install " : "upgrade ") + id);
            ok &= findBin(t) != null;
        }
        return ok;
    }

    /** winget.exe is an app-execution alias under WindowsApps: a link that ordinary file checks may not see. */
    private static String findWinget() {
        String bin = findBin("winget");
        if (bin != null) return bin;
        String local = System.getenv("LOCALAPPDATA");
        if (local == null) return null;
        Path alias = Paths.get(local, "Microsoft", "WindowsApps", "winget.exe");
        return Files.exists(alias, java.nio.file.LinkOption.NOFOLLOW_LINKS) ? alias.toString() : null;
    }

    /** A real Python 3 to create the venv (never the Microsoft Store shortcut in WindowsApps). */
    private static String findPython() {
        for (Path p : Platform.pythonCandidates(Platform.HOME, System.getenv())) {
            if (Files.isRegularFile(p)) return p.toString();
        }
        return null;
    }

    private static String findBrew() {
        for (String b : new String[]{"/opt/homebrew/bin/brew", "/usr/local/bin/brew"}) {
            if (Files.isExecutable(Paths.get(b))) return b;
        }
        return null;
    }

    /** Homebrew on /opt/homebrew refuses installs when the JVM is running under Rosetta. */
    private static List<String> brewCommand(String brew, String... args) {
        List<String> cmd = new ArrayList<>();
        if (brew.startsWith("/opt/homebrew/") && "x86_64".equals(System.getProperty("os.arch"))) {
            cmd.add("arch");
            cmd.add("-arm64");
        }
        cmd.add(brew);
        cmd.addAll(List.of(args));
        return cmd;
    }

    /**
     * Installs missing download tools (Homebrew, or winget/pip on Windows). The launcher already does this before
     * Java starts; this covers tools removed while the app is running. Returns true when yt-dlp is available.
     */
    synchronized boolean ensureTools() {
        List<String> missing = missingTools();
        if (missing.isEmpty()) return true;
        String names = String.join(", ", missing);
        String brew = Platform.WINDOWS ? null : findBrew();
        if (!Platform.WINDOWS && brew == null) {
            Log.write("Missing " + missing + " and Homebrew is not installed");
            ui.notify("InstaTray", Lang.f("Falta %s. Abre InstaTray de nuevo para instalarlo", names));
            return false;
        }
        ui.status(Lang.key("Instalando %s…"), names);
        boolean ok = Platform.WINDOWS ? windowsTools(missing, false, line -> {}) : brewInstall(brew, missing);
        if (ok) {
            ui.statusIdle();
        } else {
            ui.notify("InstaTray", Lang.f("No se pudo instalar %s (mira el registro)", names));
            ui.status(Lang.key("Faltan herramientas — mira el registro"));
        }
        return findBin("yt-dlp") != null;
    }

    private boolean brewInstall(String brew, List<String> missing) {
        List<String> cmd = new ArrayList<>(brewCommand(brew, "install"));
        cmd.addAll(missing);
        return runInstall(cmd, "install " + missing);
    }

    /** Download tools not found, empty when all are there. */
    List<String> missingTools() {
        return Arrays.stream(TOOLS).filter(t -> findBin(t) == null).toList();
    }

    /** The Ajustes button: install what is missing, then upgrade everything (the weekly upgrade only does yt-dlp). */
    void installTools(Consumer<String> progress, Runnable done) {
        Consumer<String> say = text -> EventQueue.invokeLater(() -> progress.accept(text));
        if (!installingTools.compareAndSet(false, true)) {
            EventQueue.invokeLater(done);
            return;
        }
        // no lock here: runInstall waits for the running download, which may itself call ensureTools()
        Thread t = new Thread(() -> {
            try {
                Boolean ok = Platform.WINDOWS ? Boolean.valueOf(windowsTools(List.of(TOOLS), true, say)) : brewTools(say);
                if (ok == null) return; // no Homebrew: brewTools said why
                if (ok) upgradedNow();
                say.accept(ok && missingTools().isEmpty() ? Lang.t("Listo: todo instalado y al día ✓")
                        : Lang.t("No se pudo completar. Mira el registro (menú del ícono → Ver registro)."));
            } finally {
                installingTools.set(false);
                EventQueue.invokeLater(done);
            }
        }, "install-tools");
        t.setDaemon(true);
        t.start();
    }

    /**
     * macOS half of installTools: Homebrew itself when it is not there, then the missing tools, then the upgrades.
     * Null when there is no Homebrew and it could not be installed (the user was told).
     */
    private Boolean brewTools(Consumer<String> say) {
        String brew = findBrew();
        if (brew == null) {
            HomebrewInstall hb = installHomebrew(say);
            brew = hb.brew();
            if (brew == null && hb.cancelled()) {
                say.accept(Lang.t("No se instaló nada: hace falta tu contraseña para instalar Homebrew."));
            } else if (brew == null) { // last resort: the official script in Terminal
                openSetupCommand();
                say.accept(Lang.t("No se pudo instalar Homebrew desde aquí: se abrió el instalador en Terminal."));
            }
        }
        if (brew == null) return null;
        boolean ok = true;
        List<String> missing = missingTools();
        if (!missing.isEmpty()) {
            say.accept(Lang.f("Instalando %s… (la cola espera)", String.join(", ", missing)));
            ok = brewInstall(brew, missing);
        }
        return ok & upgradeTools(brew, List.of(TOOLS), say);
    }

    private static void upgradedNow() {
        Settings.save(UPGRADED_AT, String.valueOf(System.currentTimeMillis()));
    }

    record HomebrewInstall(String brew, boolean cancelled) {}

    /**
     * Installs Homebrew from its official .pkg (latest GitHub release). macOS asks for the administrator password
     * in its own dialog, so no Terminal is needed. Returns the brew path, or null and whether the user cancelled.
     */
    private static HomebrewInstall installHomebrew(Consumer<String> say) {
        Path pkg = null;
        try {
            say.accept(Lang.t("Descargando Homebrew…"));
            HttpClient http = HttpClient.newBuilder().followRedirects(HttpClient.Redirect.NORMAL)
                    .connectTimeout(Duration.ofSeconds(20)).build();
            String json = http.send(HttpRequest.newBuilder(URI.create("https://api.github.com/repos/Homebrew/brew/releases/latest"))
                    .header("Accept", "application/vnd.github+json").build(), HttpResponse.BodyHandlers.ofString()).body();
            String url = homebrewPkgUrl(json);
            if (url == null) {
                Log.write("Homebrew .pkg not found in the latest release");
                return new HomebrewInstall(null, false);
            }
            pkg = Files.createTempFile("Homebrew", ".pkg");
            HttpResponse<Path> got = http.send(HttpRequest.newBuilder(URI.create(url)).build(), HttpResponse.BodyHandlers.ofFile(pkg));
            if (got.statusCode() != 200) {
                Log.write("Homebrew .pkg download -> HTTP " + got.statusCode());
                return new HomebrewInstall(null, false);
            }
            say.accept(Lang.t("Instalando Homebrew… macOS te pedirá tu contraseña."));
            String script = "do shell script \"/usr/sbin/installer -pkg \" & quoted form of \"" + Platform.appleScriptText(pkg.toString())
                    + "\" & \" -target /\" with administrator privileges";
            Proc.Output installer = Proc.run(List.of("osascript", "-e", script));
            String out = installer.text().trim();
            int exit = installer.exit();
            Log.write("Homebrew .pkg install -> exit " + exit + (out.isEmpty() ? "" : ": " + out));
            boolean cancelled = exit != 0 && (out.contains("-128") || out.toLowerCase(Locale.ROOT).contains("cancel"));
            return new HomebrewInstall(findBrew(), cancelled);
        } catch (Exception e) {
            Log.write("ERROR installing Homebrew: " + e);
            return new HomebrewInstall(null, false);
        } finally {
            try {
                if (pkg != null) Files.deleteIfExists(pkg);
            } catch (IOException ignored) {
            }
        }
    }

    /** The Homebrew.pkg asset of a GitHub release JSON; only github.com downloads are accepted. */
    static String homebrewPkgUrl(String releaseJson) {
        Matcher m = Pattern.compile("\"browser_download_url\"\\s*:\\s*\"(https://github\\.com/Homebrew/brew/releases/download/[^\"]+\\.pkg)\"")
                .matcher(releaseJson);
        return m.find() ? m.group(1) : null;
    }

    /** setup.command sits next to InstaTray.jar in the bundle's Resources; it installs Homebrew (asks for the password). */
    private static void openSetupCommand() {
        try {
            Path jar = Paths.get(ToolSetup.class.getProtectionDomain().getCodeSource().getLocation().toURI());
            Path setup = jar.resolveSibling("setup.command");
            Log.write((Proc.start(List.of("open", "-a", "Terminal", setup.toString())) ? "Opened " : "ERROR opening ") + setup);
        } catch (Exception e) {
            Log.write("ERROR opening setup.command: " + e);
        }
    }

    /** Sites change often and old yt-dlp versions stop working: upgrade it silently once a week. */
    void upgradeYtDlpIfStale() {
        long last = Long.parseLong(Settings.load().getProperty(UPGRADED_AT, "0"));
        if (System.currentTimeMillis() - last < UPGRADE_EVERY_MS) return;
        if (Platform.WINDOWS) {
            if (!Files.isRegularFile(Platform.venvPython(Platform.venv()))) return;
            if (runInstall(Platform.pipInstall(Platform.venv(), true, List.of("yt-dlp", "gallery-dl")), "pip upgrade yt-dlp gallery-dl")) {
                upgradedNow();
            }
            return;
        }
        String brew = findBrew();
        if (brew == null || findBin("yt-dlp") == null) return;
        if (findBin("gallery-dl") == null) ensureTools();
        // both track sites that change often
        if (upgradeTools(brew, List.of("yt-dlp", "gallery-dl"), text -> {})) {
            upgradedNow();
        }
    }

    /** How upgradeSteps runs each brew command; out receives its output lines. */
    interface BrewRunner {
        boolean run(List<String> cmd, boolean holdQueue, Consumer<String> out);
    }

    /**
     * Upgrades without stopping the queue for the slow part (a bottle can take many minutes): the index refresh and the
     * downloads run with the queue going, and it only waits for "brew upgrade", which then just swaps the files.
     * Nothing outdated: it never waits. Failing to download leaves the tools as they are.
     */
    static boolean upgradeSteps(List<String> brew, List<String> tools, BrewRunner run) {
        run.run(with(brew, "update"), false, line -> {}); // a failed refresh can still work from the last index
        List<String> outdated = new ArrayList<>();
        if (!run.run(with(brew, "outdated", "--quiet", "--formula"), false, line -> outdated.add(line.strip()))) return false;
        List<String> stale = tools.stream().filter(outdated::contains).toList();
        if (stale.isEmpty()) return true;
        // not "fetch --deps": it also brings build dependencies (llvm, rust… hundreds of MB that upgrade never uses)
        List<String> fetch = new ArrayList<>(stale);
        run.run(with(brew, "deps", stale), false, line -> {
            if (outdated.contains(line.strip())) fetch.add(line.strip()); // upgrade replaces these too
        });
        return run.run(with(brew, "fetch", fetch), false, line -> {})
                && run.run(with(brew, "upgrade", stale), true, line -> {});
    }

    private static List<String> with(List<String> brew, Object... args) {
        List<String> cmd = new ArrayList<>(brew);
        for (Object a : args) {
            if (a instanceof List<?> l) l.forEach(x -> cmd.add(x.toString()));
            else cmd.add(a.toString());
        }
        return cmd;
    }

    private boolean upgradeTools(String brew, List<String> tools, Consumer<String> say) {
        String names = String.join(", ", tools);
        say.accept(Lang.t("Buscando actualizaciones… (la cola sigue)"));
        return upgradeSteps(brewCommand(brew), tools, (cmd, hold, out) -> {
            String what = String.join(" ", cmd.subList(cmd.indexOf(brew) + 1, cmd.size()));
            if (cmd.contains("fetch")) say.accept(Lang.f("Bajando actualizaciones de %s… (la cola sigue)", names));
            if (hold) {
                say.accept(Lang.f("Actualizando %s… (la cola espera)", names));
                return runInstall(cmd, what);
            }
            return runLogged(cmd, what, out);
        });
    }

    /** Runs an install command (Homebrew, or winget/pip on Windows) with the queue on hold; output goes to the log. */
    private boolean runInstall(List<String> cmd, String what) {
        gate.hold(true);
        try {
            // let a download that is already running finish first
            while (gate.downloading()) Thread.sleep(1000);
            return runLogged(cmd, what, line -> {});
        } catch (InterruptedException e) {
            Log.write("ERROR " + (Platform.WINDOWS ? "install " : "Homebrew ") + what + ": " + e);
            return false;
        } finally {
            gate.hold(false);
        }
    }

    private boolean runLogged(List<String> cmd, String what, Consumer<String> out) {
        try {
            Log.write((Platform.WINDOWS ? "Install: " : "Homebrew: ") + what);
            ProcessBuilder pb = new ProcessBuilder(cmd).redirectErrorStream(true);
            pb.environment().putAll(toolEnvironment());
            // brew's implicit refresh would be slow on top of the explicit "brew update" of upgradeSteps
            if (!Platform.WINDOWS) pb.environment().put("HOMEBREW_NO_AUTO_UPDATE", "1");
            Process p = pb.start();
            try (BufferedReader r = new BufferedReader(new InputStreamReader(p.getInputStream(), StandardCharsets.UTF_8))) {
                String line;
                while ((line = r.readLine()) != null) {
                    Log.write((Platform.WINDOWS ? "  > " : "  brew: ") + line);
                    out.accept(line);
                }
            }
            boolean finished = p.waitFor(20, TimeUnit.MINUTES);
            int exit = finished ? p.exitValue() : -1;
            Log.write((Platform.WINDOWS ? "Install " : "Homebrew ") + what + " -> exit " + exit);
            return exit == 0;
        } catch (Exception e) {
            Log.write("ERROR " + (Platform.WINDOWS ? "install " : "Homebrew ") + what + ": " + e);
            return false;
        }
    }

    /**
     * Pixiv needs a one-time OAuth login: gallery-dl walks the user through it in Terminal and caches the token.
     * Opened by the first Pixiv download that fails for lack of a token (once per session).
     */
    void connectPixiv() {
        if (pixivLoginOpened) return;
        pixivLoginOpened = true;
        String galleryDl = findBin("gallery-dl");
        if (galleryDl == null) {
            ui.notify("InstaTray", Lang.t("gallery-dl todavía no está instalado; vuelve a intentarlo en un minuto"));
            Thread t = new Thread(this::ensureTools, "install-gallery-dl");
            t.setDaemon(true);
            t.start();
            return;
        }
        boolean opened;
        if (Platform.WINDOWS) {
            opened = Proc.start(Platform.consoleCommand(true, Lang.t("InstaTray - conectar Pixiv"), galleryDl, "oauth:pixiv"), toolEnvironment());
        } else {
            // the title goes inside '…' in a shell line inside an AppleScript string: no quotes in its translations
            String script = "tell application \"Terminal\"\n activate\n do script \"clear; echo '" + Lang.t("InstaTray: conectar Pixiv (solo una vez)") + "'; "
                    + galleryDl + " oauth:pixiv\"\nend tell";
            opened = Proc.start(List.of("osascript", "-e", script));
        }
        Log.write((opened ? "Opened" : "ERROR opening") + " a terminal for gallery-dl oauth:pixiv");
    }

    /** The interpreter in the Homebrew formula's shebang (its private venv), or the app's venv on Windows; or null. */
    static String libraryPython(String tool) {
        if (Platform.WINDOWS) {
            Path python = Platform.venvPython(Platform.venv());
            return Files.isRegularFile(python) ? python.toString() : null;
        }
        return Probe.shebangPython(findBin(tool));
    }

    static String findBin(String name) {
        for (Path dir : Platform.binDirs()) {
            for (String file : Platform.exeNames(Platform.WINDOWS, name)) {
                Path p = dir.resolve(file);
                if (Files.isRegularFile(p) && Files.isExecutable(p)) return p.toString();
            }
        }
        return null;
    }

    /** PATH with the tool folders (yt-dlp finds ffmpeg and deno through it); UTF-8 output from Python on Windows. */
    static Map<String, String> toolEnvironment() {
        Map<String, String> env = new HashMap<>();
        env.put("PATH", Platform.pathEnv(Platform.binDirs(), Platform.WINDOWS));
        if (Platform.WINDOWS) { // the console code page cannot print "✔" or non-Latin titles
            env.put("PYTHONUTF8", "1");
            env.put("PYTHONIOENCODING", "utf-8");
        }
        return env;
    }
}
