import instatray.core.Site;
import java.awt.*;
import java.awt.event.MouseAdapter;
import java.awt.event.MouseEvent;
import java.util.EnumMap;
import java.util.Map;
import javax.swing.JComponent;

/**
 * The notice as a card: the site's tile, a bold line over a grey one (the video's title when known), the action
 * as a real button and a quiet ✕. Replaces a bare line of text with a blue link (user: "se ve feo").
 */
final class NoticeBanner extends JComponent {
    private final PillButton action;
    private final JComponent close = new JComponent() {
        @Override protected void paintComponent(Graphics g0) {
            Graphics2D g = (Graphics2D) g0.create();
            g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
            Theme.Palette p = Theme.current();
            if (hoverClose) {
                g.setColor(p.button());
                g.fill(new java.awt.geom.Ellipse2D.Double(0, 0, getWidth(), getHeight()));
            }
            Glyph.CROSS.paint(g, (getWidth() - 12) / 2.0, (getHeight() - 12) / 2.0, hoverClose ? p.text() : p.secondary());
            g.dispose();
        }
    };
    String shownAction = "";
    private String headline = "", detail = "";
    private Site site;
    private boolean hoverClose;
    private final Map<Site, Image> orbs = new EnumMap<>(Site.class);

    /** onAccept: the action button; onDismiss: the ✕. */
    NoticeBanner(Runnable onAccept, Runnable onDismiss) {
        action = new PillButton(Lang.key("Bajar de nuevo"), null, false, onAccept);
        setLayout(null);
        add(action);
        add(close);
        close.setCursor(Cursor.getPredefinedCursor(Cursor.HAND_CURSOR));
        Lang.tip(close, "Descartar");
        close.addMouseListener(new MouseAdapter() {
            @Override public void mouseEntered(MouseEvent e) { hoverClose = true; close.repaint(); }
            @Override public void mouseExited(MouseEvent e) { hoverClose = false; close.repaint(); }
            @Override public void mouseClicked(MouseEvent e) { onDismiss.run(); }
        });
    }

    void show(JobView.Notice n, String headline, String detail, Site site) {
        this.headline = headline;
        this.detail = detail;
        this.site = site;
        action.setLabel(n.kind() == JobView.Notice.Kind.ALREADY_DONE ? Lang.key("Bajar de nuevo") : Lang.key("Descargar"));
        this.shownAction = n.action();
        setToolTipText(detail);
        revalidate();
        repaint();
    }

    @Override public Dimension getPreferredSize() {
        return new Dimension(200, 52);
    }

    @Override public void doLayout() {
        Dimension a = action.getPreferredSize();
        int h = getHeight();
        close.setBounds(getWidth() - 12 - 24, (h - 24) / 2, 24, 24);
        action.setBounds(close.getX() - 8 - a.width, (h - a.height) / 2, a.width, a.height);
    }

    @Override protected void paintComponent(Graphics g0) {
        Graphics2D g = (Graphics2D) g0.create();
        g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
        g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
        g.setRenderingHint(RenderingHints.KEY_INTERPOLATION, RenderingHints.VALUE_INTERPOLATION_BICUBIC);
        Theme.Palette p = Theme.current();
        java.awt.geom.RoundRectangle2D card = new java.awt.geom.RoundRectangle2D.Double(0.5, 0.5, getWidth() - 1, getHeight() - 1, 14, 14);
        g.setColor(p.row());
        g.fill(card);
        g.setColor(p.separator());
        g.draw(card);
        int x = 12;
        if (site != null) {
            g.drawImage(orbs.computeIfAbsent(site, st -> AeroIcon.render(56, AeroIcon.palette(st), "")), x, (getHeight() - 28) / 2, 28, 28, null);
            x += 28 + 12;
        }
        int textW = action.getX() - 12 - x;
        g.setFont(Fonts.BOLD.deriveFont(12.5f));
        FontMetrics fb = g.getFontMetrics();
        g.setColor(p.text());
        g.drawString(PillButton.ellipsize(headline, fb, textW), x, getHeight() / 2 - 3);
        g.setFont(Fonts.SMALL);
        FontMetrics fs = g.getFontMetrics();
        g.setColor(p.secondary());
        g.drawString(PillButton.ellipsize(detail, fs, textW), x, getHeight() / 2 + fs.getAscent() - 1);
        g.dispose();
    }
}
