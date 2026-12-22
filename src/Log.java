import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.time.LocalDateTime;
import java.time.format.DateTimeFormatter;

/** The app's log file (tray menu → "Ver registro"): one timestamped line per call. */
final class Log {
    private static final DateTimeFormatter STAMP = DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm:ss");
    private static volatile Path file = Platform.stateDir().resolve("instatray.log");

    private Log() {
    }

    static Path file() {
        return file;
    }

    /** Where the lines go from now on; null = nowhere (tests must not write into the user's log). */
    static void to(Path target) {
        file = target;
    }

    static synchronized void write(String line) {
        Path target = file;
        if (target == null) return;
        try {
            Files.writeString(target, LocalDateTime.now().format(STAMP) + " " + line + "\n", StandardCharsets.UTF_8,
                    StandardOpenOption.CREATE, StandardOpenOption.APPEND);
        } catch (IOException ignored) {
        }
    }
}
