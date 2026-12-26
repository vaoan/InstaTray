import instatray.core.Link;
import instatray.core.Site;
import java.awt.*;
import java.awt.event.*;
import java.awt.geom.*;
import java.io.File;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.EnumMap;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.function.Consumer;
import java.util.function.Predicate;
import javax.swing.*;
import javax.swing.Timer;
import javax.swing.border.EmptyBorder;

/**
 * The app's only window: a link field, filter chips, one row per download with its buttons in a fixed column,
 * a footer whose actions depend on the filter, and a collapsible "Detalles" panel with yt-dlp's output.
 * Everything custom-painted reads Theme.current(), so dark mode is a repaint.
 */
final class DownloadsWindow {

    private final QueueHost host;
    private final IntakeHost intake;
    private final Prefs prefs;
    private final Consumer<Job> openActions;
    private final Runnable openSettings;
    private final JFrame frame = new JFrame("InstaTray");
    private final JobRows rows = new JobRows();
    private final PlaceholderField field = new PlaceholderField(Lang.key("Pega un enlace…"));
    /** The search box under the chips (JobQuery, run by the back), the order, and what the search understood. */
    private final PlaceholderField search = new PlaceholderField(Lang.key("Buscar…"));
    private final JLabel searchSummary = new JLabel();
    private final Choice<JobQuery.Sort> sortChoice = new Choice<>(JobQuery.Sort.values(), s -> Lang.t(s.label));
    /** One site and one author (user asked: "filtros por source, por autor"); "" = all. Options and counts come
     *  with each answer of the back (JobQuery.Result.sites/authors), so they only offer what the list has. */
    private final Map<String, Integer> siteCounts = new HashMap<>(), authorCounts = new HashMap<>();
    private final Choice<String> siteChoice = new Choice<>(new String[]{""}, this::siteLabel);
    private final Choice<String> authorChoice = new Choice<>(new String[]{""}, this::authorLabel);
    private final JLabel fieldMessage = new JLabel(" ");
    private final JPanel noticeRow = new JPanel();
    private final NoticeBanner banner = new NoticeBanner(this::acceptNotice, this::dismissNotice);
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
    /** The red button and ⌘W: hide (previews, a kept front) unless the front says to close itself. */
    private Runnable onClose = () -> frame.setVisible(false);

    /** What closing the window does (default: hide it). */
    void onClose(Runnable r) {
        onClose = r;
    }

