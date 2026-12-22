import java.awt.Toolkit;
import java.awt.event.ActionEvent;
import java.awt.event.KeyEvent;
import javax.swing.AbstractAction;
import javax.swing.JComponent;
import javax.swing.KeyStroke;

/** Keyboard shortcuts of a window, whatever has the focus inside it. */
final class Keys {
    private Keys() {
    }

    /** shortcut: with the system's menu key (⌘ on macOS, Ctrl on Windows); otherwise the key alone. */
    static void on(JComponent root, int keyCode, boolean shortcut, Runnable action) {
        int modifiers = shortcut ? Toolkit.getDefaultToolkit().getMenuShortcutKeyMaskEx() : 0;
        KeyStroke stroke = KeyStroke.getKeyStroke(keyCode, modifiers);
        root.getInputMap(JComponent.WHEN_IN_FOCUSED_WINDOW).put(stroke, stroke);
        root.getActionMap().put(stroke, new AbstractAction() {
            @Override
            public void actionPerformed(ActionEvent e) {
                action.run();
            }
        });
    }

    /** Esc and the system's "close window" shortcut, the way dialogs close. */
    static void closeWith(JComponent root, Runnable close) {
        on(root, KeyEvent.VK_ESCAPE, false, close);
        on(root, KeyEvent.VK_W, true, close);
    }
}
