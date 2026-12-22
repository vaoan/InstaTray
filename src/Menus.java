import java.awt.*;
import java.awt.geom.Path2D;
import javax.swing.*;
import javax.swing.border.EmptyBorder;

/** Pop-up menus in the app's look. */
final class Menus {
    private Menus() {
    }

    /**
     * Pop-up menus in the window's palette. The Mac look paints a hovered item's text grey on the blue highlight
     * (barely readable, user noticed), so the items use the basic UI with the accent and its text colour.
     */
    static void style(JPopupMenu menu) {
        Theme.Palette p = Theme.current();
        menu.setBackground(p.row());
        menu.setBorder(BorderFactory.createCompoundBorder(BorderFactory.createLineBorder(p.buttonBorder()),
                new EmptyBorder(4, 0, 4, 0)));
        for (Component c : menu.getComponents()) {
            if (c instanceof JMenuItem mi) {
                mi.setUI(mi instanceof JCheckBoxMenuItem ? new javax.swing.plaf.basic.BasicCheckBoxMenuItemUI() {
                    @Override
                    protected void installDefaults() {
                        super.installDefaults();
                        selectionBackground = p.accent();
                        selectionForeground = p.accentText();
                        checkIcon = CHECK; // the Mac one is drawn whether the item is checked or not
                    }
                } : new javax.swing.plaf.basic.BasicMenuItemUI() {
                    @Override
                    protected void installDefaults() {
                        super.installDefaults();
                        selectionBackground = p.accent();
                        selectionForeground = p.accentText();
                        checkIcon = null;
                    }
                });
                mi.setFont(Fonts.BASE);
                mi.setOpaque(true);
                mi.setBackground(p.row());
                mi.setForeground(p.text());
                mi.setBorder(new EmptyBorder(3, 6, 3, 14));
            } else if (c instanceof JSeparator s) {
                s.setBackground(p.row());
                s.setForeground(p.separator());
            }
        }
    }

    /** ✓ in the item's text colour (white on the highlight), only when checked. */
    private static final Icon CHECK = new Icon() {
        @Override
        public void paintIcon(Component c, Graphics g0, int x, int y) {
            if (!(c instanceof AbstractButton b) || !b.isSelected()) return;
            Graphics2D g = (Graphics2D) g0.create();
            g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
            Theme.Palette p = Theme.current();
            g.setColor(b.getModel().isArmed() ? p.accentText() : p.text());
            g.setStroke(new BasicStroke(1.6f, BasicStroke.CAP_ROUND, BasicStroke.JOIN_ROUND));
            Path2D v = new Path2D.Double();
            v.moveTo(x + 2, y + 7);
            v.lineTo(x + 5, y + 10);
            v.lineTo(x + 11, y + 3);
            g.draw(v);
            g.dispose();
        }

        @Override
        public int getIconWidth() {
            return 14;
        }

        @Override
        public int getIconHeight() {
            return 13;
        }
    };

    static JMenuItem item(String label, Runnable r) {
        JMenuItem i = new JMenuItem(label);
        i.addActionListener(e -> r.run());
        return i;
    }
}