    /** openActions: shows the "Acciones" of a row. */
    DownloadsWindow(QueueHost host, IntakeHost intake, Prefs prefs, Runnable openSettings, Consumer<Job> openActions) {
        this.host = host;
        this.intake = intake;
        this.prefs = prefs;
        this.openActions = openActions;
        this.openSettings = openSettings;
        frame.setDefaultCloseOperation(WindowConstants.DO_NOTHING_ON_CLOSE); // onClose decides
        frame.addWindowListener(new WindowAdapter() {
            @Override public void windowClosing(WindowEvent e) {
                onClose.run();
            }
        });
        frame.setIconImage(AeroIcon.render(256));

        JPanel root = panel(new BorderLayout());
        root.add(top(), BorderLayout.NORTH);
        root.add(list(), BorderLayout.CENTER);
        JPanel south = panel(new BorderLayout());
        south.add(detailsPanel(), BorderLayout.CENTER);
        south.add(footer(), BorderLayout.SOUTH);
        root.add(south, BorderLayout.SOUTH);
        frame.setContentPane(root);
        details.setVisible(prefs.detailsOpen());

        Keys.on(root, KeyEvent.VK_COMMA, true, openSettings);
        Keys.on(root, KeyEvent.VK_W, true, () -> onClose.run());

        frame.setSize(720, 520);
        frame.setMinimumSize(new Dimension(660, 360)); // room for the search box next to its three menus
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
        field.setFont(Fonts.BASE);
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
        fieldMessage.setFont(Fonts.SMALL);
        fieldMessage.setBorder(new EmptyBorder(0, 6 + 2, 4, 0));
        fieldMessage.setVisible(false); // only takes room while it has something to say
        JPanel messages = panel(new BorderLayout());
        messages.setOpaque(false);
        messages.add(fieldMessage, BorderLayout.NORTH);
        messages.add(noticeRow(), BorderLayout.SOUTH);
        band.add(messages, BorderLayout.NORTH);
        chips.setOpaque(false);
        for (JobView.Filter f : JobView.Filter.values()) {
            Chip c = new Chip(f, () -> setFilter(f));
            chipFor.put(f, c);
            chips.add(c);
        }
        JPanel lower = panel(new BorderLayout());
        lower.setOpaque(false);
        lower.add(chips, BorderLayout.NORTH);
        band.add(lower, BorderLayout.CENTER);
        search.setFont(Fonts.SMALL);
        search.setToolTipText(Lang.t("Palabras del título o del enlace, una red social (youtube), @autor, una fecha (hoy, ayer, semana, mes, año), «borrados», -palabra para quitar, \"frase exacta\"."));
        search.setPreferredSize(new Dimension(120, 26));
        search.getDocument().addDocumentListener(new javax.swing.event.DocumentListener() {
            @Override public void insertUpdate(javax.swing.event.DocumentEvent e) { reload(); }
            @Override public void removeUpdate(javax.swing.event.DocumentEvent e) { reload(); }
            @Override public void changedUpdate(javax.swing.event.DocumentEvent e) { reload(); }
        });
        search.addActionListener(e -> reload());
        sortChoice.setToolTipText(Lang.t("Orden de la lista"));
        sortChoice.set(prefs.sort());
        sortChoice.onChange = s -> {
            prefs.setSort(s);
            reload();
        };
        sortChoice.setPreferredSize(new Dimension(170, 26));
        siteChoice.setToolTipText(Lang.t("Solo un sitio"));
        siteChoice.setPreferredSize(new Dimension(150, 26));
        siteChoice.onChange = v -> reload();
        authorChoice.setToolTipText(Lang.t("Solo un autor (quien subió el video)"));
        authorChoice.setPreferredSize(new Dimension(160, 26));
        authorChoice.onChange = v -> reload();
        JPanel menus = panel(new BorderLayout(8, 0));
        menus.setOpaque(false);
        menus.add(siteChoice, BorderLayout.WEST);
        menus.add(authorChoice, BorderLayout.CENTER);
        menus.add(sortChoice, BorderLayout.EAST);
        // a row of its own under the chips: the chips never get squeezed out, the box takes the width left
        JPanel tools = panel(new BorderLayout(8, 0));
        tools.setOpaque(false);
        tools.setBorder(new EmptyBorder(8, 6, 0, 0)); // 6 = the chips' FlowLayout gap: lined up with them
        tools.add(search, BorderLayout.CENTER);
        tools.add(menus, BorderLayout.EAST);
        lower.add(tools, BorderLayout.CENTER);
        searchSummary.setFont(Fonts.SMALL);
        searchSummary.setBorder(new EmptyBorder(6, 6 + 2, 0, 0));
        searchSummary.setVisible(false);
        lower.add(searchSummary, BorderLayout.SOUTH);
        top.add(band, BorderLayout.CENTER);
        return top;
    }

