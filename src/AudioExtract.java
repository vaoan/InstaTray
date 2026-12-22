import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.TimeUnit;

/**
 * "Extraer sonido" (Acciones of a download, user asked): saves the video's sound next to it with exactly the
 * quality it was downloaded with, in the smallest file that keeps it.
 * <ul>
 * <li>Sound already compressed (AAC, Opus, MP3…: nearly every download): the stream is copied as it is. Any
 *     encoder would either lose quality (lossy) or make it several times bigger (lossless).</li>
 * <li>Sound without loss (PCM, FLAC, ALAC…): it is encoded with every lossless encoder ffmpeg has (FLAC, ALAC,
 *     TTA, WavPack; plus the copy when it has a file format of its own) and the smallest file stays.</li>
 * </ul>
 * Never overwrites: an audio file already there is the answer. The plan is pure (AudioExtractTest); run() needs
 * ffmpeg and ffprobe.
 */
final class AudioExtract {
    private AudioExtract() {
    }

    enum Outcome { SAVED, ALREADY_THERE, NO_AUDIO, NO_FFMPEG, NO_FILE, FAILED }

    /**
     * file: the audio file (SAVED, ALREADY_THERE); codec: the video's sound as ffprobe names it ("aac"); encoder:
     * what wrote the file ("copy", "FLAC"…); tried: how many encoders competed (1 = just the copy).
     */
    record Result(Outcome outcome, Path file, String codec, String encoder, int tried) {
        static Result of(Outcome outcome) {
            return new Result(outcome, null, "", "", 0);
        }
    }

    /** One way of writing the sound: name to show, file extension, ffmpeg's codec arguments. */
    record Candidate(String name, String extension, List<String> codecArgs) {
    }

    static final String COPY = "copy";

    /** The file format that holds each codec on its own. Anything else is copied into Matroska audio (.mka). */
    private static final Map<String, String> OWN_FORMAT = Map.ofEntries(
            Map.entry("aac", "m4a"), Map.entry("alac", "m4a"), Map.entry("mp3", "mp3"), Map.entry("opus", "opus"),
            Map.entry("vorbis", "ogg"), Map.entry("flac", "flac"), Map.entry("ac3", "ac3"), Map.entry("eac3", "eac3"),
            Map.entry("wavpack", "wv"), Map.entry("tta", "tta"));

    private static final List<String> LOSSLESS = List.of("flac", "alac", "wavpack", "tta", "ape", "truehd", "mlp", "tak",
            "shorten", "wmalossless");

    /** No quality was thrown away when this sound was stored: re-encoding it without loss gives the same sound. */
    static boolean lossless(String codec) {
        String c = codec.toLowerCase(Locale.ROOT);
        return c.startsWith("pcm_") || LOSSLESS.contains(c);
    }

    /** The ways worth trying for a codec; the smallest result is kept. Always at least one. */
    static List<Candidate> candidates(String codec) {
        String c = codec.toLowerCase(Locale.ROOT);
        Candidate copy = new Candidate(COPY, OWN_FORMAT.getOrDefault(c, "mka"), List.of("-c:a", "copy"));
        if (!lossless(c)) return List.of(copy);
        List<Candidate> list = new ArrayList<>();
        if (OWN_FORMAT.containsKey(c)) list.add(copy); // already compressed without loss: it competes as it is
        if (!c.startsWith("pcm_f")) { // these three store whole numbers only: floating point would be rounded
            list.add(new Candidate("FLAC", "flac", List.of("-c:a", "flac", "-compression_level", "12")));
            list.add(new Candidate("ALAC", "m4a", List.of("-c:a", "alac")));
            list.add(new Candidate("TTA", "tta", List.of("-c:a", "tta")));
        }
        list.add(new Candidate("WavPack", "wv", List.of("-c:a", "wavpack", "-compression_level", "3")));
        return list;
    }

    /** "video.mp4" + "m4a" → "video.m4a", next to the video. */
    static Path target(Path video, String extension) {
        String name = video.getFileName().toString();
        int dot = name.lastIndexOf('.');
        String base = dot > 0 ? name.substring(0, dot) : name;
        if (name.substring(dot + 1).equalsIgnoreCase(extension)) base += ".audio"; // never the video's own name
        return video.resolveSibling(base + "." + extension);
    }

