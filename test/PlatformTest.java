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
        T.eq("videosMac", macHome.resolve("Documents/Videos"), Platform.defaultVideosDir(false, macHome));
        T.eq("videosWindows", winHome.resolve("Videos/InstaTray"), Platform.defaultVideosDir(true, winHome));

        // Downloads moved to another drive (Windows): the registry says where
        String regDownloads = "\r\nHKEY_CURRENT_USER\\Software\\...\\User Shell Folders\r\n"
                + "    {374DE290-123F-4565-9164-39C4925E467B}    REG_EXPAND_SZ    ";
        T.eq("downloadsMoved", "Z:\\Mis Descargas", Platform.parseWindowsDownloads(regDownloads + "Z:\\Mis Descargas\r\n", Map.of()));
        T.eq("downloadsExpanded", "C:\\Users\\ana\\Downloads", Platform.parseWindowsDownloads(
                regDownloads + "%USERPROFILE%\\Downloads\r\n", Map.of("UserProfile", "C:\\Users\\ana")));
        T.check("downloadsNoValue", Platform.parseWindowsDownloads("ERROR: The system was unable to find", Map.of()) == null
                && Platform.parseWindowsDownloads(regDownloads + "%NOPE%\\x\r\n", Map.of()) == null, "");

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