    private JComponent list() {
        JList<Job> list = rows.list;
        rows.attach(new JobRows.Clicks() {
            @Override
            public void run(JobView.Action action, Job job) {
                DownloadsWindow.this.run(action, job);
            }

            @Override
            public void showMenu(Job job, MouseEvent e) {
                DownloadsWindow.this.showMenu(job, e);
            }
        });
        list.setSelectionMode(ListSelectionModel.MULTIPLE_INTERVAL_SELECTION);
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
        list.getActionMap().put("remove", action(() -> {
            List<Job> chosen = list.getSelectedValuesList().stream().filter(JobView::removableByKey).toList();
            if (!chosen.isEmpty() && Dialogs.confirmRemove(frame, chosen)) chosen.forEach(host::remove);
        }));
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
        bar.add(new PillButton(Lang.key("Copiar"), null, false, () -> intake.copyToClipboardSilently(output.getText())));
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

    private void acceptNotice() {
        intake.acceptNotice();
        reload();
    }

    private void dismissNotice() {
        intake.dismissNotice();
        reload();
    }

    private void refreshNotice() {
        JobView.Notice n = intake.notice();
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

    private JComponent footer() {
        GlassPanel footer = new GlassPanel(GlassPanel.Kind.FOOTER, new BorderLayout());
        footer.setBorder(new EmptyBorder(8, 14, 9, 14));
        // the left side takes what the actions leave and the folder path shortens with "…" instead of overlapping
        JPanel left = panel(null);
        left.setLayout(new BoxLayout(left, BoxLayout.X_AXIS));
        left.setOpaque(false);
        Runnable toggleWatch = () -> {
            prefs.setWatching(!prefs.isWatching());
            reload();
        };
        link(watchLabel, toggleWatch);
        watchSwitch.onToggle = toggleWatch;
        Lang.tip(watchSwitch, "Vigilar portapapeles");
        link(folderLabel, this::openVideosFolder);
        JLabel dot = new JLabel(" · ");
        dot.setFont(Fonts.SMALL);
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
                dot.setFont(Fonts.SMALL);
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
        intake.submit(text, () -> {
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
        JobQuery.Menus menus = new JobQuery.Menus(Wire.site(siteChoice.get()), authorChoice.get());
        JobQuery.Result found = host.filter(filter, search.getText(), sortChoice.get(), menus, all);
        offer(siteChoice, siteCounts, found.sites().entrySet().stream()
                .collect(java.util.stream.Collectors.toMap(e -> e.getKey().name(), Map.Entry::getValue, (a, b) -> a,
                        java.util.LinkedHashMap::new)));
        offer(authorChoice, authorCounts, found.authors());
        rows.searching = !search.getText().isBlank();
        rows.reload(all, found.shown(), filter);
        String summary = found.summary();
        if (!summary.equals(searchSummary.getText())) searchSummary.setText(summary);
        if (searchSummary.isVisible() != !summary.isEmpty()) {
            searchSummary.setVisible(!summary.isEmpty());
            frame.getContentPane().revalidate();
        }
        refreshNotice();
        boolean downloading = false;
        for (int i = 0; i < rows.model.size() && !downloading; i++) downloading = rows.model.get(i).status == Job.Status.DOWNLOADING;
        if (animation != null && downloading != animation.isRunning()) {
            if (downloading) animation.start();
            else animation.stop();
        }
        for (JobView.Filter f : JobView.Filter.values()) {
            chipFor.get(f).set(f == filter, found.counts().getOrDefault(f, 0));
        }
        boolean watching = prefs.isWatching();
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
        String folder = prefs.videosFolderLabel();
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
            case RETRY_ALL -> rows.shown().stream().filter(j -> JobView.matches(JobView.Filter.FAILED, j)).forEach(host::retry);
            case DELETE_ALL_FAILED -> removeAll(j -> JobView.matches(JobView.Filter.FAILED, j),
                    Lang.key("¿Quitar de la lista las %d descargas fallidas?"));
            case REMOVE_ALL_DONE -> removeAll(j -> j.status == Job.Status.DONE,
                    Lang.key("¿Quitar de la lista las %d descargas listas? Los videos se quedan en tu carpeta."));
            case DETAILS -> {
                details.setVisible(!details.isVisible());
                prefs.setDetailsOpen(details.isVisible());
                frame.getContentPane().revalidate();
            }
        }
        reload();
    }

    /** question: Spanish key with one %d. */
    private void removeAll(Predicate<Job> which, String question) {
        // only what the list shows: with a search, the rows it hides stay
        java.util.Set<Job> shown = java.util.Collections.newSetFromMap(new java.util.IdentityHashMap<>());
        shown.addAll(rows.shown());
        Predicate<Job> these = which.and(shown::contains);
        long n = rows.shown().stream().filter(these).count();
        if (n == 0) return;
        if (confirm(Lang.f(question, n))) host.removeFinished(these);
    }

    private boolean confirm(String question) {
        return Dialogs.confirm(frame, question, true);
    }

    private void run(JobView.Action a, Job j) {
        switch (a) {
            case CANCEL -> host.cancel(j);
            case TOP -> host.move(j, Integer.MIN_VALUE);
            case REMOVE -> host.remove(j);
            case PLAY -> {
                if (j.files.isEmpty()) return;
                if (Files.exists(Paths.get(j.files.get(0)))) {
                    host.open(j.files.get(0));
                } else {
                    showFieldMessage(Lang.t("No encuentro el archivo; quizá lo moviste o lo borraste."));
                    openVideosFolder();
                }
            }
            case REVEAL -> {
                if (j.files.isEmpty()) return;
                if (Files.exists(Paths.get(j.files.get(0)))) {
                    host.reveal(Paths.get(j.files.get(0)));
                } else { // Explorer would show an unrelated folder
                    showFieldMessage(Lang.t("No encuentro el archivo; quizá lo moviste o lo borraste."));
                    openVideosFolder();
                }
            }
            case OPEN_PAGE -> host.open(j.page.isEmpty() ? j.link.url() : j.page);
            case RETRY -> host.retry(j);
            case DELETE -> {
                if (Dialogs.confirmRemove(frame, j)) host.remove(j);
            }
            case DELETE_FILE -> {
                if (Dialogs.confirmDeleteFile(frame, j)) host.deleteFiles(j);
            }
            case ACTIONS -> openActions.accept(j);
        }
        reload();
    }

    /** The menu offers "" (all), then what the back counted, most first; the chosen one stays even at 0. */
    private static void offer(Choice<String> choice, Map<String, Integer> counts, Map<String, Integer> found) {
        List<String> options = new ArrayList<>();
        options.add("");
        options.addAll(found.keySet());
        if (!options.contains(choice.get())) options.add(choice.get());
        boolean changed = !counts.equals(found);
        counts.clear();
        counts.putAll(found);
        choice.setOptions(options);
        if (changed) choice.repaint();
    }

    private String siteLabel(String name) {
        if (name.isEmpty()) return Lang.t("Todos los sitios");
        Site s = Wire.site(name);
        return (s == null ? name : Lang.t(SiteNames.folderName(s))) + " (" + siteCounts.getOrDefault(name, 0) + ")";
    }

    private String authorLabel(String name) {
        return name.isEmpty() ? Lang.t("Todos los autores") : name + " (" + authorCounts.getOrDefault(name, 0) + ")";
    }

    private void showMenu(Job j, MouseEvent e) {
        JPopupMenu menu = new JPopupMenu();
        for (JobView.Action a : new JobView.Action[]{JobView.primary(j), JobView.secondary(j), JobView.dismiss(j)}) {
            if (a != null) menu.add(Menus.item(a.text(), () -> run(a, j)));
        }
        menu.add(Menus.item(Lang.t("Acciones…"), () -> run(JobView.Action.ACTIONS, j)));
        menu.addSeparator();
        menu.add(Menus.item(Lang.t("Copiar enlace"), () -> intake.copyToClipboardSilently(j.link.url())));
        menu.add(Menus.item(Lang.t("Detalles"), () -> {
            rows.list.setSelectedValue(j, false);
            if (!details.isVisible()) footerAction(JobView.FooterAction.DETAILS);
        }));
        Menus.style(menu);
        menu.show(e.getComponent(), e.getX(), e.getY());
    }

    private void refreshOutput() {
        if (!details.isVisible()) return;
        Job first = rows.list.getSelectedValue();
        String text;
        if (first == null) {
            text = Lang.t("Selecciona una descarga para ver qué pasó.");
        } else {
            String out = host.output(first);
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
        search.setOpaque(false);
        search.setForeground(p.text());
        search.setCaretColor(p.text());
        search.setBorder(new EmptyBorder(3, 10, 3, 10));
        searchSummary.setForeground(p.secondary());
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

    private static void link(JLabel l, Runnable r) {
        l.setFont(Fonts.SMALL);
        l.setCursor(Cursor.getPredefinedCursor(Cursor.HAND_CURSOR));
        l.addMouseListener(new MouseAdapter() {
            @Override
            public void mouseClicked(MouseEvent e) {
                r.run();
            }
        });
    }

    // ---------------------------------------------------------------- the list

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
                render(h, false, JobView.Filter.ALL, false, 720, "instagram -fulano", new File(dir, "downloads-search-light.png"));
                render(h, true, JobView.Filter.ALL, false, 720, "zzz", new File(dir, "downloads-search-none-dark.png"));
                PreviewHost starting = new PreviewHost(true);
                starting.queue.get(0).percent = -1; // "preparando…": the indeterminate sweep
                render(starting, false, JobView.Filter.DOWNLOADING, false, new File(dir, "downloads-starting-light.png"));
                PreviewHost narrow = new PreviewHost(true);
                narrow.prefs.folder = "/Volumes/Disco externo/Mis videos descargados/<red social>";
                render(narrow, false, JobView.Filter.FAILED, false, 660, new File(dir, "downloads-narrow-failed-light.png"));
                render(narrow, true, JobView.Filter.ALL, false, 660, new File(dir, "downloads-narrow-dark.png"));
                PreviewHost empty = new PreviewHost(false);
                empty.prefs.setWatching(false); // shows the switch off
                render(empty, false, JobView.Filter.ALL, false, new File(dir, "downloads-empty-light.png"));
                PreviewHost notice = new PreviewHost(true);
                notice.busy = true;
                notice.shownNotice = new JobView.Notice(JobView.Notice.Kind.ALREADY_DONE, List.of(
                        new Link(Site.TIKTOK, "tt:3", "https://www.tiktok.com/@a/video/3")));
                render(notice, false, JobView.Filter.ALL, false, new File(dir, "downloads-notice-light.png"));
                render(notice, true, JobView.Filter.ALL, false, 660, new File(dir, "downloads-notice-narrow-dark.png"));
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
        render(h, dark, f, details, width, "", out);
    }

    private static void render(PreviewHost h, boolean dark, JobView.Filter f, boolean details, int width, String query,
                               File out) throws Exception {
        Theme.force(dark);
        Lang.force(dark); // dark previews are in English, like SettingsDialog's: both languages get looked at
        h.prefs.setDetailsOpen(details);
        DownloadsWindow w = new DownloadsWindow(h, h, h.prefs, () -> {}, j -> {});
        w.search.setText(query);
        w.setFilter(f);
        if (details) w.rows.list.setSelectedIndex(3);
        JFrame fr = w.frame;
        fr.setSize(width, fr.getHeight());
        fr.addNotify();
        fr.validate();
        Previews.layoutAll(fr.getContentPane());
        w.refreshOutput();
        Previews.png(fr.getContentPane(), out);
        fr.dispose();
    }

    private void openVideosFolder() {
        host.openFolder(prefs.videosDir());
    }

}
