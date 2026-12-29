package instatray.core;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;

/** Probe without real libraries: no Python means no answers, a fake Python's answers, and the shebang reader. */
final class ProbeTest {
    public static void main(String[] args) throws Exception {
        Path dir = Check.tempDir("instatray-probe-test");
        Path tool = Files.writeString(dir.resolve("yt-dlp"), "#!/bin/sh\necho hi\n");
        Path plain = Files.writeString(dir.resolve("plain"), "no shebang\n");
        if (Check.POSIX) Check.eq("shebang", "/bin/sh", Probe.shebangPython(tool.toString()));
        else Check.skip("shebang", "no /bin/sh here; on Windows the app uses its venv's python.exe");
        Check.eq("noShebang", null, Probe.shebangPython(plain.toString()));
        Check.eq("missingTool", null, Probe.shebangPython(null));

        Probe probe = new Probe(t -> null, Map.of(), m -> { });
        Check.eq("noPythonNoLinks", List.of(), probe.links(List.of("https://www.nicovideo.jp/watch/sm9"), true));
        Check.that("creatorPlatformsOnly", Probe.CREATOR_PLATFORMS.contains("artstation")
                && !Probe.CREATOR_PLATFORMS.contains("kemono"), "");
        if (Check.POSIX) fakeLibraries(dir);
        else Check.skip("fakeLibraries", "the fake Python is a shell script");
        Check.done();
    }

    /** A fake Python that answers like the scripts would: the cache, EMBED, the key's id and the URL hash. */
    static void fakeLibraries(Path dir) throws Exception {
        Path py = Check.script(dir, "python", """
                shift 3
                case "$1" in
                  *,*) shift; for u in "$@"; do case "$u" in *artstation*) echo artstation;; *) echo -;; esac; done;;
                  *) for u in "$@"; do case "$u" in *nico*) printf 'Niconico\tsm9\n';; *vid*) printf 'Vid\t\n';; \
                       *page*) echo '*';; *) echo -;; esac; done;;
                esac
                """);
        Probe probe = new Probe(t -> py.toString(), Map.of(), m -> { });
        List<String> urls = List.of("https://nico.jp/watch/sm9", "https://vid.example/v/1",
                "https://www.artstation.com/artwork/x", "https://e.com/page", "https://e.com/none");
        List<Link> got = probe.links(urls, true);
        Check.eq("fakeKeys", List.of("ytdl:Niconico:sm9", "ytdl:Vid:" + Probe.hash("https://vid.example/v/1"),
                "gdl:artstation:https://www.artstation.com/artwork/x",
                "embed:e.com:" + Probe.hash("https://e.com/page")),
                got.stream().map(Link::key).toList());
        Check.eq("fakeNoEmbeds", 3, probe.links(urls, false).size());
        Check.eq("fakeGallerySite", Site.OTHER_GALLERY, got.get(2).site());
    }
}
