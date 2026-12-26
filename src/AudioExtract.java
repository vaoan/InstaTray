import java.nio.file.Path;

/**
 * Acciones → Sonido → "Extraer", as the window shows it: the answer of the back (back/app/src/audio.rs), which saves
 * the video's sound next to it with the quality it was downloaded with, in the smallest file that keeps it.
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

    /** The encoder name of a stream copy. */
    static final String COPY = "copy";
}
