package instatray.core;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.regex.Pattern;

/** What a download leaves on disk when it does not end well: recognising it, deleting it, and telling a full disk. */
final class Leftovers {
    private Leftovers() {
    }

    /**
     * Removes what a stopped download left behind (.part, .ytdl, unmerged streams). macOS privacy (TCC) may not let
     * the app list the folder, but files can be removed by exact path, so it deletes the paths the tool announced.
     */
    static void deletePartials(List<String> destinations, Fetch.Listener l) {
        deletePartials(destinations, 0, l);
    }

    /**
     * Also the fragment files of a download with concurrent fragments ("dest.part-Frag7", "dest.part-Frag7.part"),
     * by exact name (the folder may not be listable): left behind they were reused by the next run, even one at
     * another quality, which mixed resolutions in one file.
     */
    static void deletePartials(List<String> destinations, int fragments, Fetch.Listener l) {
        List<String> paths;
        synchronized (destinations) {
            paths = new ArrayList<>(destinations);
        }
        for (String d : paths) {
            for (String candidate : new String[]{d, d + ".part", d + ".ytdl", d + ".part.ytdl"}) {
                try {
                    if (Files.deleteIfExists(Path.of(candidate))) l.log("Deleted partial " + candidate);
                } catch (IOException | RuntimeException e) {
                    l.log("ERROR deleting " + candidate + ": " + e);
                }
            }
            int deleted = 0;
            for (int i = 1; i <= fragments; i++) {
                for (String frag : new String[]{d + ".part-Frag" + i, d + ".part-Frag" + i + ".part"}) {
                    try {
                        if (Files.deleteIfExists(Path.of(frag))) deleted++;
                    } catch (IOException | RuntimeException ignored) {
                    }
                }
            }
            if (deleted > 0) l.log("Deleted " + deleted + " fragment files of " + d);
        }
    }

    /**
     * A file the tools leave only while working, so one found when nothing runs is a leftover: "x.mp4.part",
     * "x.mp4.ytdl", "x.mp4.part-Frag12", "x.mp4.part-Frag12.part", "x.temp.mp4" (yt-dlp's fixup), "x.mp4.part.ytdl".
     * Finished videos and yt-dlp's per-format intermediates ("x.f137.mp4") are never counted: those may be wanted.
     */
    static boolean isLeftover(String fileName) {
        return LEFTOVER.matcher(fileName).find();
    }

    private static final Pattern LEFTOVER =
            Pattern.compile("(\\.part|\\.ytdl|\\.part-Frag\\d+(\\.part)?|\\.temp\\.[A-Za-z0-9]{2,4})$");

    /** The temporary cookie copies {@link Fetch#run} writes ("instatray-cookies-123.txt"), deleted when a run ends. */
    static boolean isCookieCopy(String fileName) {
        return fileName.matches("instatray-cookies-\\d+\\.txt");
    }

    /** Free space below this is "the disk is full" for a failure that doesn't say why. */
    static final long MIN_FREE_BYTES = 512L * 1024 * 1024;

    /**
     * A failure with this little space left is the disk's: a run needs room for its biggest file again (a fixup or a
     * merge writes a new copy), and ffmpeg's "Conversion failed!" doesn't always say it ran out.
     */
    static boolean lowOnSpace(long usableBytes, long biggestFile) {
        return usableBytes >= 0 && usableBytes < Math.max(MIN_FREE_BYTES, biggestFile);
    }

    /** lowOnSpace for the output folder and the files the run announced; false when the space can't be read. */
    static boolean lowOnSpace(Path outDir, List<String> destinations) {
        long biggest = 0;
        List<String> paths;
        synchronized (destinations) {
            paths = new ArrayList<>(destinations);
        }
        for (String d : paths) {
            for (String f : new String[]{d, d + ".part"}) {
                try {
                    Path p = Path.of(f);
                    if (Files.isRegularFile(p)) biggest = Math.max(biggest, Files.size(p));
                } catch (IOException | RuntimeException ignored) {
                }
            }
        }
        try {
            return lowOnSpace(Files.getFileStore(outDir).getUsableSpace(), biggest);
        } catch (IOException | RuntimeException e) {
            return false;
        }
    }
}
