import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Properties;

/** settings.properties in the app's state folder: read whole, saved one key at a time. */
final class Settings {
    private static final Path FILE = Platform.stateDir().resolve("settings.properties");

    private Settings() {
    }

    /** value null: the setting is removed. */
    static synchronized void save(String key, String value) {
        Properties props = load();
        if (value == null) props.remove(key);
        else props.setProperty(key, value);
        try (OutputStream out = Files.newOutputStream(FILE)) {
            props.store(out, "InstaTray settings");
        } catch (IOException e) {
            Log.write("ERROR saving settings: " + e);
        }
    }

    static Properties load() {
        Properties props = new Properties();
        if (Files.exists(FILE)) {
            try (InputStream in = Files.newInputStream(FILE)) {
                props.load(in);
            } catch (IOException ignored) {
            }
        }
        return props;
    }
}
