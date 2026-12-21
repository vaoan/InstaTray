import instatray.core.Link;
import instatray.core.Site;
import java.awt.*;
import java.awt.event.*;
import java.awt.geom.*;
import java.awt.image.BufferedImage;
import java.io.File;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.EnumMap;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.function.Consumer;
import java.util.function.Predicate;
import javax.imageio.ImageIO;
import javax.swing.*;
import javax.swing.Timer;
import javax.swing.border.EmptyBorder;

/**
 * The app's only window: a link field, filter chips, one row per download with its buttons in a fixed column,
 * a footer whose actions depend on the filter, and a collapsible "Detalles" panel with yt-dlp's output.
 * Everything custom-painted reads Theme.current(), so dark mode is a repaint.
 */
final class DownloadsWindow {

    private static final int ROW_H = 54;
    private static final Font BASE = new Font(Font.SANS_SERIF, Font.PLAIN, 13);
    private static final Font SMALL = BASE.deriveFont(12f);
    private static final Font BOLD = BASE.deriveFont(Font.BOLD);

    private final WindowHost host;
    private final Runnable openSettings;
    private final JFrame frame = new JFrame("InstaTray");
    private final Rows rows = new Rows();
    private final PlaceholderField field = new PlaceholderField(Lang.key("Pega un enlace…"));
    private final JLabel fieldMessage = new JLabel(" ");
    private final JPanel noticeRow = new JPanel();
    private final NoticeBanner banner = new NoticeBanner();
    private JobView.Notice shownNotice;
    private final JPanel chips = new JPanel(new FlowLayout(FlowLayout.LEFT, 6, 0));
    private final Map<JobView.Filter, Chip> chipFor = new EnumMap<>(JobView.Filter.class);
    private final JPanel footerRight = new JPanel(new FlowLayout(FlowLayout.RIGHT, 0, 0));
    private final JLabel watchLabel = new JLabel();
    private final Switch watchSwitch = new Switch();
    private final JLabel folderLabel = new JLabel();
    private final JPanel details = new JPanel(new BorderLayout());
    private final JTextArea output = new JTextArea();
    private final List<JComponent> themed = new ArrayList<>();
    private JobView.Filter filter = JobView.Filter.ALL;
    private Timer messageTimer;
    private Job shownOutputFor;
    private String shownOutput = "";
    private String footerKey = "";
    private int ticks;
    private Timer animation;
    /** Reloads the rows every 500 ms, only while the window is visible. */
    private Timer poll;

    DownloadsWindow(WindowHost host, Runnable openSettings) {
        this.host = host;
        this.openSettings = openSettings;
        frame.setDefaultCloseOperation(WindowConstants.HIDE_ON_CLOSE); // closing only hides; app keeps running
        frame.setIconImage(AeroIcon.render(256));

        JPanel root = panel(new BorderLayout());
        root.add(top(), BorderLayout.NORTH);
        root.add(list(), BorderLayout.CENTER);
        JPanel south = panel(new BorderLayout());
        south.add(detailsPanel(), BorderLayout.CENTER);
        south.add(footer(), BorderLayout.SOUTH);
        root.add(south, BorderLayout.SOUTH);
        frame.setContentPane(root);
        details.setVisible(host.detailsOpen());

        InputMap im = root.getInputMap(JComponent.WHEN_IN_FOCUSED_WINDOW);
        int menu = Toolkit.getDefaultToolkit().getMenuShortcutKeyMaskEx();
        im.put(KeyStroke.getKeyStroke(KeyEvent.VK_COMMA, menu), "settings");
        im.put(KeyStroke.getKeyStroke(KeyEvent.VK_W, menu), "close");
        root.getActionMap().put("settings", action(openSettings));
        root.getActionMap().put("close", action(() -> frame.setVisible(false)));

        frame.setSize(720, 520);
        frame.setMinimumSize(new Dimension(560, 360));
        frame.setLocationRelativeTo(null);
        applyTheme();
        reload();

        // Poll while visible: cheap, and avoids wiring listeners through the worker thread
        poll = new Timer(500, e -> {
            if (!frame.isVisible()) {
                poll.stop(); // show() starts it again: a hidden window costs no wakeups
                return;
            }
            reload();
            if (++ticks % 6 == 0) {
                CompletableFuture.runAsync(Theme::refresh); // dark mode switched while open
                host.checkFiles(); // a video moved or deleted meanwhile shows as failed, with Reintentar
            }
        });
        poll.start();
        Theme.addListener(this::applyTheme);
        Lang.addListener(this::applyLanguage);

        // progress bars shimmer: repaint only the downloading rows; reload() runs it only while one shows
        animation = new Timer(40, e -> {
            if (!frame.isVisible()) {
                animation.stop();
                return;
            }
            for (int i = 0; i < rows.model.size(); i++) {
                if (rows.model.get(i).status == Job.Status.DOWNLOADING) {
                    Rectangle cell = rows.list.getCellBounds(i, i);
                    if (cell != null) rows.list.repaint(cell);
                }
            }
        });
    }

    /** Painted texts translate themselves at paint time; labels set from code are recomputed. */
    private void applyLanguage() {
        Lang.relabel(frame.getContentPane());
        footerKey = "";
        watchLabel.setText(""); // forces reload() to set and re-measure it
        shownOutput = "";
        shownOutputFor = null;
        fieldMessage.setVisible(false); // it was written in the other language
        reload();
        chips.revalidate();
        frame.getContentPane().revalidate();
        frame.getContentPane().repaint();
    }

    JFrame frame() {
        return frame;
    }

    void show(JobView.Filter f) {
        CompletableFuture.runAsync(Theme::refresh);
        setFilter(f);
        frame.setVisible(true);
        if (!poll.isRunning()) poll.start();
        frame.setState(Frame.NORMAL);
        frame.toFront();
        try {
            Desktop.getDesktop().requestForeground(true);
        } catch (Exception ignored) {
        }
    }

    /** One line under the link field; clears itself after 6 s. */
    void showFieldMessage(String text) {
        fieldMessage.setText(text);
        fieldMessage.setVisible(true);
        if (messageTimer != null) messageTimer.stop();
        messageTimer = new Timer(6000, e -> fieldMessage.setVisible(false));
        messageTimer.setRepeats(false);
        messageTimer.start();
    }

    // ---------------------------------------------------------------- layout

    private JComponent top() {
        JPanel top = panel(new BorderLayout());

        // the two buttons sit exactly over the rows' blue and plain columns (JobView.buttonBounds)
        GlassPanel toolbar = new GlassPanel(GlassPanel.Kind.TOOLBAR, new BorderLayout(12, 0));
        toolbar.setBorder(new EmptyBorder(12, 14, 11, JobView.RIGHT_INSET));
        field.setFont(BASE);
        field.addActionListener(e -> submit());
        toolbar.add(field, BorderLayout.CENTER);
        JPanel buttons = panel(new GridLayout(1, 2, JobView.GAP, 0));
        buttons.setOpaque(false);
        for (PillButton pb : new PillButton[]{new PillButton(Lang.key("Descargar"), null, true, this::submit),
                new PillButton(Lang.key("Ajustes"), Glyph.GEAR, false, openSettings)}) {
            pb.setPreferredSize(new Dimension(JobView.BUTTON_W, 28));
            buttons.add(pb);
        }
        toolbar.add(buttons, BorderLayout.EAST);
        top.add(toolbar, BorderLayout.NORTH);

        GlassPanel band = new GlassPanel(GlassPanel.Kind.BAND, new BorderLayout());
        // FlowLayout puts its 6px gap before the first chip too: 14 - 6 lines the chips up with the field and the icons
        band.setBorder(new EmptyBorder(9, 14 - 6, 9, 14));
        fieldMessage.setFont(SMALL);
        fieldMessage.setBorder(new EmptyBorder(0, 6 + 2, 4, 0));
        fieldMessage.setVisible(false); // only takes room while it has something to say
        JPanel messages = panel(new BorderLayout());
        messages.setOpaque(false);
        messages.add(fieldMessage, BorderLayout.NORTH);
        messages.add(noticeRow(), BorderLayout.SOUTH);
        band.add(messages, BorderLayout.NORTH);
        chips.setOpaque(false);
        for (JobView.Filter f : JobView.Filter.values()) {
            Chip c = new Chip(f);
            chipFor.put(f, c);
            chips.add(c);
        }
        band.add(chips, BorderLayout.CENTER);
        top.add(band, BorderLayout.CENTER);
        return top;
    }

