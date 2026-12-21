import java.awt.*;
import java.awt.event.ActionEvent;
import java.awt.event.KeyEvent;
import java.awt.image.BufferedImage;
import java.io.File;
import java.util.List;
import javax.imageio.ImageIO;
import javax.swing.*;
import javax.swing.border.EmptyBorder;
import instatray.core.Link;
import instatray.core.Site;

/**
 * "Acciones" of one download (the ⋯ button of its row): watch the video, whether the file is still where it was
 * saved, its quality against the one Ajustes gives its site now, and — when the file is there and the quality
 * differs — delete it and download it again with the new quality (user asked for it). Same layout as Ajustes.
 */
final class ActionsDialog {
    /** The path line keeps its end (the file name) within the window's width. */
    private static final int PATH_CHARS = 64;

    private final WindowHost host;
    private final Job job;
    private final JDialog dialog;
    private final JLabel fileState = value(SettingsDialog.BASE), filePath = help();
    private final JLabel fileQuality = value(SettingsDialog.BASE.deriveFont(Font.BOLD));
    private final JLabel settingQuality = value(SettingsDialog.BASE.deriveFont(Font.BOLD)), settingHelp = help();
    private final JLabel plannedQuality = value(SettingsDialog.BASE.deriveFont(Font.BOLD));
    private final JLabel redownloadHelp = help();
    private final DownloadsWindow.PillButton watch, reveal, redownload, deleteFile;
    private WindowHost.Inspection shown;

    ActionsDialog(Window owner, WindowHost host, Job job) {
        this.host = host;
        this.job = job;
        dialog = new JDialog(owner, Lang.t("Acciones"), Dialog.ModalityType.APPLICATION_MODAL);
        dialog.setDefaultCloseOperation(WindowConstants.DISPOSE_ON_CLOSE);
        watch = new DownloadsWindow.PillButton(Lang.key("Ver"), DownloadsWindow.Glyph.PLAY, true, this::watch);
        reveal = new DownloadsWindow.PillButton(Platform.revealLabel(Platform.WINDOWS), DownloadsWindow.Glyph.MAGNIFIER,
                false, this::reveal);
        redownload = new DownloadsWindow.PillButton(Lang.key("Volver a bajar"), DownloadsWindow.Glyph.RETRY, true,
                this::redownload);
        deleteFile = new DownloadsWindow.PillButton(Lang.key("Borrar archivo"), DownloadsWindow.Glyph.TRASH, false,
                this::deleteFile);
        deleteFile.setEnabled(false);
        watch.setEnabled(false);
        reveal.setEnabled(false);
        redownload.setEnabled(false);

        JPanel content = new JPanel();
        content.setLayout(new BoxLayout(content, BoxLayout.Y_AXIS));
        JLabel name = value(SettingsDialog.BASE);
        name.setText(DownloadsWindow.ellipsize(JobView.title(job), name.getFontMetrics(SettingsDialog.BASE), 240));
        name.setToolTipText(JobView.title(job));
        JLabel site = help();
        site.setText(InstaTray.label(job.link));
        JPanel buttons = new JPanel(new FlowLayout(FlowLayout.RIGHT, 6, 0));
        buttons.setOpaque(false);
        buttons.add(reveal);
        buttons.add(watch);
        SettingsDialog.card(content, Lang.key("Video"), SettingsDialog.option(name, site, buttons));
        SettingsDialog.card(content, Lang.key("Archivo"), SettingsDialog.option(fileState, filePath, deleteFile));
        SettingsDialog.card(content, Lang.key("Calidad"),
                SettingsDialog.option(SettingsDialog.title(Lang.key("Del archivo")),
                        SettingsDialog.help(Lang.key("La resolución del video que está en la carpeta.")), fileQuality),
                SettingsDialog.option(SettingsDialog.title(Lang.key("En Ajustes")), settingHelp, settingQuality),
                SettingsDialog.option(SettingsDialog.title(Lang.key("Si se baja hoy")),
                        SettingsDialog.help(Lang.key("Lo que el sitio ofrece ahora con la calidad de Ajustes.")), plannedQuality));
        SettingsDialog.card(content, Lang.key("Volver a bajar"),
                SettingsDialog.option(SettingsDialog.title(Lang.key("Borrar y volver a bajar")), redownloadHelp, redownload));

        JPanel top = new JPanel(new BorderLayout()); // keeps the cards at their own height
        top.add(content, BorderLayout.NORTH);
        JScrollPane scroll = SettingsDialog.scrolling(top);
        JPanel root = new JPanel(new BorderLayout());
        root.setBorder(new EmptyBorder(0, 20, 20, 20));
        root.add(scroll);

        InputMap im = root.getInputMap(JComponent.WHEN_IN_FOCUSED_WINDOW);
        im.put(KeyStroke.getKeyStroke(KeyEvent.VK_ESCAPE, 0), "close");
        im.put(KeyStroke.getKeyStroke(KeyEvent.VK_W, Toolkit.getDefaultToolkit().getMenuShortcutKeyMaskEx()), "close");
        root.getActionMap().put("close", new AbstractAction() {
            @Override
            public void actionPerformed(ActionEvent e) {
                dialog.dispose();
            }
        });
        dialog.setContentPane(root);
        show(null);
    }

