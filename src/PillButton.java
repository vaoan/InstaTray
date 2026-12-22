import java.awt.*;
import java.awt.event.MouseAdapter;
import java.awt.event.MouseEvent;
import javax.swing.JComponent;

/** A painted button that sizes itself to its label. */
final class PillButton extends JComponent {
    private String label;
    private final Glyph glyph;
    private final boolean primary;
    private boolean hover;

    /** label: the Spanish text, painted in the current language (pass it through Lang.key). */
    PillButton(String label, Glyph glyph, boolean primary, Runnable action) {
        this.label = label;
        this.glyph = glyph;
        this.primary = primary;
        setCursor(Cursor.getPredefinedCursor(Cursor.HAND_CURSOR));
        addMouseListener(new MouseAdapter() {
            @Override
            public void mouseEntered(MouseEvent e) {
                hover = true;
                repaint();
            }

            @Override
            public void mouseExited(MouseEvent e) {
                hover = false;
                repaint();
            }

            @Override
            public void mouseClicked(MouseEvent e) {
                if (isEnabled()) action.run();
            }
        });
    }

    /** A new Spanish key (Lang.key), e.g. the notice's action. */
    void setLabel(String label) {
        this.label = label;
        revalidate();
        repaint();
    }

    @Override
    public void setEnabled(boolean enabled) {
        super.setEnabled(enabled);
        setCursor(Cursor.getPredefinedCursor(enabled ? Cursor.HAND_CURSOR : Cursor.DEFAULT_CURSOR));
        repaint();
    }

    @Override
    public Dimension getPreferredSize() {
        if (isPreferredSizeSet()) return super.getPreferredSize(); // fixed to a row column's width
        FontMetrics fm = getFontMetrics(primary ? Fonts.SMALL.deriveFont(Font.BOLD) : Fonts.SMALL);
        return new Dimension(fm.stringWidth(Lang.t(label)) + 28 + (glyph == null ? 0 : 18), 28);
    }

    @Override
    protected void paintComponent(Graphics g0) {
        Graphics2D g = (Graphics2D) g0.create();
        g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
        g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
        if (!isEnabled()) g.setComposite(AlphaComposite.getInstance(AlphaComposite.SRC_OVER, 0.45f));
        paintButton(g, new Rectangle(0, 0, getWidth(), getHeight()), label, glyph, primary, hover && isEnabled(), Theme.current());
        g.dispose();
    }

    /** The text cut with "…" so it fits the width. */
    static String ellipsize(String s, FontMetrics fm, int width) {
        if (width <= 0) return "";
        if (fm.stringWidth(s) <= width) return s;
        int lo = 0, hi = s.length();
        while (lo < hi) {
            int mid = (lo + hi + 1) / 2;
            if (fm.stringWidth(s.substring(0, mid) + "…") <= width) lo = mid;
            else hi = mid - 1;
        }
        return s.substring(0, lo) + "…";
    }

    /** A rounded button: accent fill for the primary one, plain with a border otherwise; icon + label centred. */
    static void paintButton(Graphics2D g, Rectangle r, String label, Glyph glyph, boolean primary, boolean hover, Theme.Palette p) {
        boolean dark = Theme.isDark();
        Glass.button(g, r, primary, hover, dark);
        Color ink = primary ? p.accentText() : p.buttonText();
        g.setFont(primary ? Fonts.SMALL.deriveFont(Font.BOLD) : Fonts.SMALL);
        FontMetrics fm = g.getFontMetrics();
        int iconW = glyph == null ? 0 : 12 + 6;
        String text = ellipsize(Lang.t(label), fm, r.width - 16 - iconW); // label = Spanish key
        int total = iconW + fm.stringWidth(text);
        int x = r.x + (r.width - total) / 2;
        int y = r.y + (r.height - 2 + fm.getAscent() - fm.getDescent()) / 2; // the pill sits 2px above its shadow
        if (glyph != null) glyph.paint(g, x, r.y + (r.height - 14) / 2.0, ink);
        g.setColor(ink);
        g.drawString(text, x + iconW, y);
    }
}
