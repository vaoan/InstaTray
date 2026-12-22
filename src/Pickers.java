import java.awt.Dialog;
import java.awt.FileDialog;
import java.awt.Frame;
import java.awt.Window;
import java.nio.file.Path;
import java.nio.file.Paths;
import javax.swing.JFileChooser;
import javax.swing.filechooser.FileNameExtensionFilter;

/** The system's "choose a folder" / "choose a file" dialogs. Null when the user cancels. */
final class Pickers {
    private Pickers() {
    }

    static Path folder(Window owner, String title, Path start) {
        if (Platform.WINDOWS) { // FileDialog cannot pick folders on Windows
            JFileChooser fc = new JFileChooser(start.toFile());
            fc.setDialogTitle(title);
            fc.setFileSelectionMode(JFileChooser.DIRECTORIES_ONLY);
            return fc.showOpenDialog(owner) == JFileChooser.APPROVE_OPTION ? fc.getSelectedFile().toPath() : null;
        }
        // Native macOS folder picker
        System.setProperty("apple.awt.fileDialogForDirectories", "true");
        try {
            return macDialog(owner, title, start);
        } finally {
            System.setProperty("apple.awt.fileDialogForDirectories", "false");
        }
    }

    /** filterName/extension: what the Windows chooser offers ("cookies (*.txt)", "txt"). */
    static Path file(Window owner, String title, Path start, String filterName, String extension) {
        if (Platform.WINDOWS) { // the same chooser as the folder's
            JFileChooser fc = new JFileChooser(start.toFile());
            fc.setDialogTitle(title);
            fc.setFileFilter(new FileNameExtensionFilter(filterName, extension));
            return fc.showOpenDialog(owner) == JFileChooser.APPROVE_OPTION ? fc.getSelectedFile().toPath() : null;
        }
        return macDialog(owner, title, start);
    }

    private static Path macDialog(Window owner, String title, Path start) {
        FileDialog fd = owner instanceof Dialog d ? new FileDialog(d, title, FileDialog.LOAD)
                : new FileDialog(owner instanceof Frame f ? f : null, title, FileDialog.LOAD);
        fd.setDirectory(start.toString());
        fd.setVisible(true);
        return fd.getFile() == null ? null : Paths.get(fd.getDirectory(), fd.getFile());
    }
}