    private JComponent list() {
        JList<Job> list = rows.list;
        list.setCellRenderer(new RowRenderer());
        list.setFixedCellHeight(ROW_H);
        list.setSelectionMode(ListSelectionModel.MULTIPLE_INTERVAL_SELECTION);
        RowMouse mouse = new RowMouse();
        list.addMouseListener(mouse);
        list.addMouseMotionListener(mouse);
        list.addListSelectionListener(e -> {
            if (!e.getValueIsAdjusting()) refreshOutput();
        });
        list.getInputMap().put(KeyStroke.getKeyStroke(KeyEvent.VK_ENTER, 0), "primary");
        list.getInputMap().put(KeyStroke.getKeyStroke(KeyEvent.VK_BACK_SPACE, 0), "remove");
        list.getInputMap().put(KeyStroke.getKeyStroke(KeyEvent.VK_DELETE, 0), "remove");
        list.getActionMap().put("primary", action(() -> {
            Job j = list.getSelectedValue();
            if (j != null && JobView.primary(j) != null) run(JobView.primary(j), j);
        }));
        list.getActionMap().put("remove", action(() -> list.getSelectedValuesList().stream()
                .filter(JobView::removableByKey).forEach(host::remove)));
        JScrollPane scroll = new JScrollPane(list);
        scroll.getVerticalScrollBar().setUI(new GlassScrollBar());
        scroll.getVerticalScrollBar().setPreferredSize(new Dimension(10, 0));
        scroll.setBorder(BorderFactory.createEmptyBorder(6, 0, 0, 0));
        themed.add(scroll);
        return scroll;
    }

    private JComponent detailsPanel() {
        output.setEditable(false);
        output.setFont(new Font(Font.MONOSPACED, Font.PLAIN, 11));
        output.setBorder(new EmptyBorder(6, 8, 6, 8));
        JScrollPane scroll = new JScrollPane(output);
        scroll.getVerticalScrollBar().setUI(new GlassScrollBar());
        scroll.getVerticalScrollBar().setPreferredSize(new Dimension(10, 0));
        scroll.setPreferredSize(new Dimension(100, 150));
        details.add(scroll, BorderLayout.CENTER);
        JPanel bar = panel(new FlowLayout(FlowLayout.RIGHT, 8, 4));
        bar.add(new PillButton(Lang.key("Copiar"), null, false, () -> host.copyToClipboardSilently(output.getText())));
        bar.add(new PillButton(Lang.key("Cerrar"), Glyph.CROSS, false, () -> footerAction(JobView.FooterAction.DETAILS)));
        details.add(bar, BorderLayout.SOUTH);
        themed.add(details);
        themed.add(scroll);
        return details;
    }

    /** Stays until answered or until another link arrives: the user may open the window long after copying. */
    private JComponent noticeRow() {
        noticeRow.setLayout(new BorderLayout());
        noticeRow.setOpaque(false);
        noticeRow.setBorder(new EmptyBorder(0, 6, 8, 0)); // lines up with the link field above
        noticeRow.add(banner, BorderLayout.CENTER);
        noticeRow.setVisible(false);
        return noticeRow;
    }

    private void refreshNotice() {
        JobView.Notice n = host.notice();
        String lang = n == null ? "" : n.action();
        if (n == shownNotice && lang.equals(banner.shownAction)) return;
        shownNotice = n;
        noticeRow.setVisible(n != null);
        if (n != null) {
            Map<String, String> titles = new HashMap<>();
            for (Job j : host.finishedSnapshot()) if (j.title != null) titles.putIfAbsent(j.link.key(), j.title);
            banner.show(n, n.headline(), n.detail(titles::get), n.links().get(0).site());
        }
        noticeRow.getParent().revalidate();
        noticeRow.repaint();
    }

    /**
     * The notice as a card: the site's tile, a bold line over a grey one (the video's title when known), the action
     * as a real button and a quiet ✕. Replaces a bare line of text with a blue link (user: "se ve feo").
     */
    private final class NoticeBanner extends JComponent {
        private final PillButton action = new PillButton(Lang.key("Bajar de nuevo"), null, false, () -> {
            host.acceptNotice();
            reload();
        });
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

