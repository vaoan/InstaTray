import java.awt.*;
import javax.swing.*;

/** A pop-up menu as a clear glass pill: "2 veces ⌄"; the options open in a menu under it. */
final class Choice<T> extends JComponent {
    java.util.function.Consumer<T> onChange = v -> {};
    private java.util.List<T> options;
    private final java.util.function.Function<T, String> text;
    private T value;
    private boolean hover;

    Choice(T[] options, java.util.function.Function<T, String> text) {
        this.options = java.util.List.of(options);
        this.text = text;
        value = options[0];
        setCursor(Cursor.getPredefinedCursor(Cursor.HAND_CURSOR));
        addMouseListener(new java.awt.event.MouseAdapter() {
            @Override
            public void mousePressed(java.awt.event.MouseEvent e) {
                JPopupMenu menu = new JPopupMenu();
                for (T o : Choice.this.options) {
                    JMenuItem item = new JCheckBoxMenuItem(text.apply(o), o.equals(value));
                    item.addActionListener(ev -> {
                        set(o);
                        onChange.accept(o);
                    });
                    menu.add(item);
                }
                Menus.style(menu);
                menu.show(Choice.this, 0, getHeight());
            }

            @Override
            public void mouseEntered(java.awt.event.MouseEvent e) {
                hover = true;
                repaint();
            }

            @Override
            public void mouseExited(java.awt.event.MouseEvent e) {
                hover = false;
                repaint();
            }
        });
    }

    T get() {
        return value;
    }

    /** New options (the window's site and author menus follow the list); the value stays as it is. */
    void setOptions(java.util.List<T> options) {
        if (options.equals(this.options)) return;
        this.options = java.util.List.copyOf(options);
        repaint(); // labels may carry counts
    }

    void set(T v) {
        value = v;
        repaint();
    }

    @Override
    public Dimension getPreferredSize() {
        if (isPreferredSizeSet()) return super.getPreferredSize(); // the window's compact sort menu
        FontMetrics fm = getFontMetrics(Fonts.BASE);
        int w = 0;
        for (T o : options) w = Math.max(w, fm.stringWidth(text.apply(o)));
        return new Dimension(Math.max(Form.CONTROL_W, w + 44), 28);
    }

    @Override
    protected void paintComponent(Graphics g0) {
        Graphics2D g = (Graphics2D) g0.create();
        g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
        g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
        Theme.Palette p = Theme.current();
        Glass.button(g, new Rectangle(0, 0, getWidth(), getHeight()), false, hover, Theme.isDark());
        g.setFont(Fonts.BASE);
        FontMetrics fm = g.getFontMetrics();
        g.setColor(p.buttonText());
        // long author names give way to the chevron
        g.drawString(PillButton.ellipsize(text.apply(value), fm, getWidth() - 14 - 30), 14,
                (getHeight() - 2 + fm.getAscent() - fm.getDescent()) / 2);
        // chevron
        double cx = getWidth() - 17, cy = (getHeight() - 2) / 2.0;
        g.setStroke(new BasicStroke(1.5f, BasicStroke.CAP_ROUND, BasicStroke.JOIN_ROUND));
        java.awt.geom.Path2D v = new java.awt.geom.Path2D.Double();
        v.moveTo(cx - 3.5, cy - 1.5);
        v.lineTo(cx, cy + 2);
        v.lineTo(cx + 3.5, cy - 1.5);
        g.setColor(p.secondary());
        g.draw(v);
        g.dispose();
    }
}
