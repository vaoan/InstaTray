import java.awt.*;
import java.awt.event.MouseAdapter;
import java.awt.event.MouseEvent;
import javax.swing.JComponent;

/** A filter pill: "Fallidas 2"; the selected one is dark (light theme) or light (dark theme). */
final class Chip extends JComponent {
    private final JobView.Filter f;
    private boolean on;
    private int count;

    Chip(JobView.Filter f, Runnable onClick) {
        this.f = f;
        setCursor(Cursor.getPredefinedCursor(Cursor.HAND_CURSOR));
        addMouseListener(new MouseAdapter() {
            @Override
            public void mouseClicked(MouseEvent e) {
                onClick.run();
            }
        });
    }

    void set(boolean on, int count) {
        if (on == this.on && count == this.count) return;
        this.on = on;
        this.count = count;
        revalidate();
        repaint();
    }

    private String text() {
        return f.text() + "  " + count;
    }

    @Override
    public Dimension getPreferredSize() {
        return new Dimension(getFontMetrics(Fonts.SMALL).stringWidth(text()) + 24, 26);
    }

    @Override
    protected void paintComponent(Graphics g0) {
        Graphics2D g = (Graphics2D) g0.create();
        g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
        g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
        Theme.Palette p = Theme.current();
        Glass.chip(g, new Rectangle(1, 1, getWidth() - 2, getHeight() - 2), on, Theme.isDark());
        g.setFont(Fonts.SMALL);
        FontMetrics fm = g.getFontMetrics();
        int y = (getHeight() + fm.getAscent() - fm.getDescent()) / 2;
        Color ink = on ? p.chipOnText() : p.text();
        g.setColor(ink);
        g.drawString(f.text(), 11, y);
        g.setColor(on ? mix(ink, p.chipOn(), 0.4) : p.secondary());
        g.drawString(String.valueOf(count), 11 + fm.stringWidth(f.text() + "  "), y);
        g.dispose();
    }

    private static Color mix(Color a, Color b, double t) {
        return new Color((int) (a.getRed() * (1 - t) + b.getRed() * t), (int) (a.getGreen() * (1 - t) + b.getGreen() * t),
                (int) (a.getBlue() * (1 - t) + b.getBlue() * t));
    }
}
