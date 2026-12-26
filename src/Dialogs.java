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

    /** "Take it off the list?" naming the download; the files stay. Yes by default (nothing is deleted). */
    static boolean confirmRemove(Component parent, Job j) {
        return confirmRemove(parent, java.util.List.of(j));
    }

    static boolean confirmRemove(Component parent, java.util.List<Job> jobs) {
        String question = jobs.size() == 1
                ? Lang.f("¿Quitar «%s» de la lista de descargas?", shortened(JobView.title(jobs.get(0))))
                : Lang.f("¿Quitar %d descargas de la lista?", jobs.size());
        return confirm(parent, question, true);
    }

    private static String shortened(String s) {
        return s.length() <= 60 ? s : s.substring(0, 59) + "…";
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
