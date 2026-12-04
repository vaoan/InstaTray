import java.nio.file.Paths;
import java.util.List;

/** Autostart: reading the login entries of Windows and macOS and deciding what Ajustes shows. */
public class AutostartTest {
    public static void main(String[] args) {
        String jar = "C:\\Users\\Ana Paz\\AppData\\Local\\InstaTray\\InstaTray.jar";
        String listed = "lnk\tC:\\S\\InstaTray.lnk\tC:\\Program Files\\J\\bin\\javaw.exe -jar \"" + jar + "\"\r\n"
                + "lnk\tC:\\S\\Otra cosa.lnk\tC:\\x\\otra.exe \r\n"
                + "run\tOneDrive\t\"C:\\o\\OneDrive.exe\" /background\r\n"
                + "run\tInstaTray\t\"C:\\j\\javaw.exe\" -jar \"D:\\Viejo\\InstaTray.jar\"\r\n";
        List<Autostart.Entry> entries = Autostart.parseWindows(listed);
        T.eq("onlyInstaTray", List.of("lnk:C:\\S\\InstaTray.lnk", "run:InstaTray"),
                entries.stream().map(e -> e.kind() + ":" + e.id()).toList());
        T.eq("targetQuoted", jar, Autostart.target(entries.get(0).command()));
        T.eq("targetUnquoted", "C:\\x\\InstaTray.jar", Autostart.target("C:\\j\\javaw.exe -jar C:\\x\\InstaTray.jar"));
        T.eq("targetApp", "/Applications/InstaTray.app", Autostart.target("/Applications/InstaTray.app"));

        T.eq("off", Autostart.State.OFF, Autostart.status(List.of(), jar, true).state());
        T.eq("on", Autostart.State.ON, Autostart.status(entries.subList(0, 1), jar.toLowerCase().replace('\\', '/'), true).state());
        T.eq("otherCopy", new Autostart.Status(Autostart.State.OTHER, "D:\\Viejo\\InstaTray.jar"), Autostart.status(entries, jar, true));
        T.eq("unavailable", Autostart.State.UNAVAILABLE, Autostart.status(entries, null, true).state());

        String plist = Autostart.agentPlist("/Users/ana/Mis <apps> & más/InstaTray.app");
        T.check("plistEscaped", plist.contains("Mis &lt;apps&gt; &amp; más/InstaTray.app</string>") && plist.contains("<key>RunAtLoad</key><true/>"), plist);
        T.eq("plistApp", "/Users/ana/Mis <apps> & más/InstaTray.app", Autostart.agentApp(plist));
        T.check("plistNotOurs", Autostart.agentApp("<plist><string>/usr/bin/true</string></plist>") == null, "");
        T.eq("macOther", Autostart.State.OTHER, Autostart.status(
                List.of(new Autostart.Entry("agent", "p", "/Old/InstaTray.app")), "/Applications/InstaTray.app", false).state());
        T.eq("appOf", Paths.get("/A/InstaTray.app"), Autostart.appOf(Paths.get("/A/InstaTray.app/Contents/Resources/InstaTray.jar")));
        T.check("appOfLooseJar", Autostart.appOf(Paths.get("/A/build/InstaTray.jar")) == null, "");
        T.done();
    }
}
