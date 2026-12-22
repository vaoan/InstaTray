import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.List;
import java.util.Map;

public class PlatformTest {
    public static void main(String[] args) throws Exception {
        T.check("isWindows", Platform.isWindows("Windows 11") && !Platform.isWindows("Mac OS X"), "");

        Path macHome = Paths.get("/Users/ana");
        T.eq("stateDirMac", Paths.get("/Users/ana/Library/Application Support/InstaTray"),
                Platform.stateDir(false, macHome, Map.of()));
        // Windows paths built with "/" here: Path on the build machine is Unix, the logic is the same
        Path winHome = Paths.get("/C/Users/ana");
        Map<String, String> env = Map.of("APPDATA", "/C/Users/ana/AppData/Roaming", "LOCALAPPDATA", "/C/Users/ana/AppData/Local",
                "PATH", "/C/Windows/System32;\"/C/Tools\";;");
        T.eq("stateDirWindows", Paths.get("/C/Users/ana/AppData/Roaming/InstaTray"), Platform.stateDir(true, winHome, env));
        T.eq("stateDirWindowsNoEnv", winHome.resolve("AppData/Roaming/InstaTray"), Platform.stateDir(true, winHome, Map.of()));
        T.eq("venvWindows", Paths.get("/C/Users/ana/AppData/Local/InstaTray/tools"), Platform.venv(true, winHome, env));
        T.check("noVenvOnMac", Platform.venv(false, macHome, Map.of()) == null, "");
        T.eq("videosMac", macHome.resolve("Documents/Videos"), Platform.defaultVideosDir(false, macHome));
        T.eq("videosWindows", winHome.resolve("Videos/InstaTray"), Platform.defaultVideosDir(true, winHome));

        // tool lookup order: venv first, then winget links, scoop, PATH (quotes and blanks cleaned up)
        List<Path> dirs = Platform.binDirs(true, winHome, env);
        T.eq("binDirsWindows", List.of(Paths.get("/C/Users/ana/AppData/Local/InstaTray/tools/Scripts"),
                Paths.get("/C/Users/ana/AppData/Local/Microsoft/WinGet/Links"), winHome.resolve("scoop/shims"),
                Paths.get("/C/Windows/System32"), Paths.get("/C/Tools")), dirs);
        T.eq("binDirsMac", Paths.get("/opt/homebrew/bin"), Platform.binDirs(false, macHome, Map.of()).get(0));
        // Downloads moved to another drive (Windows): the registry says where
        String regDownloads = "\r\nHKEY_CURRENT_USER\\Software\\...\\User Shell Folders\r\n"
                + "    {374DE290-123F-4565-9164-39C4925E467B}    REG_EXPAND_SZ    ";
        T.eq("downloadsMoved", "Z:\\Mis Descargas", Platform.parseWindowsDownloads(regDownloads + "Z:\\Mis Descargas\r\n", Map.of()));
        T.eq("downloadsExpanded", "C:\\Users\\ana\\Downloads", Platform.parseWindowsDownloads(
                regDownloads + "%USERPROFILE%\\Downloads\r\n", Map.of("UserProfile", "C:\\Users\\ana")));
        T.check("downloadsNoValue", Platform.parseWindowsDownloads("ERROR: The system was unable to find", Map.of()) == null
                && Platform.parseWindowsDownloads(regDownloads + "%NOPE%\\x\r\n", Map.of()) == null, "");

        // winget without symbolic links: the tools are only in their package folders
        Path packages = Files.createTempDirectory("instatray-winget");
        Runtime.getRuntime().addShutdownHook(new Thread(() -> {
            try (java.util.stream.Stream<Path> s = Files.walk(packages)) {
                s.sorted(java.util.Comparator.reverseOrder()).forEach(p -> p.toFile().delete());
            } catch (java.io.IOException ignored) {
            }
        }));
        Path ffmpegBin = Files.createDirectories(packages.resolve("Gyan.FFmpeg_x/ffmpeg-9-full_build/bin"));
        Path denoDir = Files.createDirectories(packages.resolve("DenoLand.Deno_x"));
        Files.createFile(ffmpegBin.resolve("ffmpeg.exe"));
        Files.createFile(ffmpegBin.resolve("ffprobe.exe"));
        Files.createFile(denoDir.resolve("deno.exe"));
        Files.createFile(packages.resolve("Gyan.FFmpeg_x/ffmpeg-9-full_build/README.txt"));
        T.eq("wingetPackageDirs", List.of(denoDir, ffmpegBin), Platform.wingetPackageDirs(packages));
        T.eq("wingetPackageDirsMissing", List.of(), Platform.wingetPackageDirs(packages.resolve("nope")));
        T.eq("exeNamesWindows", List.of("ffmpeg.exe", "ffmpeg.cmd", "ffmpeg.bat"), Platform.exeNames(true, "ffmpeg"));
        T.eq("exeNamesMac", List.of("ffmpeg"), Platform.exeNames(false, "ffmpeg"));
        T.eq("pathEnvWindows", Paths.get("/a") + ";" + Paths.get("/b"), Platform.pathEnv(List.of(Paths.get("/a"), Paths.get("/b")), true));
        T.eq("pathEnvMac", Paths.get("/a") + ":" + Paths.get("/b"), Platform.pathEnv(List.of(Paths.get("/a"), Paths.get("/b")), false));
        T.check("pythonNeverStoreAlias", Platform.pythonCandidates(winHome, env).stream()
                .noneMatch(p -> p.toString().contains("WindowsApps")), "");
        T.eq("pythonNewestFirst", Paths.get("/C/Users/ana/AppData/Local/Programs/Python/Python314/python.exe"),
                Platform.pythonCandidates(winHome, env).get(0));

        // file paths printed by yt-dlp / gallery-dl
        T.check("absMac", Platform.isAbsolutePath("/Users/ana/Videos/a.mp4"), "");
        T.check("absWindows", Platform.isAbsolutePath("C:\\Users\\ana\\Videos\\a.mp4"), "");
        T.check("absWindowsSlash", Platform.isAbsolutePath("D:/Videos/a.mp4"), "");
        T.check("absUnc", Platform.isAbsolutePath("\\\\nas\\videos\\a.mp4"), "");
        T.check("notAbs", !Platform.isAbsolutePath("[download] 45%") && !Platform.isAbsolutePath("C:")
                && !Platform.isAbsolutePath("https://x.com/a") && !Platform.isAbsolutePath(""), "");

        // dark mode from the registry
        String regDark = "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\r\n"
                + "    AppsUseLightTheme    REG_DWORD    0x0\r\n";
        T.check("windowsDark", Platform.parseWindowsDark(regDark), "");
        T.check("windowsLight", !Platform.parseWindowsDark(regDark.replace("0x0", "0x1")), "");
        T.check("windowsNoValue", !Platform.parseWindowsDark("ERROR: The system was unable to find the specified registry key"), "");

        // the path alone in quotes: a folder with a space ("My Videos") made Explorer open Documents instead
        T.eq("revealWindows", List.of("explorer.exe", "/select,", "\"C:\\My Videos\\a, b.mp4\""),
                Platform.revealCommand(true, "C:\\My Videos/a, b.mp4"));
        T.eq("revealMac", List.of("open", "-R", "/v/a.mp4"), Platform.revealCommand(false, "/v/a.mp4"));
        T.eq("revealLabels", "Mostrar en carpeta|Mostrar en Finder", Platform.revealLabel(true) + "|" + Platform.revealLabel(false));
        T.check("wingetSilent", Platform.wingetInstall("winget", "Gyan.FFmpeg").containsAll(
                List.of("--silent", "--accept-package-agreements", "--accept-source-agreements", "-e")), "");
        T.check("venvTools", Platform.inVenv("yt-dlp") && Platform.inVenv("gallery-dl") && Platform.wingetId("yt-dlp") == null
                && Platform.wingetId("ffmpeg") != null && Platform.wingetId("deno") != null, "");
        T.eq("pipUpgrade", List.of(Paths.get("/v/Scripts/python.exe").toString(), "-m", "pip", "install", "--disable-pip-version-check", "--quiet",
                "--upgrade", "yt-dlp[default]", "gallery-dl"), Platform.pipInstall(Paths.get("/v"), true, List.of("yt-dlp", "gallery-dl")));
        T.eq("pixivConsole", List.of("cmd.exe", "/c", "start", "t", "cmd.exe", "/k", "gdl.exe", "oauth:pixiv"),
                Platform.consoleCommand(true, "t", "gdl.exe", "oauth:pixiv"));

        // the Windows .ico: header + one PNG per size
        Path ico = Files.createTempFile("instatray", ".ico");
        ico.toFile().deleteOnExit();
        AeroIcon.writeIco(ico.toFile(), 16, 32, 256);
        byte[] b = Files.readAllBytes(ico);
        int count = (b[4] & 255) | (b[5] & 255) << 8;
        int firstOffset = (b[18] & 255) | (b[19] & 255) << 8 | (b[20] & 255) << 16 | (b[21] & 255) << 24;
        T.check("icoHeader", b[2] == 1 && count == 3 && b[6] == 16 && b[6 + 32] == 0, "count " + count);
        T.check("icoPng", b[firstOffset] == (byte) 0x89 && b[firstOffset + 1] == 'P', "offset " + firstOffset);
        Files.delete(ico);
        T.done();
    }
}
