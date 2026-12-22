import java.awt.Font;

/** The fonts of everything the app paints itself. */
final class Fonts {
    static final Font BASE = new Font(Font.SANS_SERIF, Font.PLAIN, 13);
    static final Font SMALL = BASE.deriveFont(12f);
    static final Font BOLD = BASE.deriveFont(Font.BOLD);

    private Fonts() {
    }
}
