import java.awt.Graphics;
import java.awt.Graphics2D;
import java.awt.LayoutManager;
import javax.swing.JPanel;

/** Toolbar, chip band or status bar: paints the glass gradient of the current theme behind its children. */
final class GlassPanel extends JPanel {
    enum Kind { TOOLBAR, BAND, FOOTER }

    private final Kind kind;

    GlassPanel(Kind kind, LayoutManager layout) {
        super(layout);
        this.kind = kind;
        setOpaque(true);
    }

    @Override
    protected void paintComponent(Graphics g0) {
        Graphics2D g = (Graphics2D) g0.create();
        boolean dark = Theme.isDark();
        switch (kind) {
            case TOOLBAR -> Glass.chrome(g, getWidth(), getHeight(), dark);
            case BAND -> Glass.band(g, getWidth(), getHeight(), dark);
            case FOOTER -> Glass.footer(g, getWidth(), getHeight(), dark);
        }
        g.dispose();
    }
}