        NoticeBanner() {
            setLayout(null);
            add(action);
            add(close);
            close.setCursor(Cursor.getPredefinedCursor(Cursor.HAND_CURSOR));
            Lang.tip(close, "Descartar");
            close.addMouseListener(new MouseAdapter() {
                @Override public void mouseEntered(MouseEvent e) { hoverClose = true; close.repaint(); }
                @Override public void mouseExited(MouseEvent e) { hoverClose = false; close.repaint(); }
                @Override public void mouseClicked(MouseEvent e) {
                    host.dismissNotice();
                    reload();
                }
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
            g.setFont(BOLD.deriveFont(12.5f));
            FontMetrics fb = g.getFontMetrics();
            g.setColor(p.text());
            g.drawString(ellipsize(headline, fb, textW), x, getHeight() / 2 - 3);
            g.setFont(SMALL);
            FontMetrics fs = g.getFontMetrics();
            g.setColor(p.secondary());
            g.drawString(ellipsize(detail, fs, textW), x, getHeight() / 2 + fs.getAscent() - 1);
            g.dispose();
        }
    }

    private JComponent footer() {
        GlassPanel footer = new GlassPanel(GlassPanel.Kind.FOOTER, new BorderLayout());
        footer.setBorder(new EmptyBorder(8, 14, 9, 14));
        // the left side takes what the actions leave and the folder path shortens with "…" instead of overlapping
        JPanel left = panel(null);
        left.setLayout(new BoxLayout(left, BoxLayout.X_AXIS));
        left.setOpaque(false);
        Runnable toggleWatch = () -> {
            host.setWatching(!host.isWatching());
            reload();
        };
        link(watchLabel, toggleWatch);
        watchSwitch.onToggle = toggleWatch;
        Lang.tip(watchSwitch, "Vigilar portapapeles");
        link(folderLabel, host::openVideosFolder);
        JLabel dot = new JLabel(" · ");
        dot.setFont(SMALL);
        dot.putClientProperty("secondary", true);
        left.add(watchSwitch);
        left.add(Box.createHorizontalStrut(6));
        left.add(watchLabel);
        left.add(dot);
        left.add(folderLabel);
        left.add(Box.createHorizontalGlue());
        dot.setMaximumSize(dot.getPreferredSize());
        footerRight.setBorder(new EmptyBorder(0, 10, 0, 0));
        footer.add(left, BorderLayout.CENTER);
        footerRight.setOpaque(false);
        footer.add(footerRight, BorderLayout.EAST);
        return footer;
    }

    private void rebuildFooterActions() {
        String key = filter + "/" + host.isPaused() + "/" + details.isVisible() + "/" + Lang.isEnglish();
        if (key.equals(footerKey)) return;
        footerKey = key;
        footerRight.removeAll();
        List<JobView.FooterAction> actions = JobView.footer(filter);
        for (int i = 0; i < actions.size(); i++) {
            JobView.FooterAction a = actions.get(i);
            if (i > 0) {
                JLabel dot = new JLabel(" · ");
                dot.setFont(SMALL);
                dot.setForeground(Theme.current().secondary());
                footerRight.add(dot);
            }
            JLabel l = new JLabel(JobView.footerLabel(a, host.isPaused(), details.isVisible()));
            link(l, () -> footerAction(a));
            l.setForeground(Theme.current().secondary());
            footerRight.add(l);
        }
        footerRight.revalidate();
        footerRight.repaint();
    }

    // ---------------------------------------------------------------- behaviour

    private void submit() {
        String text = field.getText().trim();
        if (text.isEmpty()) return;
        field.setText("");
        host.submit(text, () -> {
            showFieldMessage(Lang.t("Ese enlace no tiene un video compatible"));
            if (field.getText().isEmpty()) field.setText(text); // let the user fix it
        });
    }

    private void setFilter(JobView.Filter f) {
        filter = f;
        reload();
    }

    private void reload() {
        List<Job> queue = host.queueSnapshot();
        List<Job> all = JobView.ordered(queue, host.finishedSnapshot());
        rows.queue = queue;
        boolean toolsBusy = host.toolsBusy();
        if (toolsBusy != rows.toolsBusy) {
            rows.toolsBusy = toolsBusy;
            rows.list.repaint();
        }
        rows.reload(all, filter);
        refreshNotice();
        boolean downloading = false;
        for (int i = 0; i < rows.model.size() && !downloading; i++) downloading = rows.model.get(i).status == Job.Status.DOWNLOADING;
        if (animation != null && downloading != animation.isRunning()) {
            if (downloading) animation.start();
            else animation.stop();
        }
        for (JobView.Filter f : JobView.Filter.values()) {
            chipFor.get(f).set(f == filter, (int) all.stream().filter(j -> JobView.matches(f, j)).count());
        }
        boolean watching = host.isWatching();
        watchSwitch.setOn(watching);
        String watchText = watching ? Lang.t("Vigilando portapapeles") : Lang.t("Portapapeles en pausa");
        if (!watchText.equals(watchLabel.getText())) { // size changes re-layout the window: only when the text does
            watchLabel.setText(watchText);
            watchLabel.setMinimumSize(null);
            watchLabel.setMaximumSize(null);
            watchLabel.setMinimumSize(watchLabel.getPreferredSize()); // never shortened: the folder path gives way
            watchLabel.setMaximumSize(watchLabel.getPreferredSize());
        }
        watchLabel.setForeground(watching ? Theme.current().text() : Theme.current().secondary());
        String folder = host.videosFolderLabel();
        if (!folder.equals(folderLabel.getText())) {
            folderLabel.setText(folder);
            folderLabel.setMaximumSize(null);
            folderLabel.setMaximumSize(folderLabel.getPreferredSize());
            folderLabel.setMinimumSize(new Dimension(0, 0));
        }
        rebuildFooterActions();
        refreshOutput();
    }

    private void footerAction(JobView.FooterAction a) {
        switch (a) {
            case PAUSE -> host.setPaused(!host.isPaused());
            case CANCEL_ALL -> {
                if (confirm(Lang.t("¿Cancelar la descarga actual y quitar las que esperan?"))) host.cancelAll();
            }
            case RETRY_ALL -> rows.all.stream().filter(j -> JobView.matches(JobView.Filter.FAILED, j)).forEach(host::retry);
            case DELETE_ALL_FAILED -> removeAll(j -> JobView.matches(JobView.Filter.FAILED, j),
                    Lang.key("¿Quitar de la lista las %d descargas fallidas?"));
            case REMOVE_ALL_DONE -> removeAll(j -> j.status == Job.Status.DONE,
                    Lang.key("¿Quitar de la lista las %d descargas listas? Los videos se quedan en tu carpeta."));
            case DETAILS -> {
                details.setVisible(!details.isVisible());
                host.setDetailsOpen(details.isVisible());
                frame.getContentPane().revalidate();
            }
        }
        reload();
    }

    /** question: Spanish key with one %d. */
    private void removeAll(Predicate<Job> which, String question) {
        long n = rows.all.stream().filter(which).count();
        if (n == 0) return;
        if (confirm(Lang.f(question, n))) host.removeFinished(which);
    }

    private boolean confirm(String question) {
        return confirm(frame, question, true);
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

    private void run(JobView.Action a, Job j) {
        switch (a) {
            case CANCEL -> host.cancel(j);
            case TOP -> host.move(j, Integer.MIN_VALUE);
            case REMOVE -> host.remove(j);
            case PLAY -> {
                if (j.files.isEmpty()) return;
                if (Files.exists(Paths.get(j.files.get(0)))) {
                    host.openUrl(j.files.get(0));
                } else {
                    showFieldMessage(Lang.t("No encuentro el archivo; quizá lo moviste o lo borraste."));
                    host.openVideosFolder();
                }
            }
            case REVEAL -> {
                if (j.files.isEmpty()) return;
                if (Files.exists(Paths.get(j.files.get(0)))) {
                    host.revealInFinder(Paths.get(j.files.get(0)));
                } else { // Explorer would show an unrelated folder
                    showFieldMessage(Lang.t("No encuentro el archivo; quizá lo moviste o lo borraste."));
                    host.openVideosFolder();
                }
            }
            case OPEN_PAGE -> host.openUrl(j.page.isEmpty() ? j.link.url() : j.page);
            case RETRY -> host.retry(j);
            case DELETE -> host.remove(j);
            case ACTIONS -> new ActionsDialog(frame, host, j).open();
        }
        reload();
    }

    private void showMenu(Job j, MouseEvent e) {
        JPopupMenu menu = new JPopupMenu();
        for (JobView.Action a : new JobView.Action[]{JobView.primary(j), JobView.secondary(j), JobView.dismiss(j)}) {
            if (a != null) menu.add(item(a.text(), () -> run(a, j)));
        }
        menu.add(item(Lang.t("Acciones…"), () -> run(JobView.Action.ACTIONS, j)));
        if (JobView.canDeleteFile(j)) {
            menu.add(item(Lang.t("Borrar archivo…"), () -> {
                if (confirmDeleteFile(frame, j)) {
                    host.deleteFiles(j);
                    reload();
                }
            }));
        }
        menu.addSeparator();
        menu.add(item(Lang.t("Copiar enlace"), () -> host.copyToClipboardSilently(j.link.url())));
        menu.add(item(Lang.t("Detalles"), () -> {
            rows.list.setSelectedValue(j, false);
            if (!details.isVisible()) footerAction(JobView.FooterAction.DETAILS);
        }));
        styleMenu(menu);
        menu.show(e.getComponent(), e.getX(), e.getY());
    }

    private void refreshOutput() {
        if (!details.isVisible()) return;
        Job first = rows.list.getSelectedValue();
        String text;
        if (first == null) {
            text = Lang.t("Selecciona una descarga para ver qué pasó.");
        } else {
            String out = first.outputText();
            text = first.link.url() + "\n" + first.statusText()
                    + (first.message.isEmpty() ? "" : " — " + Lang.t(first.message))
                    + (first.files.isEmpty() ? "" : "\n" + Lang.f("Archivo: %s", String.join(", ", first.files)))
                    + "\n\n" + (out.isEmpty() ? Lang.t("(sin salida todavía, o de una sesión anterior)") : out);
        }
        if (first != shownOutputFor || !text.equals(shownOutput)) {
            boolean follow = first == shownOutputFor; // keep scrolled to the end while it streams
            output.setText(text);
            output.setCaretPosition(follow ? output.getDocument().getLength() : 0);
            shownOutputFor = first;
            shownOutput = text;
        }
    }

    private void applyTheme() {
        Theme.Palette p = Theme.current();
        applyTo(frame.getContentPane(), p);
        for (JComponent c : themed) {
            c.setBackground(p.row());
            if (c instanceof JScrollPane s) {
                s.getViewport().setBackground(p.row());
                s.setBorder(s.getBorder() instanceof EmptyBorder ? s.getBorder() : BorderFactory.createMatteBorder(1, 0, 0, 0, p.separator()));
            }
        }
        rows.list.setBackground(p.row());
        output.setBackground(p.row());
        output.setForeground(p.text());
        output.setCaretColor(p.text());
        field.setOpaque(false);
        field.setForeground(p.text());
        field.setCaretColor(p.text());
        field.setBorder(new EmptyBorder(5, 12, 5, 12));
        fieldMessage.setForeground(p.secondary());
        folderLabel.setForeground(p.secondary());
        footerKey = "";
        reload();
        frame.repaint();
    }

    private static void applyTo(Component c, Theme.Palette p) {
        if (c instanceof JPanel panel && !(panel instanceof GlassPanel)) panel.setBackground(p.window());
        if (c instanceof JLabel l && Boolean.TRUE.equals(l.getClientProperty("secondary"))) l.setForeground(p.secondary());
        if (c instanceof Container k) for (Component child : k.getComponents()) applyTo(child, p);
    }

    // ---------------------------------------------------------------- small helpers

    private static JPanel panel(LayoutManager layout) {
        return layout == null ? new JPanel() : new JPanel(layout);
    }

    private static AbstractAction action(Runnable r) {
        return new AbstractAction() {
            @Override
            public void actionPerformed(ActionEvent e) {
                r.run();
            }
        };
    }

    /**
     * Pop-up menus in the window's palette. The Mac look paints a hovered item's text grey on the blue highlight
     * (barely readable, user noticed), so the items use the basic UI with the accent and its text colour.
     */
    static void styleMenu(JPopupMenu menu) {
        Theme.Palette p = Theme.current();
        menu.setBackground(p.row());
        menu.setBorder(BorderFactory.createCompoundBorder(BorderFactory.createLineBorder(p.buttonBorder()),
                new EmptyBorder(4, 0, 4, 0)));
        for (Component c : menu.getComponents()) {
            if (c instanceof JMenuItem mi) {
                mi.setUI(mi instanceof JCheckBoxMenuItem ? new javax.swing.plaf.basic.BasicCheckBoxMenuItemUI() {
                    @Override
                    protected void installDefaults() {
                        super.installDefaults();
                        selectionBackground = p.accent();
                        selectionForeground = p.accentText();
                        checkIcon = CHECK; // the Mac one is drawn whether the item is checked or not
                    }
                } : new javax.swing.plaf.basic.BasicMenuItemUI() {
                    @Override
                    protected void installDefaults() {
                        super.installDefaults();
                        selectionBackground = p.accent();
                        selectionForeground = p.accentText();
                        checkIcon = null;
                    }
                });
                mi.setFont(BASE);
                mi.setOpaque(true);
                mi.setBackground(p.row());
                mi.setForeground(p.text());
                mi.setBorder(new EmptyBorder(3, 6, 3, 14));
            } else if (c instanceof JSeparator s) {
                s.setBackground(p.row());
                s.setForeground(p.separator());
            }
        }
    }

    /** ✓ in the item's text colour (white on the highlight), only when checked. */
    private static final Icon CHECK = new Icon() {
        @Override
        public void paintIcon(Component c, Graphics g0, int x, int y) {
            if (!(c instanceof AbstractButton b) || !b.isSelected()) return;
            Graphics2D g = (Graphics2D) g0.create();
            g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
            Theme.Palette p = Theme.current();
            g.setColor(b.getModel().isArmed() ? p.accentText() : p.text());
            g.setStroke(new BasicStroke(1.6f, BasicStroke.CAP_ROUND, BasicStroke.JOIN_ROUND));
            Path2D v = new Path2D.Double();
            v.moveTo(x + 2, y + 7);
            v.lineTo(x + 5, y + 10);
            v.lineTo(x + 11, y + 3);
            g.draw(v);
            g.dispose();
        }

        @Override
        public int getIconWidth() {
            return 14;
        }

        @Override
        public int getIconHeight() {
            return 13;
        }
    };

    private static JMenuItem item(String label, Runnable r) {
        JMenuItem i = new JMenuItem(label);
        i.addActionListener(e -> r.run());
        return i;
    }

    private static void link(JLabel l, Runnable r) {
        l.setFont(SMALL);
        l.setCursor(Cursor.getPredefinedCursor(Cursor.HAND_CURSOR));
        l.addMouseListener(new MouseAdapter() {
            @Override
            public void mouseClicked(MouseEvent e) {
                r.run();
            }
        });
    }

    // ---------------------------------------------------------------- the list

    /** The list model; selection follows Job objects, not row indexes, across reloads. */
    static final class Rows {
        final DefaultListModel<Job> model = new DefaultListModel<>();
        List<Job> all = List.of();
        List<Job> queue = List.of();
        JobView.Filter filter = JobView.Filter.ALL;
        final JList<Job> list = new JList<>(model) {
            @Override
            protected void paintComponent(Graphics g0) {
                super.paintComponent(g0);
                if (!model.isEmpty()) return;
                Graphics2D g = (Graphics2D) g0.create();
                g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
                g.setFont(BASE);
                g.setColor(Theme.current().secondary());
                String text = JobView.emptyText(filter);
                FontMetrics fm = g.getFontMetrics();
                Rectangle view = getVisibleRect();
                g.drawString(text, view.x + (view.width - fm.stringWidth(text)) / 2, view.y + view.height / 2);
                g.dispose();
            }
        };

        void reload(List<Job> ordered, JobView.Filter f) {
            all = ordered;
            filter = f;
            List<Job> shown = ordered.stream().filter(j -> JobView.matches(f, j)).toList();
            boolean same = shown.size() == model.size();
            for (int i = 0; same && i < shown.size(); i++) same = shown.get(i) == model.get(i);
            if (same) {
                int sig = signature(shown);
                if (sig != lastSignature) list.repaint(); // statuses / percentages changed
                lastSignature = sig;
                return;
            }
            lastSignature = signature(shown);
            List<Job> before = list.getSelectedValuesList();
            model.clear();
            model.addAll(shown);
            list.clearSelection();
            for (Job j : before) {
                int r = shown.indexOf(j);
                if (r >= 0) list.addSelectionInterval(r, r);
            }
        }

        private int lastSignature;
        boolean toolsBusy;

        /** Everything a row shows that can change while the list stays the same; minutes so "hace 5 min" ticks. */
        private static int signature(List<Job> shown) {
            int h = (int) (System.currentTimeMillis() / 60_000);
            for (Job j : shown) {
                h = 31 * h + java.util.Objects.hash(j.status, j.percent, j.speed, j.eta, j.title, j.message, j.bytes, j.missing,
                        j.notBefore > System.currentTimeMillis() ? (j.notBefore - System.currentTimeMillis()) / 1000 : 0);
            }
            return h;
        }

        /** 1-based place among the jobs waiting in the queue. */
        int queuePosition(Job j) {
            int n = 0;
            for (Job q : queue) {
                if (q.status == Job.Status.QUEUED) n++;
                if (q == j) return n;
            }
            return 0;
        }
    }

    private final class RowMouse extends MouseAdapter {
        @Override
        public void mouseMoved(MouseEvent e) {
            int[] hit = hit(e);
            RowRenderer r = (RowRenderer) rows.list.getCellRenderer();
            int row = hit == null ? -1 : hit[0], button = hit == null ? -1 : hit[1];
            if (row != r.hoverRow || button != r.hoverButton) {
                r.hoverRow = row;
                r.hoverButton = button;
                rows.list.setCursor(button >= 0 ? Cursor.getPredefinedCursor(Cursor.HAND_CURSOR) : Cursor.getDefaultCursor());
                // the icon-only columns: the tooltip names the action
                rows.list.setToolTipText(button == 2 ? JobView.dismiss(rows.model.get(row)).text()
                        : button == 3 ? JobView.Action.ACTIONS.text() : null);
                rows.list.repaint();
            }
        }

        @Override
        public void mouseExited(MouseEvent e) {
            RowRenderer r = (RowRenderer) rows.list.getCellRenderer();
            r.hoverRow = r.hoverButton = -1;
            rows.list.repaint();
        }

        @Override
        public void mousePressed(MouseEvent e) {
            if (e.isPopupTrigger()) popup(e);
        }

        @Override
        public void mouseReleased(MouseEvent e) {
            if (e.isPopupTrigger()) {
                popup(e);
                return;
            }
            if (e.isControlDown()) return; // ctrl-click opened the menu on press: no action on release
            int[] hit = hit(e);
            if (hit == null || hit[1] < 0 || !SwingUtilities.isLeftMouseButton(e)) return;
            Job j = rows.model.get(hit[0]);
            JobView.Action a = switch (hit[1]) {
                case 0 -> JobView.primary(j);
                case 1 -> JobView.secondary(j);
                case 2 -> JobView.dismiss(j);
                default -> JobView.Action.ACTIONS;
            };
            if (a != null) run(a, j);
        }

        @Override
        public void mouseClicked(MouseEvent e) {
            if (e.getClickCount() != 2 || !SwingUtilities.isLeftMouseButton(e)) return;
            int[] hit = hit(e);
            if (hit == null || hit[1] >= 0) return; // a button handles its own click
            Job j = rows.model.get(hit[0]);
            if (JobView.primary(j) != null) run(JobView.primary(j), j);
        }

        private void popup(MouseEvent e) {
            int[] hit = hit(e);
            if (hit == null) return;
            Job j = rows.model.get(hit[0]);
            if (!rows.list.isSelectedIndex(hit[0])) rows.list.setSelectedIndex(hit[0]);
            showMenu(j, e);
        }

        /** {row, button} with button -1 = none, 0 primary, 1 secondary, 2 trash; null outside any row. */
        private int[] hit(MouseEvent e) {
            int row = rows.list.locationToIndex(e.getPoint());
            if (row < 0) return null;
            Rectangle cell = rows.list.getCellBounds(row, row);
            if (cell == null || !cell.contains(e.getPoint())) return null;
            Job j = rows.model.get(row);
            Rectangle[] b = JobView.buttonBounds(cell.width, cell.height);
            Point p = new Point(e.getX() - cell.x, e.getY() - cell.y);
            if (JobView.primary(j) != null && b[0].contains(p)) return new int[]{row, 0};
            if (JobView.secondary(j) != null && b[1].contains(p)) return new int[]{row, 1};
            if (b[2].contains(p)) return new int[]{row, 2};
            if (b[3].contains(p)) return new int[]{row, 3};
            return new int[]{row, -1};
        }
    }

    private final class RowRenderer extends JComponent implements ListCellRenderer<Job> {
        int hoverRow = -1, hoverButton = -1;
        private Job job;
        private int index;
        private boolean selected;
        private final Map<Site, Image> orbs = new HashMap<>();

        @Override
        public Component getListCellRendererComponent(JList<? extends Job> list, Job value, int index, boolean selected, boolean focus) {
            this.job = value;
            this.index = index;
            this.selected = selected;
            return this;
        }

        @Override
        protected void paintComponent(Graphics g0) {
            Graphics2D g = (Graphics2D) g0.create();
            g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
            g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
            g.setRenderingHint(RenderingHints.KEY_INTERPOLATION, RenderingHints.VALUE_INTERPOLATION_BICUBIC);
            Theme.Palette p = Theme.current();
            int w = getWidth(), h = getHeight();
            g.setColor(p.row());
            g.fillRect(0, 0, w, h);
            Glass.row(g, w, h, Theme.isDark(), selected);
            if (!selected) {
                g.setColor(p.separator());
                g.fillRect(14 + 28 + 12, h - 1, w - 14 - 28 - 12 - 14, 1); // inset under the text, like macOS lists
            }

            g.drawImage(orb(job.link.site()), 14, (h - 28) / 2, 28, 28, null);

            Rectangle[] b = JobView.buttonBounds(w, h);
            int textX = 14 + 28 + 12;
            // text and progress bar end before the ⋯ button, the leftmost column
            int textW = b[3].x - 12 - textX;
            g.setFont(BOLD);
            g.setColor(p.text());
            JobView.Bar barMode = JobView.barMode(job);
            boolean bar = barMode != JobView.Bar.NONE;
            int titleY = bar ? 19 : 23;
            g.drawString(ellipsize(JobView.title(job), g.getFontMetrics(), textW), textX, titleY);
            g.setFont(SMALL);
            g.setColor(switch (JobView.tone(job)) {
                case OK -> p.ok();
                case BAD -> p.bad();
                case MUTED, NORMAL -> p.secondary();
            });
            g.drawString(ellipsize(JobView.subtitle(job, rows.queuePosition(job), System.currentTimeMillis(), rows.toolsBusy),
                    g.getFontMetrics(), textW), textX, titleY + 17);
            if (bar) {
                Rectangle track = new Rectangle(textX, titleY + 23, textW, 8);
                long now = System.currentTimeMillis();
                if (barMode == JobView.Bar.DETERMINATE) Glass.progress(g, track, job.percent / 100.0, now, Theme.isDark());
                else Glass.indeterminate(g, track, now, Theme.isDark());
            }

            JobView.Action a1 = JobView.primary(job), a2 = JobView.secondary(job);
            if (a1 != null) paintButton(g, b[0], a1.label, Glyph.of(a1), true, hoverRow == index && hoverButton == 0, p);
            if (a2 != null) paintButton(g, b[1], a2.label, Glyph.of(a2), false, hoverRow == index && hoverButton == 1, p);
            boolean hover = hoverRow == index && hoverButton == 2;
            if (hover) {
                g.setColor(p.button());
                g.fill(new RoundRectangle2D.Double(b[2].x, b[2].y, b[2].width, b[2].height, b[2].height, b[2].height));
            }
            Glyph.of(JobView.dismiss(job)).paint(g, b[2].x + (b[2].width - 12) / 2.0, b[2].y + (b[2].height - 12) / 2.0,
                    hover ? p.bad() : p.secondary());
            boolean hoverMore = hoverRow == index && hoverButton == 3;
            if (hoverMore) {
                g.setColor(p.button());
                g.fill(new RoundRectangle2D.Double(b[3].x, b[3].y, b[3].width, b[3].height, b[3].height, b[3].height));
            }
            Glyph.MORE.paint(g, b[3].x + (b[3].width - 12) / 2.0, b[3].y + (b[3].height - 12) / 2.0,
                    hoverMore ? p.text() : p.secondary());
            g.dispose();
        }

        private Image orb(Site site) {
            return orbs.computeIfAbsent(site, s -> AeroIcon.render(56, AeroIcon.palette(s), ""));
        }
    }

    static String ellipsize(String s, FontMetrics fm, int width) {
        if (width <= 0) return "";
        if (fm.stringWidth(s) <= width) return s;
        int lo = 0, hi = s.length();
        while (lo < hi) {
            int mid = (lo + hi + 1) / 2;
            if (fm.stringWidth(s.substring(0, mid) + "…") <= width) lo = mid;
            else hi = mid - 1;
        }
        return s.substring(0, lo) + "…";
    }

    /** A rounded button: accent fill for the primary one, plain with a border otherwise; icon + label centred. */
    static void paintButton(Graphics2D g, Rectangle r, String label, Glyph glyph, boolean primary, boolean hover, Theme.Palette p) {
        boolean dark = Theme.isDark();
        Glass.button(g, r, primary, hover, dark);
        Color ink = primary ? p.accentText() : p.buttonText();
        g.setFont(primary ? SMALL.deriveFont(Font.BOLD) : SMALL);
        FontMetrics fm = g.getFontMetrics();
        int iconW = glyph == null ? 0 : 12 + 6;
        String text = ellipsize(Lang.t(label), fm, r.width - 16 - iconW); // label = Spanish key
        int total = iconW + fm.stringWidth(text);
        int x = r.x + (r.width - total) / 2;
        int y = r.y + (r.height - 2 + fm.getAscent() - fm.getDescent()) / 2; // the pill sits 2px above its shadow
        if (glyph != null) glyph.paint(g, x, r.y + (r.height - 14) / 2.0, ink);
        g.setColor(ink);
        g.drawString(text, x + iconW, y);
    }

    private static Color mix(Color a, Color b, double t) {
        return new Color((int) (a.getRed() * (1 - t) + b.getRed() * t), (int) (a.getGreen() * (1 - t) + b.getGreen() * t),
                (int) (a.getBlue() * (1 - t) + b.getBlue() * t));
    }

    /** 12×12 vector icons for the buttons (emoji render unreliably in Swing). */
    enum Glyph {
        CROSS, UP, PLAY, MAGNIFIER, GLOBE, RETRY, TRASH, GEAR, MORE;

        static Glyph of(JobView.Action a) {
            return switch (a) {
                case CANCEL, REMOVE -> CROSS;
                case TOP -> UP;
                case PLAY -> PLAY;
                case REVEAL -> MAGNIFIER;
                case OPEN_PAGE -> GLOBE;
                case RETRY -> RETRY;
                case DELETE -> TRASH;
                case ACTIONS -> MORE;
            };
        }

        void paint(Graphics2D g0, double x, double y, Color c) {
            Graphics2D g = (Graphics2D) g0.create();
            g.translate(x, y);
            g.setColor(c);
            g.setStroke(new BasicStroke(1.5f, BasicStroke.CAP_ROUND, BasicStroke.JOIN_ROUND));
            switch (this) {
                case CROSS -> {
                    g.draw(new Line2D.Double(2.5, 2.5, 9.5, 9.5));
                    g.draw(new Line2D.Double(9.5, 2.5, 2.5, 9.5));
                }
                case UP -> {
                    g.draw(new Line2D.Double(1.5, 1.5, 10.5, 1.5));
                    g.draw(new Line2D.Double(6, 4, 6, 11));
                    g.draw(new Line2D.Double(3, 7, 6, 4));
                    g.draw(new Line2D.Double(9, 7, 6, 4));
                }
                case PLAY -> {
                    Path2D t = new Path2D.Double();
                    t.moveTo(3, 1.5);
                    t.lineTo(10.5, 6);
                    t.lineTo(3, 10.5);
                    t.closePath();
                    g.fill(t);
                }
                case MAGNIFIER -> {
                    g.draw(new Ellipse2D.Double(1.5, 1.5, 7, 7));
                    g.draw(new Line2D.Double(7.5, 7.5, 10.5, 10.5));
                }
                case GLOBE -> {
                    g.setStroke(new BasicStroke(1.2f));
                    g.draw(new Ellipse2D.Double(1, 1, 10, 10));
                    g.draw(new Ellipse2D.Double(3.8, 1, 4.4, 10));
                    g.draw(new Line2D.Double(1, 6, 11, 6));
                }
                case RETRY -> {
                    g.draw(new Arc2D.Double(1.5, 1.5, 9, 9, 60, 280, Arc2D.OPEN));
                    Path2D head = new Path2D.Double();
                    head.moveTo(8.2, 0.4);
                    head.lineTo(9.6, 3.4);
                    head.lineTo(6.4, 3.8);
                    g.draw(head);
                }
                case MORE -> { // ⋯
                    for (double cx : new double[]{2, 6, 10}) g.fill(new Ellipse2D.Double(cx - 1.4, 4.6, 2.8, 2.8));
                }
                case TRASH -> {
                    g.draw(new Line2D.Double(1.5, 3, 10.5, 3));
                    g.draw(new Line2D.Double(4.5, 3, 4.5, 1.5));
                    g.draw(new Line2D.Double(4.5, 1.5, 7.5, 1.5));
                    g.draw(new Line2D.Double(7.5, 1.5, 7.5, 3));
                    Path2D can = new Path2D.Double();
                    can.moveTo(2.8, 3);
                    can.lineTo(3.5, 11);
                    can.lineTo(8.5, 11);
                    can.lineTo(9.2, 3);
                    g.draw(can);
                }
                case GEAR -> {
                    Path2D gear = new Path2D.Double(Path2D.WIND_EVEN_ODD);
                    for (int i = 0; i < 16; i++) { // 8 teeth: alternate outer and inner radius
                        double a = Math.PI / 8 * i - Math.PI / 16, r = i % 2 == 0 ? 6 : 4.6;
                        double x1 = 6 + Math.cos(a) * r, y1 = 6 + Math.sin(a) * r;
                        double a2 = a + Math.PI / 8, x2 = 6 + Math.cos(a2) * r, y2 = 6 + Math.sin(a2) * r;
                        if (i == 0) gear.moveTo(x1, y1);
                        else gear.lineTo(x1, y1);
                        gear.lineTo(x2, y2);
                    }
                    gear.closePath();
                    gear.append(new Ellipse2D.Double(4, 4, 4, 4), false);
                    g.fill(gear);
                }
            }
            g.dispose();
        }
    }

    /** A painted button that sizes itself to its label. */
    static final class PillButton extends JComponent {
        private String label;
        private final Glyph glyph;
        private final boolean primary;
        private boolean hover;

        /** label: the Spanish text, painted in the current language (pass it through Lang.key). */
        PillButton(String label, Glyph glyph, boolean primary, Runnable action) {
            this.label = label;
            this.glyph = glyph;
            this.primary = primary;
            setCursor(Cursor.getPredefinedCursor(Cursor.HAND_CURSOR));
            addMouseListener(new MouseAdapter() {
                @Override
                public void mouseEntered(MouseEvent e) {
                    hover = true;
                    repaint();
                }

                @Override
                public void mouseExited(MouseEvent e) {
                    hover = false;
                    repaint();
                }

                @Override
                public void mouseClicked(MouseEvent e) {
                    if (isEnabled()) action.run();
                }
            });
        }

        /** A new Spanish key (Lang.key), e.g. the notice's action. */
        void setLabel(String label) {
            this.label = label;
            revalidate();
            repaint();
        }

        @Override
        public void setEnabled(boolean enabled) {
            super.setEnabled(enabled);
            setCursor(Cursor.getPredefinedCursor(enabled ? Cursor.HAND_CURSOR : Cursor.DEFAULT_CURSOR));
            repaint();
        }

        @Override
        public Dimension getPreferredSize() {
            if (isPreferredSizeSet()) return super.getPreferredSize(); // fixed to a row column's width
            FontMetrics fm = getFontMetrics(primary ? SMALL.deriveFont(Font.BOLD) : SMALL);
            return new Dimension(fm.stringWidth(Lang.t(label)) + 28 + (glyph == null ? 0 : 18), 28);
        }

        @Override
        protected void paintComponent(Graphics g0) {
            Graphics2D g = (Graphics2D) g0.create();
            g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
            g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
            if (!isEnabled()) g.setComposite(AlphaComposite.getInstance(AlphaComposite.SRC_OVER, 0.45f));
            paintButton(g, new Rectangle(0, 0, getWidth(), getHeight()), label, glyph, primary, hover && isEnabled(), Theme.current());
            g.dispose();
        }
    }

    /** Toolbar, chip band or status bar: paints the glass gradient of the current theme behind its children. */
    static final class GlassPanel extends JPanel {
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

    /** Thin rounded scrollbar that matches the theme (the stock one stays light in dark mode). */
    static final class GlassScrollBar extends javax.swing.plaf.basic.BasicScrollBarUI {
        @Override
        protected JButton createDecreaseButton(int orientation) {
            return zeroButton();
        }

        @Override
        protected JButton createIncreaseButton(int orientation) {
            return zeroButton();
        }

        private static JButton zeroButton() {
            JButton b = new JButton();
            b.setPreferredSize(new Dimension(0, 0));
            return b;
        }

        @Override
        protected void paintTrack(Graphics g, JComponent c, Rectangle r) {
            g.setColor(Theme.current().row());
            g.fillRect(r.x, r.y, r.width, r.height);
        }

        @Override
        protected void paintThumb(Graphics g0, JComponent c, Rectangle r) {
            if (r.isEmpty()) return;
            Graphics2D g = (Graphics2D) g0.create();
            g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
            Glass.thumb(g, r, Theme.isDark());
            g.dispose();
        }
    }

    /** A small macOS-style switch (accent track when on); also used by the settings. */
    static final class Switch extends JComponent {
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

    /** A filter pill: "Fallidas 2"; the selected one is dark (light theme) or light (dark theme). */
    private final class Chip extends JComponent {
        private final JobView.Filter f;
        private boolean on;
        private int count;

        Chip(JobView.Filter f) {
            this.f = f;
            setCursor(Cursor.getPredefinedCursor(Cursor.HAND_CURSOR));
            addMouseListener(new MouseAdapter() {
                @Override
                public void mouseClicked(MouseEvent e) {
                    setFilter(f);
                }
            });
        }

        void set(boolean on, int count) {
            if (on == this.on && count == this.count) return;
            this.on = on;
            this.count = count;
            revalidate();
            repaint();
        }

        private String text() {
            return f.text() + "  " + count;
        }

        @Override
        public Dimension getPreferredSize() {
            return new Dimension(getFontMetrics(SMALL).stringWidth(text()) + 24, 26);
        }

        @Override
        protected void paintComponent(Graphics g0) {
            Graphics2D g = (Graphics2D) g0.create();
            g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
            g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
            Theme.Palette p = Theme.current();
            Glass.chip(g, new Rectangle(1, 1, getWidth() - 2, getHeight() - 2), on, Theme.isDark());
            g.setFont(SMALL);
            FontMetrics fm = g.getFontMetrics();
            int y = (getHeight() + fm.getAscent() - fm.getDescent()) / 2;
            Color ink = on ? p.chipOnText() : p.text();
            g.setColor(ink);
            g.drawString(f.text(), 11, y);
            g.setColor(on ? mix(ink, p.chipOn(), 0.4) : p.secondary());
            g.drawString(String.valueOf(count), 11 + fm.stringWidth(f.text() + "  "), y);
            g.dispose();
        }
    }

    /** Text field with a grey hint while empty. */
    private static final class PlaceholderField extends JTextField {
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
            g.drawString(Lang.t(hint), in.left, in.top + g.getFontMetrics().getAscent());
            g.dispose();
        }
    }

    // ---------------------------------------------------------------- --preview

    /** java DownloadsWindow --preview DIR: PNGs of the window in sample states, light (Spanish) and dark (English). */
    public static void main(String[] args) throws Exception {
        if (args.length < 2 || !args[0].equals("--preview")) {
            System.err.println("usage: DownloadsWindow --preview DIR");
            System.exit(2);
        }
        File dir = new File(args[1]);
        dir.mkdirs();
        EventQueue.invokeAndWait(() -> {
            try {
                PreviewHost h = new PreviewHost(true);
                render(h, false, JobView.Filter.ALL, false, new File(dir, "downloads-light.png"));
                render(h, true, JobView.Filter.ALL, false, new File(dir, "downloads-dark.png"));
                render(h, true, JobView.Filter.FAILED, false, new File(dir, "downloads-failed-filter-dark.png"));
                render(h, true, JobView.Filter.ALL, true, new File(dir, "downloads-details-dark.png"));
                PreviewHost starting = new PreviewHost(true);
                starting.queue.get(0).percent = -1; // "preparando…": the indeterminate sweep
                render(starting, false, JobView.Filter.DOWNLOADING, false, new File(dir, "downloads-starting-light.png"));
                PreviewHost narrow = new PreviewHost(true);
                narrow.folder = "/Volumes/Disco externo/Mis videos descargados/<red social>";
                render(narrow, false, JobView.Filter.FAILED, false, 560, new File(dir, "downloads-narrow-failed-light.png"));
                render(narrow, true, JobView.Filter.ALL, false, 560, new File(dir, "downloads-narrow-dark.png"));
                PreviewHost empty = new PreviewHost(false);
                empty.watching = false; // shows the switch off
                render(empty, false, JobView.Filter.ALL, false, new File(dir, "downloads-empty-light.png"));
                PreviewHost notice = new PreviewHost(true);
                notice.busy = true;
                notice.shownNotice = new JobView.Notice(JobView.Notice.Kind.ALREADY_DONE, List.of(
                        new Link(Site.TIKTOK, "tt:3", "https://www.tiktok.com/@a/video/3")));
                render(notice, false, JobView.Filter.ALL, false, new File(dir, "downloads-notice-light.png"));
                render(notice, true, JobView.Filter.ALL, false, 560, new File(dir, "downloads-notice-narrow-dark.png"));
            } catch (Exception e) {
                throw new RuntimeException(e);
            }
        });
        System.exit(0);
    }

    private static void render(PreviewHost h, boolean dark, JobView.Filter f, boolean details, File out) throws Exception {
        render(h, dark, f, details, 720, out);
    }

    private static void render(PreviewHost h, boolean dark, JobView.Filter f, boolean details, int width, File out) throws Exception {
        Theme.force(dark);
        Lang.force(dark); // dark previews are in English, like SettingsDialog's: both languages get looked at
        h.details = details;
        DownloadsWindow w = new DownloadsWindow(h, () -> {});
        w.setFilter(f);
        if (details) w.rows.list.setSelectedIndex(3);
        JFrame fr = w.frame;
        fr.setSize(width, fr.getHeight());
        fr.addNotify();
        fr.validate();
        Container cp = fr.getContentPane();
        layoutAll(cp);
        w.refreshOutput();
        BufferedImage img = new BufferedImage(cp.getWidth() * 2, cp.getHeight() * 2, BufferedImage.TYPE_INT_ARGB);
        Graphics2D g = img.createGraphics();
        g.scale(2, 2);
        cp.printAll(g);
        g.dispose();
        ImageIO.write(img, "png", out);
        fr.dispose();
    }

    static void layoutAll(Component c) {
        c.doLayout();
        if (c instanceof Container k) for (Component x : k.getComponents()) layoutAll(x);
    }

    /** Sample jobs for --preview; every action is a no-op. */
    static final class PreviewHost implements WindowHost {
        private final List<Job> queue = new ArrayList<>(), finished = new ArrayList<>();
        boolean details;

        PreviewHost(boolean withJobs) {
            if (!withJobs) {
                missing = List.of("ffmpeg", "deno");
                return;
            }
            long now = System.currentTimeMillis();
            Job dl = job(Site.YOUTUBE, "yt:1", now, Job.Status.DOWNLOADING, "Cómo hacer pan casero en 10 minutos");
            dl.percent = 45;
            dl.speed = "2.1 MB/s";
            dl.eta = "0:12";
            queue.add(dl);
            queue.add(job(Site.INSTAGRAM, "ig:2", now, Job.Status.QUEUED, "Reel de @fulano"));
            Job done = job(Site.TIKTOK, "tt:3", now - 5 * 60_000, Job.Status.DONE, "Baile viral #fyp");
            done.files = List.of("/tmp/baile.mp4");
            done.bytes = 12_582_912;
            finished.add(done);
            Job f1 = job(Site.OTHER, "ytdl:Generic:4", now - 20 * 60_000, Job.Status.FAILED, "");
            f1.message = "No deja bajar este video fuera de su página";
            f1.addOutput("[generic] Extracting URL: https://embed.ejemplo.com/video/123");
            f1.addOutput("ERROR: HTTP Error 403: Forbidden");
            finished.add(f1);
            Job f2 = job(Site.INSTAGRAM, "ig:5", now - 60 * 60_000, Job.Status.FAILED, "Un título larguísimo ".repeat(15));
            f2.message = "Faltan las cookies de Instagram";
            finished.add(f2);
        }

        private static Job job(Site site, String key, long at, Job.Status st, String title) {
            Job j = new Job(new Link(site, key, "https://embed.ejemplo.com/video/" + key.hashCode()), at);
            j.status = st;
            j.title = title;
            return j;
        }

        @Override public List<Job> queueSnapshot() { return queue; }
        @Override public List<Job> finishedSnapshot() { return finished; }
        @Override public void submit(String text, Runnable onNothingFound) {}
        boolean busy;
        JobView.Notice shownNotice;
        @Override public boolean toolsBusy() { return busy; }
        @Override public JobView.Notice notice() { return shownNotice; }
        @Override public void acceptNotice() { shownNotice = null; }
        @Override public void dismissNotice() { shownNotice = null; }
        @Override public void move(Job job, int delta) {}
        @Override public void cancel(Job job) {}
        @Override public void cancelAll() {}
        @Override public void retry(Job job) {}
        @Override public void remove(Job job) {}
        @Override public void removeFinished(Predicate<Job> which) {}
        @Override public boolean isPaused() { return false; }
        @Override public void setPaused(boolean on) {}
        boolean watching = true;
        @Override public boolean isWatching() { return watching; }
        @Override public void setWatching(boolean on) {}
        String folder = "Documentos/Videos";
        @Override public String videosFolderLabel() { return folder; }
        @Override public void openVideosFolder() {}
        @Override public void revealInFinder(Path file) {}
        @Override public void openUrl(String url) {}
        @Override public void copyToClipboardSilently(String text) {}
        @Override public boolean subfolders() { return false; }
        @Override public void setSubfolders(boolean on) {}
        @Override public boolean embeds() { return false; }
        @Override public void setEmbeds(boolean on) {}
        @Override public boolean fast() { return true; }
        @Override public void setFast(boolean on) {}
        @Override public boolean notifications() { return true; }
        @Override public void setNotifications(boolean on) {}
        @Override public Lang.Choice language() { return Lang.Choice.SYSTEM; }
        @Override public void setLanguage(Lang.Choice choice) {}
        @Override public Theme.Mode appearance() { return Theme.Mode.SYSTEM; }
        @Override public void setAppearance(Theme.Mode mode) {}
        @Override public int maxRetries() { return 2; }
        @Override public void setMaxRetries(int n) {}
        @Override public int retryDelaySec() { return 30; }
        private instatray.core.Quality previewQuality = instatray.core.Quality.P1080;
        @Override public instatray.core.Quality quality() { return previewQuality; }
        @Override public void setQuality(instatray.core.Quality q) { previewQuality = q; }
        @Override public List<Site> qualitySites() { return List.of(Site.INSTAGRAM, Site.YOUTUBE, Site.TIKTOK, Site.TWITCH); }
        @Override public instatray.core.Quality siteQuality(Site site) {
            return site == Site.YOUTUBE ? instatray.core.Quality.P720 : null;
        }
        @Override public void setSiteQuality(Site site, instatray.core.Quality q) {}
        @Override public String siteName(Site site) { return site.label(); }
        /** The preview's Acciones window: a 1080p file that would now come at 720p. */
        @Override public void inspect(Job job, Consumer<Inspection> onEdt) {
            onEdt.accept(new Inspection(job.files.isEmpty() ? null : Paths.get(job.files.get(0)), true, 1080,
                    instatray.core.Quality.P720, true, 720, false));
        }
        @Override public void redownload(Job job) {}
        @Override public void checkFiles() {}
        @Override public void deleteFiles(Job job) {}
        @Override public void findResidue(Consumer<Residue> onEdt) { onEdt.accept(new Residue(List.of(), 0, false)); }
        @Override public void deleteResidue(Residue residue, Consumer<String> onEdt) {}
        @Override public void setRetryDelaySec(int sec) {}
        @Override public void chooseVideosDir(Window owner) {}
        @Override public void cookiesSummary(Consumer<String> onEdt) { onEdt.accept("Cookies: Instagram, YouTube"); }
        @Override public void cookieRows(Consumer<List<CookieRow>> onEdt) {
            onEdt.accept(List.of(new CookieRow(Site.INSTAGRAM, "Instagram", Paths.get("/tmp/www.instagram.com_cookies.txt"), false, true),
                    new CookieRow(Site.YOUTUBE, "YouTube", Paths.get("/tmp/youtube.txt"), true, true),
                    new CookieRow(Site.TIKTOK, "TikTok", null, false, false),
                    new CookieRow(Site.X, "X", null, false, true)));
        }
        @Override public void setSiteOn(Site site, boolean on) {
        }
        @Override public void chooseCookieFile(Window owner, Site site) {}
        @Override public void clearCookieFile(Site site) {}
        Autostart.Status autostart = new Autostart.Status(Autostart.State.ON, "");
        @Override public void autostart(Consumer<Autostart.Status> onEdt) { onEdt.accept(autostart); }
        @Override public void setAutostart(boolean on, Consumer<Autostart.Status> onEdt) { onEdt.accept(autostart); }
        List<String> missing = List.of();
        @Override public List<String> missingTools() { return missing; }
        @Override public void installTools(Consumer<String> progress, Runnable done) { done.run(); }
        @Override public boolean detailsOpen() { return details; }
        @Override public void setDetailsOpen(boolean open) {}
    }
}
