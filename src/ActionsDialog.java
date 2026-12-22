import java.awt.*;
import java.awt.event.ActionEvent;
import java.awt.event.KeyEvent;
import java.io.File;
import java.util.List;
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

    private final ActionsHost host;
    private final QueueHost queue;
    private final Job job;
    private final JDialog dialog;
    private final JLabel fileState = value(Fonts.BASE), filePath = help();
    private final JLabel fileQuality = value(Fonts.BASE.deriveFont(Font.BOLD));
    private final JLabel settingQuality = value(Fonts.BASE.deriveFont(Font.BOLD)), settingHelp = help();
    private final JLabel plannedQuality = value(Fonts.BASE.deriveFont(Font.BOLD));
    private final JLabel redownloadHelp = help();
    private final JLabel soundHelp = help();
    private final PillButton watch, reveal, redownload, deleteFile, extract;
    private boolean extracting;
    private AudioExtract.Result sound; // null until "Extraer" answers
    private ActionsHost.Inspection shown;

    ActionsDialog(Window owner, ActionsHost host, QueueHost queue, Job job) {
        this.host = host;
        this.queue = queue;
        this.job = job;
        dialog = new JDialog(owner, Lang.t("Acciones"), Dialog.ModalityType.APPLICATION_MODAL);
        dialog.setDefaultCloseOperation(WindowConstants.DISPOSE_ON_CLOSE);
        watch = button(Lang.key("Ver"), Glyph.PLAY, true, this::watch);
        reveal = button(Platform.revealLabel(Platform.WINDOWS), Glyph.MAGNIFIER, false, this::reveal);
        redownload = button(Lang.key("Volver a bajar"), Glyph.RETRY, true, this::redownload);
        deleteFile = button(Lang.key("Borrar archivo"), Glyph.TRASH, false, this::deleteFile);
        extract = button(Lang.key("Extraer"), null, false, this::extractSound);

        JPanel top = new JPanel(new BorderLayout()); // keeps the cards at their own height
        top.add(cards(), BorderLayout.NORTH);
        JPanel root = new JPanel(new BorderLayout());
        root.setBorder(new EmptyBorder(0, 20, 20, 20));
        root.add(Form.scrolling(top));
        Keys.closeWith(root, dialog::dispose);
        dialog.setContentPane(root);
        show(null);
    }

    /** Every button starts disabled: {@link #show} enables what the inspection allows. */
    private static PillButton button(String key, Glyph glyph, boolean primary, Runnable action) {
        PillButton b = new PillButton(key, glyph, primary, action);
        b.setEnabled(false);
        return b;
    }

    private JPanel cards() {
        JPanel content = new JPanel();
        content.setLayout(new BoxLayout(content, BoxLayout.Y_AXIS));
        JLabel name = value(Fonts.BASE);
        name.setText(PillButton.ellipsize(JobView.title(job), name.getFontMetrics(Fonts.BASE), 240));
        name.setToolTipText(JobView.title(job));
        JLabel site = help();
        site.setText(SiteNames.label(job.link));
        JPanel buttons = new JPanel(new FlowLayout(FlowLayout.RIGHT, 6, 0));
        buttons.setOpaque(false);
        buttons.add(reveal);
        buttons.add(watch);
        Form.card(content, Lang.key("Video"), Form.option(name, site, buttons));
        Form.card(content, Lang.key("Archivo"), Form.option(fileState, filePath, deleteFile));
        Form.card(content, Lang.key("Sonido"),
                Form.option(Form.title(Lang.key("Extraer sonido")), soundHelp, extract));
        Form.card(content, Lang.key("Calidad"),
                Form.option(Form.title(Lang.key("Del archivo")),
                        Form.help(Lang.key("La resolución del video que está en la carpeta.")), fileQuality),
                Form.option(Form.title(Lang.key("En Ajustes")), settingHelp, settingQuality),
                Form.option(Form.title(Lang.key("Si se baja hoy")),
                        Form.help(Lang.key("Lo que el sitio ofrece ahora con la calidad de Ajustes.")), plannedQuality));
        Form.card(content, Lang.key("Volver a bajar"),
                Form.option(Form.title(Lang.key("Borrar y volver a bajar")), redownloadHelp, redownload));
        return content;
    }

    /** Asks the app for the file and qualities, shows the window (blocks: it is modal). */
    void open() {
        host.inspect(job, this::show);
        fit();
        dialog.setLocationRelativeTo(dialog.getOwner());
        dialog.setVisible(true);
    }

    /** i null: nothing known yet. */
    private void show(ActionsHost.Inspection i) {
        shown = i;
        boolean exists = i != null && i.exists();
        showFile(i, exists);
        showQuality(i, exists);
        watch.setEnabled(exists);
        reveal.setEnabled(exists);
        deleteFile.setEnabled(exists && job.isFinished());
        extract.setEnabled(exists && job.isFinished() && !extracting);
        if (!extracting) soundHelp.setText(soundText());
        redownload.setEnabled(i != null && job.isFinished() && i.canRedownload());
        redownloadHelp.setText(redownloadReason(i));
        fileState.getParent().revalidate();
        if (dialog.isVisible()) fit();
        dialog.repaint();
    }

    private void showFile(ActionsHost.Inspection i, boolean exists) {
        filePath.setText(" ");
        if (i == null) {
            fileState.setText(Lang.t("Revisando…"));
        } else if (i.file() == null) {
            fileState.setText(job.isFinished() ? Lang.t("No dejó ningún archivo") : Lang.t("Todavía no se ha bajado"));
        } else {
            fileState.setText(exists ? Lang.t("Está en la carpeta donde se bajó") : Lang.t("Ya no está en esa ruta"));
            String path = i.file().toString();
            filePath.setText(path.length() > PATH_CHARS ? "…" + path.substring(path.length() - PATH_CHARS + 1) : path);
            filePath.setToolTipText(path);
        }
        fileState.setForeground(i != null && i.file() != null && !exists ? Theme.current().bad() : Theme.current().text());
    }

    private void showQuality(ActionsHost.Inspection i, boolean exists) {
        if (i == null) {
            fileQuality.setText("…");
            settingQuality.setText("…");
            plannedQuality.setText("…");
            settingHelp.setText(" ");
            return;
        }
        fileQuality.setText(exists ? heightText(i.fileHeight()) : "—");
        if (i.original()) {
            settingQuality.setText(Lang.t("Original"));
            plannedQuality.setText(Lang.t("Original"));
            settingHelp.setText(Lang.t("Esta red siempre baja el archivo original."));
        } else {
            settingQuality.setText(Form.qualityText(i.setting()));
            settingHelp.setText(i.ownSetting() ? Lang.f("La propia de %s.", SiteNames.display(job.link.site()))
                    : Lang.t("La general (esta red no tiene una propia)."));
            plannedQuality.setText(i.plannedHeight() < 0 ? Lang.t("Revisando…") : heightText(i.plannedHeight()));
        }
    }

    /** Why "Volver a bajar" is or isn't offered. */
    private String redownloadReason(ActionsHost.Inspection i) {
        if (!job.isFinished()) return Lang.t("Todavía no ha terminado de bajar.");
        if (i == null) return Lang.t("Revisando…");
        if (i.original()) return Lang.t("Esta red siempre baja el archivo original.");
        if (!i.exists()) return Lang.t("El archivo ya no está: usa Reintentar en su fila.");
        if (i.fileHeight() <= 0) return Lang.t("No se pudo leer la calidad del archivo.");
        if (i.differs()) {
            String target = i.plannedHeight() > 0 ? i.plannedHeight() + "p" : Form.qualityText(i.setting());
            return Lang.f("Borra el archivo (%s) y lo baja en %s.", i.fileHeight() + "p", target);
        }
        if (i.plannedHeight() < 0) return Lang.t("Revisando qué ofrece el sitio…");
        return Lang.t("El archivo ya tiene la calidad de Ajustes.");
    }

    private static String heightText(int h) {
        return h > 0 ? h + "p" : Lang.t("No se pudo leer");
    }

    private void watch() {
        if (shown != null && shown.exists()) Opener.open(shown.file().toString());
    }

    private void reveal() {
        if (shown != null && shown.exists()) Opener.reveal(shown.file());
    }

    /** The grey line under "Extraer sonido": what it does, then what it did. */
    private String soundText() {
        if (sound == null) return Lang.t("Guarda solo el sonido junto al video, con la calidad con que se bajó.");
        String name = sound.file() == null ? "" : sound.file().getFileName().toString();
        if (name.length() > 40) name = "…" + name.substring(name.length() - 39);
        return switch (sound.outcome()) {
            case SAVED -> sound.encoder().equals(AudioExtract.COPY)
                    ? Lang.f("Guardado %s: %s tal como se bajó, sin recomprimir.", name, sound.codec().toUpperCase(java.util.Locale.ROOT))
                    : Lang.f("Guardado %s: sin pérdida con %s, el más pequeño de %d.", name, sound.encoder(), sound.tried());
            case ALREADY_THERE -> Lang.f("Ya estaba en la carpeta: %s", name);
            case NO_AUDIO -> Lang.t("Este video no tiene sonido.");
            case NO_FFMPEG -> Lang.t("Falta ffmpeg: pulsa «Instalar o actualizar» en Ajustes.");
            case NO_FILE -> Lang.t("El archivo ya no está.");
            case FAILED -> Lang.t("No se pudo extraer el sonido.");
        };
    }

    /** A second click, with the audio already there, shows it in its folder. */
    private void extractSound() {
        if (shown == null || !shown.exists() || extracting) return;
        extracting = true;
        extract.setEnabled(false);
        soundHelp.setText(Lang.t("Extrayendo el sonido…"));
        host.extractAudio(job, result -> {
            extracting = false;
            sound = result;
            soundHelp.setText(soundText());
            soundHelp.setToolTipText(result.file() == null ? null : result.file().toString());
            extract.setEnabled(shown != null && shown.exists());
            if (result.outcome() == AudioExtract.Outcome.ALREADY_THERE) Opener.reveal(result.file());
            if (dialog.isVisible()) fit();
        });
    }

    private void redownload() {
        if (shown == null || !shown.canRedownload()) return;
        String question = Lang.f("Se borrará %s y se bajará de nuevo. ¿Seguir?", shown.file().getFileName().toString());
        if (!Dialogs.confirm(dialog, question, false)) return;
        queue.redownload(job);
        dialog.dispose();
    }

    /** For good, not to the Trash; the row stays in the list (shown as gone). The window then shows the file gone. */
    private void deleteFile() {
        if (shown == null || !shown.exists() || !Dialogs.confirmDeleteFile(dialog, job)) return;
        queue.deleteFiles(job);
        host.inspect(job, this::show);
    }

    /** pack(), never taller than the screen. */
    private void fit() {
        Form.paint(dialog.getContentPane(), Theme.current());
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
        l.setFont(Form.HELP);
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
                    ActionsDialog a = new ActionsDialog(null, new PreviewHost(false), new PreviewHost(false), j);
                    a.host.inspect(j, a::show);
                    a.fit();
                    Container cp = a.dialog.getContentPane();
                    Previews.png(cp, new File(dir, dark ? "actions-dark.png" : "actions-light.png"));
                    a.dialog.dispose();
                }
            } catch (Exception e) {
                throw new RuntimeException(e);
            }
        });
        System.exit(0);
    }
}