    /** ffmpeg's arguments to write one candidate (first audio track only; no video, subtitles or data). */
    static List<String> command(String ffmpeg, Path video, Candidate c, Path out) {
        List<String> cmd = new ArrayList<>(List.of(ffmpeg, "-hide_banner", "-nostdin", "-y", "-v", "error",
                "-i", video.toString(), "-map", "0:a:0", "-vn", "-sn", "-dn"));
        cmd.addAll(c.codecArgs());
        cmd.add(out.toString());
        return cmd;
    }

    /** ffprobe lives next to ffmpeg; null when it doesn't. */
    static Path ffprobe(String ffmpeg) {
        if (ffmpeg == null) return null;
        Path ff = Path.of(ffmpeg);
        Path probe = ff.resolveSibling(ff.getFileName().toString().replace("ffmpeg", "ffprobe"));
        return Files.isExecutable(probe) ? probe : null;
    }

    /** Index of the smallest size; -1 when none is above zero (failed encoders count as -1). */
    static int smallest(long[] sizes) {
        int best = -1;
        for (int i = 0; i < sizes.length; i++) {
            if (sizes[i] > 0 && (best < 0 || sizes[i] < sizes[best])) best = i;
        }
        return best;
    }

    /** Blocking (seconds for a copy; longer when encoders compete): never on the EDT. */
    static Result run(Path video, String ffmpeg, Map<String, String> env) throws InterruptedException {
        if (video == null || !Files.isRegularFile(video)) return Result.of(Outcome.NO_FILE);
        Path probe = ffprobe(ffmpeg);
        if (probe == null) return Result.of(Outcome.NO_FFMPEG);
        List<Path> temps = new ArrayList<>();
        try {
            String codec = output(List.of(probe.toString(), "-v", "error", "-select_streams", "a:0",
                    "-show_entries", "stream=codec_name", "-of", "csv=p=0", video.toString()), env).strip();
            if (codec.isEmpty() || codec.contains(" ") || codec.contains("\n")) return Result.of(Outcome.NO_AUDIO);
            List<Candidate> candidates = candidates(codec);
            for (Candidate c : candidates) {
                Path there = target(video, c.extension());
                if (Files.exists(there)) return new Result(Outcome.ALREADY_THERE, there, codec, "", 0);
            }
            long[] sizes = new long[candidates.size()];
            for (int i = 0; i < candidates.size(); i++) {
                Candidate c = candidates.get(i);
                Path temp = video.resolveSibling(video.getFileName() + ".sound" + i + ".temp." + c.extension());
                temps.add(temp);
                ProcessBuilder pb = new ProcessBuilder(command(ffmpeg, video, c, temp)).redirectErrorStream(true)
                        .redirectOutput(ProcessBuilder.Redirect.DISCARD);
                pb.environment().putAll(env);
                Process p = pb.start();
                p.getOutputStream().close();
                boolean ended;
                try {
                    ended = p.waitFor(30, TimeUnit.MINUTES);
                } catch (InterruptedException e) {
                    p.destroyForcibly().waitFor();
                    throw e;
                }
                if (!ended) p.destroyForcibly().waitFor();
                sizes[i] = ended && p.exitValue() == 0 && Files.isRegularFile(temp) ? Files.size(temp) : -1;
            }
            int best = smallest(sizes);
            if (best < 0) return new Result(Outcome.FAILED, null, codec, "", candidates.size());
            Path out = target(video, candidates.get(best).extension());
            Files.move(temps.get(best), out, StandardCopyOption.ATOMIC_MOVE);
            return new Result(Outcome.SAVED, out, codec, candidates.get(best).name(), candidates.size());
        } catch (IOException e) {
            return Result.of(Outcome.FAILED);
        } finally {
            for (Path t : temps) {
                try {
                    Files.deleteIfExists(t);
                } catch (IOException ignored) {
                }
            }
        }
    }

    private static String output(List<String> command, Map<String, String> env) throws IOException, InterruptedException {
        return Proc.run(command, env, StandardCharsets.UTF_8).text();
    }
}
