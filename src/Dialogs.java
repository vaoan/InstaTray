import java.awt.Component;
import java.nio.file.Paths;
import javax.swing.Icon;
import javax.swing.ImageIcon;
import javax.swing.JOptionPane;

/** The app's yes/no questions. */
final class Dialogs {
    private Dialogs() {
    }

    /**
     * Yes/No in the app's language (JOptionPane's own buttons follow the system's), with the app's icon instead of
     * Java's generic one, like a macOS alert. yesByDefault false: Enter answers No (for questions that delete files).
     */
    static boolean confirm(Component parent, String question, boolean yesByDefault) {
        Object[] options = {Lang.t("Sí"), Lang.t("No")};
        return JOptionPane.showOptionDialog(parent, question, "InstaTray", JOptionPane.YES_NO_OPTION,
                JOptionPane.QUESTION_MESSAGE, appIcon(), options, yesByDefault ? options[0] : options[1]) == 0;
    }

    /** "Delete the file for good?" naming it; No by default. */
    static boolean confirmDeleteFile(Component parent, Job j) {
        String name = Paths.get(j.files.get(0)).getFileName().toString();
        return confirm(parent, Lang.f("Se borrará %s para siempre (no va a la Papelera). La descarga queda en la lista. ¿Seguir?",
                name), false);
    }

    private static Icon appIcon;

    /** The app's icon at the size of a macOS alert's (64 pt), sharp on Retina screens. */
    static synchronized Icon appIcon() {
        if (appIcon == null) {
            appIcon = new ImageIcon(new java.awt.image.BaseMultiResolutionImage(
                    AeroIcon.render(64), AeroIcon.render(128), AeroIcon.render(192)));
        }
        return appIcon;
    }
}
