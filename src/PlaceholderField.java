import java.awt.*;
import javax.swing.JTextField;

/** Text field with a grey hint while empty. */
final class PlaceholderField extends JTextField {
    private final String hint; // Spanish key

    PlaceholderField(String hint) {
        this.hint = hint;
    }

    @Override
    protected void paintComponent(Graphics g0) {
        Graphics2D bg = (Graphics2D) g0.create();
        bg.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
        Glass.field(bg, new Rectangle(0, 0, getWidth(), getHeight()), Theme.isDark(), hasFocus());
        bg.dispose();
        super.paintComponent(g0);
        if (!getText().isEmpty()) return;
        Graphics2D g = (Graphics2D) g0.create();
        g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
        g.setColor(Theme.current().secondary());
        g.setFont(getFont());
        Insets in = getInsets();
        FontMetrics fm = g.getFontMetrics();
        int textH = getHeight() - in.top - in.bottom; // centred like the text the field itself draws
        g.drawString(Lang.t(hint), in.left, in.top + (textH - fm.getHeight()) / 2 + fm.getAscent());
        g.dispose();
    }
}
