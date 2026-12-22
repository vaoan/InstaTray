import java.awt.*;
import java.awt.event.MouseAdapter;
import java.awt.event.MouseEvent;
import javax.swing.JComponent;

/** A small macOS-style switch (accent track when on); also used by the settings. */
final class Switch extends JComponent {
    Runnable onToggle = () -> {};
    private boolean on;

    Switch() {
        setCursor(Cursor.getPredefinedCursor(Cursor.HAND_CURSOR));
        addMouseListener(new MouseAdapter() {
            @Override
            public void mouseClicked(MouseEvent e) {
                onToggle.run();
            }
        });
    }

    boolean isOn() {
        return on;
    }

    void setOn(boolean on) {
        if (on == this.on) return;
        this.on = on;
        repaint();
    }

    @Override
    public Dimension getPreferredSize() {
        return new Dimension(30, 18);
    }

    @Override
    public Dimension getMinimumSize() {
        return getPreferredSize();
    }

    @Override
    public Dimension getMaximumSize() {
        return getPreferredSize();
    }

    @Override
    protected void paintComponent(Graphics g0) {
        Graphics2D g = (Graphics2D) g0.create();
        g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
        Glass.toggle(g, new Rectangle(1, (getHeight() - 16) / 2, 28, 16), on, Theme.isDark());
        g.dispose();
    }
}