    /** Asks the app for the file and qualities, shows the window (blocks: it is modal). */
    void open() {
        host.inspect(job, this::show);
        fit();
        dialog.setLocationRelativeTo(dialog.getOwner());
        dialog.setVisible(true);
    }

    /** i null: nothing known yet. */
    private void show(WindowHost.Inspection i) {
        shown = i;
        boolean exists = i != null && i.exists();
        if (i == null) {
            fileState.setText(Lang.t("Revisando…"));
            filePath.setText(" ");
        } else if (i.file() == null) {
            fileState.setText(job.isFinished() ? Lang.t("No dejó ningún archivo") : Lang.t("Todavía no se ha bajado"));
            filePath.setText(" ");
        } else {
            fileState.setText(exists ? Lang.t("Está en la carpeta donde se bajó") : Lang.t("Ya no está en esa ruta"));
            String path = i.file().toString();
            filePath.setText(path.length() > PATH_CHARS ? "…" + path.substring(path.length() - PATH_CHARS + 1) : path);
            filePath.setToolTipText(path);
        }
        fileState.setForeground(i != null && i.file() != null && !exists ? Theme.current().bad() : Theme.current().text());
        watch.setEnabled(exists);
        reveal.setEnabled(exists);
        deleteFile.setEnabled(exists && job.isFinished());

        if (i == null) {
            fileQuality.setText("…");
            settingQuality.setText("…");
            plannedQuality.setText("…");
            settingHelp.setText(" ");
        } else if (i.original()) {
            fileQuality.setText(exists ? heightText(i.fileHeight()) : "—");
            settingQuality.setText(Lang.t("Original"));
            plannedQuality.setText(Lang.t("Original"));
            settingHelp.setText(Lang.t("Esta red siempre baja el archivo original."));
        } else {
            fileQuality.setText(exists ? heightText(i.fileHeight()) : "—");
            settingQuality.setText(SettingsDialog.qualityText(i.setting()));
            settingHelp.setText(i.ownSetting() ? Lang.f("La propia de %s.", Lang.t(host.siteName(job.link.site())))
                    : Lang.t("La general (esta red no tiene una propia)."));
            plannedQuality.setText(i.plannedHeight() < 0 ? Lang.t("Revisando…") : heightText(i.plannedHeight()));
        }

        redownload.setEnabled(i != null && job.isFinished() && i.canRedownload());
        redownloadHelp.setText(redownloadReason(i));
        fileState.getParent().revalidate();
        if (dialog.isVisible()) fit();
        dialog.repaint();
    }

    /** Why "Volver a bajar" is or isn't offered. */
    private String redownloadReason(WindowHost.Inspection i) {
        if (!job.isFinished()) return Lang.t("Todavía no ha terminado de bajar.");
        if (i == null) return Lang.t("Revisando…");
        if (i.original()) return Lang.t("Esta red siempre baja el archivo original.");
        if (!i.exists()) return Lang.t("El archivo ya no está: usa Reintentar en su fila.");
        if (i.fileHeight() <= 0) return Lang.t("No se pudo leer la calidad del archivo.");
        if (i.differs()) {
            String target = i.plannedHeight() > 0 ? i.plannedHeight() + "p" : SettingsDialog.qualityText(i.setting());
            return Lang.f("Borra el archivo (%s) y lo baja en %s.", i.fileHeight() + "p", target);
        }
        if (i.plannedHeight() < 0) return Lang.t("Revisando qué ofrece el sitio…");
        return Lang.t("El archivo ya tiene la calidad de Ajustes.");
    }

