import instatray.core.Quality;
import java.awt.*;
import javax.swing.*;
import javax.swing.border.EmptyBorder;

/**
 * The layout of Ajustes and Acciones, after macOS System Settings: a grey caps header over a rounded card per
 * section, one row per option (title + grey help on the left, the control on the right).
 */
final class Form {
    static final Font HELP = Fonts.BASE.deriveFont(11f);
    static final Font HEADER = Fonts.BASE.deriveFont(Font.BOLD, 11f);
    /** Rows' side padding; the width menus and plain buttons share, so the controls form one column. */
    static final int PAD = 14, CONTROL_W = 120;

    private Form() {
    }

    /** Grey caps header, then a rounded card holding the rows, separated by inset hairlines. */
    static void card(JPanel root, String title, JComponent... rows) {
        JLabel h = Lang.upper(new JLabel(), title);
        h.setFont(HEADER);
        h.putClientProperty("role", "header");
        h.setBorder(new EmptyBorder(14, PAD, 6, 0));
        JPanel hr = new JPanel(new BorderLayout());
        hr.add(h);
        hr.setAlignmentX(Component.LEFT_ALIGNMENT);
        hr.setMaximumSize(new Dimension(Integer.MAX_VALUE, hr.getPreferredSize().height));
        root.add(hr);
        Card card = new Card();
        for (int i = 0; i < rows.length; i++) card.add(rows[i], i == 0);
        root.add(card);
    }

    static JComponent option(String title, String helpText, JComponent control) {
        return option(title(title), help(helpText), control);
    }

    /** One row: title over help on the left, the control right-aligned and vertically centred. */
    static JComponent option(JLabel title, JLabel help, JComponent control) {
        JPanel text = new JPanel();
        text.setOpaque(false);
        text.setLayout(new BoxLayout(text, BoxLayout.Y_AXIS));
        text.add(title);
        if (help != null) {
            text.add(Box.createVerticalStrut(2));
            text.add(help);
        }
        JPanel row = new JPanel(new GridBagLayout());
        row.setOpaque(false);
        row.setBorder(new EmptyBorder(10, PAD, 10, PAD));
        GridBagConstraints c = new GridBagConstraints();
        c.weightx = 1;
        c.fill = GridBagConstraints.HORIZONTAL;
        c.anchor = GridBagConstraints.WEST;
        row.add(text, c);
        if (control != null) {
            c.weightx = 0;
            c.fill = GridBagConstraints.NONE;
            c.anchor = GridBagConstraints.EAST;
            c.insets = new Insets(0, 16, 0, 0);
            row.add(control, c);
        }
        return row;
    }

    /** text: Spanish key. */
    static JLabel title(String text) {
        JLabel l = Lang.text(new JLabel(), text);
        l.setFont(Fonts.BASE);
        return l;
    }

    static JLabel help(String text) {
        JLabel l = Lang.text(new JLabel(), text);
        l.setFont(HELP);
        l.putClientProperty("role", "help");
        return l;
    }

    /** Vertical scroll only when needed; with room to spare it looks like the bare panel. */
    static JScrollPane scrolling(JComponent view) {
        JScrollPane scroll = new JScrollPane(view, ScrollPaneConstants.VERTICAL_SCROLLBAR_AS_NEEDED,
                ScrollPaneConstants.HORIZONTAL_SCROLLBAR_NEVER);
        scroll.setBorder(null);
        scroll.getVerticalScrollBar().setUnitIncrement(16);
        scroll.getVerticalScrollBar().setUI(new GlassScrollBar()); // the main window's thin bar
        scroll.getVerticalScrollBar().setPreferredSize(new Dimension(10, 0));
        return scroll;
    }

    static void paint(Component c, Theme.Palette p) {
        if (c instanceof JPanel || c instanceof JViewport) c.setBackground(p.window());
        if (c instanceof JLabel l) {
            Object role = l.getClientProperty("role");
            l.setForeground("help".equals(role) || "header".equals(role) ? p.secondary() : p.text());
        }
        if (c instanceof Container k) for (Component child : k.getComponents()) paint(child, p);
    }

    /** "Máxima", "1080p", "2160p (4K)". */
    static String qualityText(Quality q) {
        return switch (q) {
            case BEST -> Lang.t("Máxima");
            case P2160 -> "2160p (4K)";
            default -> q.label();
        };
    }

    /** The rounded section background (System Settings' grouped list). */
    static final class Card extends JPanel {
        Card() {
            setOpaque(false);
            setLayout(new BoxLayout(this, BoxLayout.Y_AXIS));
            setAlignmentX(Component.LEFT_ALIGNMENT);
        }

        void add(JComponent row, boolean firstRow) {
            row.setAlignmentX(Component.LEFT_ALIGNMENT);
            if (!firstRow) add(new Hairline());
            add(row);
            setMaximumSize(new Dimension(Integer.MAX_VALUE, getPreferredSize().height));
        }

        @Override
        protected void paintComponent(Graphics g0) {
            Graphics2D g = (Graphics2D) g0.create();
            g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
            Theme.Palette p = Theme.current();
            java.awt.geom.RoundRectangle2D r = new java.awt.geom.RoundRectangle2D.Double(.5, .5, getWidth() - 1, getHeight() - 1, 16, 16);
            g.setColor(p.row());
            g.fill(r);
            g.setColor(Theme.isDark() ? Glass.rgba(0xFFFFFF, 20) : Glass.rgba(0x000000, 22));
            g.draw(r);
            g.dispose();
        }
    }

    /** Separator between rows of a card, inset like macOS lists. */
    private static final class Hairline extends JComponent {
        Hairline() {
            setAlignmentX(Component.LEFT_ALIGNMENT);
        }

        @Override
        public Dimension getPreferredSize() {
            return new Dimension(WIDTH - 40, 1);
        }

        @Override
        public Dimension getMaximumSize() {
            return new Dimension(Integer.MAX_VALUE, 1);
        }

        @Override
        protected void paintComponent(Graphics g) {
            g.setColor(Theme.current().separator());
            g.fillRect(PAD, 0, getWidth() - PAD * 2, 1);
        }
    }
}