    private static String heightText(int h) {
        return h > 0 ? h + "p" : Lang.t("No se pudo leer");
    }

    private void watch() {
        if (shown != null && shown.exists()) host.openUrl(shown.file().toString());
    }

    private void reveal() {
        if (shown != null && shown.exists()) host.revealInFinder(shown.file());
    }

    private void redownload() {
        if (shown == null || !shown.canRedownload()) return;
        String question = Lang.f("Se borrará %s y se bajará de nuevo. ¿Seguir?", shown.file().getFileName().toString());
        if (!DownloadsWindow.confirm(dialog, question, false)) return;
        host.redownload(job);
        dialog.dispose();
    }

    /** For good, not to the Trash; the row stays in the list (shown as gone). The window then shows the file gone. */
    private void deleteFile() {
        if (shown == null || !shown.exists() || !DownloadsWindow.confirmDeleteFile(dialog, job)) return;
        host.deleteFiles(job);
        host.inspect(job, this::show);
    }

    /** pack(), never taller than the screen. */
    private void fit() {
        SettingsDialog.paint(dialog.getContentPane(), Theme.current());
        fileState.setForeground(shown != null && shown.file() != null && !shown.exists() ? Theme.current().bad() : Theme.current().text());
        dialog.pack();
        GraphicsConfiguration gc = dialog.getGraphicsConfiguration();
        if (gc == null) return;
        Insets in = Toolkit.getDefaultToolkit().getScreenInsets(gc);
        int max = gc.getBounds().height - in.top - in.bottom - 20;
        if (dialog.getHeight() > max) dialog.setSize(dialog.getWidth() + 10, max);
    }

    private static JLabel value(Font f) {
        JLabel l = new JLabel(" ");
        l.setFont(f);
        return l;
    }

    private static JLabel help() {
        JLabel l = new JLabel(" ");
        l.setFont(SettingsDialog.HELP);
        l.putClientProperty("role", "help");
        return l;
    }

    // ---------------------------------------------------------------- --preview

    /** java ActionsDialog --preview DIR: actions-light.png (Spanish) and actions-dark.png (English). */
    public static void main(String[] args) throws Exception {
        if (args.length < 2 || !args[0].equals("--preview")) {
            System.err.println("usage: ActionsDialog --preview DIR");
            System.exit(2);
        }
        File dir = new File(args[1]);
        dir.mkdirs();
        EventQueue.invokeAndWait(() -> {
            try {
                for (boolean dark : new boolean[]{false, true}) {
                    Theme.force(dark);
                    Lang.force(dark);
                    Job j = new Job(new Link(Site.TWITCH, "twvod:2955796750", "https://www.twitch.tv/videos/2955796750"),
                            System.currentTimeMillis());
                    j.status = Job.Status.DONE;
                    j.title = "New beta patch - fool and necrobinder changes";
                    j.files = List.of("/Users/me/Documents/Videos/New_beta_patch_-_fool_and_necrobinder_changes_[v2955796750].mp4");
                    ActionsDialog a = new ActionsDialog(null, new DownloadsWindow.PreviewHost(false), j);
                    a.host.inspect(j, a::show);
                    a.fit();
                    Container cp = a.dialog.getContentPane();
                    DownloadsWindow.layoutAll(cp);
                    BufferedImage img = new BufferedImage(cp.getWidth() * 2, cp.getHeight() * 2, BufferedImage.TYPE_INT_ARGB);
                    Graphics2D g = img.createGraphics();
                    g.scale(2, 2);
                    cp.printAll(g);
                    g.dispose();
                    ImageIO.write(img, "png", new File(dir, dark ? "actions-dark.png" : "actions-light.png"));
                    a.dialog.dispose();
                }
            } catch (Exception e) {
                throw new RuntimeException(e);
            }
        });
        System.exit(0);
    }
}
