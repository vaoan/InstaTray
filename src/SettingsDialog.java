import java.awt.*;
import java.awt.event.ActionEvent;
import java.awt.event.KeyEvent;
import java.awt.image.BufferedImage;
import java.io.File;
import java.util.List;
import javax.imageio.ImageIO;
import javax.swing.*;
import javax.swing.border.EmptyBorder;
import instatray.core.Quality;
import instatray.core.Site;

/**
 * "Ajustes": the options that are set once (folder, clipboard, retries, notifications) and the cookie status.
 * Laid out like macOS System Settings: a rounded card per section, one row per option with its title and grey help on
 * the left and its control (switch, menu, button) right-aligned, so every control sits in one column.
 */
final class SettingsDialog {

    private static final Integer[] RETRIES = {0, 1, 2, 3, 4, 5};
    private static final Integer[] DELAYS = {10, 30, 60, 300};
    static final Font BASE = new Font(Font.SANS_SERIF, Font.PLAIN, 13);
    static final Font HELP = BASE.deriveFont(11f);
    static final Font HEADER = BASE.deriveFont(Font.BOLD, 11f);
    private static final int WIDTH = 520, PAD = 14, CONTROL_W = 120; // menus and "Cambiar…" share one width

    private final WindowHost host;
    private final JDialog dialog;
    private final JLabel folder = new JLabel();
    private final DownloadsWindow.Switch subfolders = new DownloadsWindow.Switch();
    private final DownloadsWindow.Switch watch = new DownloadsWindow.Switch();
    private final DownloadsWindow.Switch embeds = new DownloadsWindow.Switch();
    private final DownloadsWindow.Switch fast = new DownloadsWindow.Switch();
    private static final String CLEAN_HELP = Lang.key("Descargas a medias, pedazos sueltos y copias temporales de cookies.");
    private final JLabel cleanHelp = new JLabel();
    private final DownloadsWindow.PillButton clean =
            new DownloadsWindow.PillButton(Lang.key("Limpiar…"), null, false, this::cleanResidue);
    private final Choice<Integer> retries = new Choice<>(RETRIES, n -> n == 1 ? Lang.t("1 vez") : Lang.f("%d veces", n));
    private final Choice<Integer> delay = new Choice<>(DELAYS, sec -> sec < 60 ? sec + " s" : sec / 60 + " min");
    private final Choice<Theme.Mode> appearance = new Choice<>(Theme.Mode.values(), m -> Lang.t(m.label));
    private final Choice<Lang.Choice> language = new Choice<>(Lang.Choice.values(), Lang.Choice::display);
    private final DownloadsWindow.Switch notify = new DownloadsWindow.Switch();
    private final DownloadsWindow.Switch startup = new DownloadsWindow.Switch();
    private final JLabel startupHelp = new JLabel();
    private Autostart.Status autostart; // null until the host answers
    private final JLabel cookies = new JLabel();
    private final JLabel tools = new JLabel();
    private final DownloadsWindow.PillButton install;
    private static final String GENERAL = "general", QUALITY = "quality", COOKIES = "cookies";
    private final Choice<Quality> quality = new Choice<>(Quality.values(), SettingsDialog::qualityText);
    /** One menu per site: "Predeterminada (…)" (null) or a cap of its own. */
    private final java.util.Map<Site, Choice<SitePick>> siteQualities = new java.util.LinkedHashMap<>();
    private final JPanel qualityList = new JPanel();
    private final JPanel pages = new JPanel(new CardLayout());
    private final JPanel cookieList = new JPanel();
    private String page = GENERAL;
    private boolean loading;

    SettingsDialog(Frame owner, WindowHost host) {
        this.host = host;
        dialog = new JDialog(owner, Lang.t("Ajustes"), true);
        install = new DownloadsWindow.PillButton(Lang.key("Instalar o actualizar"), null, true, this::installTools);
        dialog.setDefaultCloseOperation(WindowConstants.HIDE_ON_CLOSE);

        // Two tabs: the options, and one row per site to pick its cookie file
        JPanel general = new JPanel();
        general.setLayout(new BoxLayout(general, BoxLayout.Y_AXIS));
        pages.add(scrolling(general), GENERAL);
        pages.add(qualityPage(), QUALITY);
        pages.add(cookiesPage(), COOKIES);
        JPanel tabs = new JPanel(new FlowLayout(FlowLayout.CENTER, 6, 0));
        tabs.setBorder(new EmptyBorder(8, 0, 2, 0));
        tabs.add(new Tab(Lang.key("General"), GENERAL));
        tabs.add(new Tab(Lang.key("Calidad"), QUALITY));
        tabs.add(new Tab(Lang.key("Cookies"), COOKIES));
        JPanel root = new JPanel(new BorderLayout());
        root.setBorder(new EmptyBorder(6, 20, 20, 20));
        root.add(tabs, BorderLayout.NORTH);
        root.add(pages, BorderLayout.CENTER);

        DownloadsWindow.PillButton change = new DownloadsWindow.PillButton(Lang.key("Cambiar…"), null, false, () -> {
            host.chooseVideosDir(dialog);
            load();
        });
        change.setPreferredSize(new Dimension(CONTROL_W, 28));
        folder.setFont(HELP);
        folder.putClientProperty("role", "help");
        card(general, Lang.key("Apariencia"),
                option(Lang.key("Tema"), Lang.key("Claro, oscuro o igual que el sistema."), appearance),
                option(Lang.key("Idioma"), Lang.key("Español, inglés o el del sistema."), language));
        card(general, Lang.key("Carpeta"),
                option(title(Lang.key("Carpeta de videos")), folder, change),
                option(Lang.key("Una subcarpeta por red social"), Lang.key("Videos/Instagram, Videos/YouTube…"), subfolders));
        card(general, Lang.key("Descargas"),
                option(Lang.key("Vigilar portapapeles"), Lang.key("Descarga sola cada enlace de video que copies."), watch),
                option(Lang.key("Buscar video embebido en otras páginas"),
                        Lang.key("Reproductores, HLS y <video> de sitios que no están en la lista."), embeds),
                option(Lang.key("Descarga rápida"),
                        Lang.key("Baja en paralelo los pedazos de los videos largos (Twitch, Kick…)."), fast),
                option(Lang.key("Si falla, reintentar"), Lang.key("Solo errores temporales: red, servidor, límite de peticiones."), retries),
                option(Lang.key("Espera entre reintentos"), Lang.key("Cada reintento espera un poco más."), delay));
        startupHelp.setFont(HELP);
        startupHelp.putClientProperty("role", "help");
        startupHelp.setText(Lang.t("Revisando…"));
        card(general, Lang.key("Inicio"),
                option(title(Lang.key("Abrir al iniciar sesión")), startupHelp, startup));
        card(general, Lang.key("Avisos"),
                option(Lang.key("Avisar si una descarga falla"), Lang.key("Las descargas que salen bien nunca avisan."), notify));
        cookies.setFont(BASE);
        cookies.setText(Lang.t("Buscando cookies…")); // sizes the row before the real summary arrives
        card(general, Lang.key("Cookies"),
                option(cookies, help(Lang.key("Exporta las cookies de cada sitio a Descargas para videos privados.")), null));
        tools.setFont(BASE);
        tools.setText(Lang.t("Revisando…"));
        clean.setPreferredSize(new Dimension(CONTROL_W, 28)); // the same column as "Cambiar…" and the menus
        cleanHelp.setFont(HELP);
        cleanHelp.putClientProperty("role", "help");
        cleanHelp.setText(Lang.t(CLEAN_HELP));
        card(general, Lang.key("Mantenimiento"),
                option(title(Lang.key("Limpiar residuos")), cleanHelp, clean));
        card(general, Lang.key("Requisitos"),
                option(tools, help(Platform.WINDOWS ? Lang.key("Instala lo que falte con winget y actualiza yt-dlp, gallery-dl, ffmpeg y deno.")
                        : Lang.key("Instala lo que falte con Homebrew y actualiza yt-dlp, gallery-dl, ffmpeg y deno.")),
                        install));

        subfolders.onToggle = () -> flip(subfolders, host::setSubfolders);
        watch.onToggle = () -> flip(watch, host::setWatching);
        embeds.onToggle = () -> flip(embeds, host::setEmbeds);
        fast.onToggle = () -> flip(fast, host::setFast);
        notify.onToggle = () -> flip(notify, host::setNotifications);
        startup.onToggle = this::flipAutostart;
        retries.onChange = n -> {
            if (!loading) host.setMaxRetries(n);
        };
        appearance.onChange = m -> {
            if (!loading) host.setAppearance(m);
        };
        language.onChange = c -> {
            if (!loading) host.setLanguage(c);
        };
        delay.onChange = sec -> {
            if (!loading) host.setRetryDelaySec(sec);
        };
        quality.onChange = q -> {
            if (loading) return;
            host.setQuality(q);
            siteQualities.values().forEach(Component::repaint); // "Predeterminada (…)" names it
        };

        int menu = Toolkit.getDefaultToolkit().getMenuShortcutKeyMaskEx();
        InputMap im = root.getInputMap(JComponent.WHEN_IN_FOCUSED_WINDOW);
        im.put(KeyStroke.getKeyStroke(KeyEvent.VK_ESCAPE, 0), "close");
        im.put(KeyStroke.getKeyStroke(KeyEvent.VK_W, menu), "close");
        root.getActionMap().put("close", new AbstractAction() {
            @Override
            public void actionPerformed(ActionEvent e) {
                dialog.setVisible(false);
            }
        });

        dialog.setContentPane(root);
        Theme.addListener(this::applyTheme);
        Lang.addListener(this::applyLanguage);
    }

    /** A site's pick in the Calidad tab: its own cap, or null to follow the general one. */
    private record SitePick(Quality quality) {
    }

    private static final SitePick[] SITE_PICKS = java.util.stream.Stream.concat(
            java.util.stream.Stream.of(new SitePick(null)),
            java.util.Arrays.stream(Quality.values()).map(SitePick::new)).toArray(SitePick[]::new);

    /** "Máxima", "1080p", "2160p (4K)". */
    static String qualityText(Quality q) {
        return switch (q) {
            case BEST -> Lang.t("Máxima");
            case P2160 -> "2160p (4K)";
            default -> q.label();
        };
    }

    /** The Calidad tab: the general cap, then one menu per yt-dlp site (gallery-dl takes the original file). */
    private JComponent qualityPage() {
        JLabel hint = help(Lang.key("La resolución más alta que se descarga. Si el video no la tiene más baja, se baja la que haya."));
        hint.setBorder(new EmptyBorder(12, PAD, 0, PAD));
        qualityList.setLayout(new BoxLayout(qualityList, BoxLayout.Y_AXIS));
        card(qualityList, Lang.key("General"),
                option(Lang.key("Calidad predeterminada"), Lang.key("La usan todas las redes sin una propia."), quality));
        Card card = new Card();
        boolean first = true;
        for (Site site : host.qualitySites()) {
            Choice<SitePick> pick = new Choice<>(SITE_PICKS, p -> p.quality() == null
                    ? Lang.f("Predeterminada (%s)", qualityText(host.quality())) : qualityText(p.quality()));
            pick.onChange = p -> {
                if (!loading) host.setSiteQuality(site, p.quality());
            };
            siteQualities.put(site, pick);
            JLabel name = Lang.text(new JLabel(), host.siteName(site));
            name.setFont(BASE);
            card.add(option(name, null, pick), first);
            first = false;
        }
        JLabel h = Lang.upper(new JLabel(), Lang.key("Por red social"));
        h.setFont(HEADER);
        h.putClientProperty("role", "header");
        h.setBorder(new EmptyBorder(14, PAD, 6, 0));
        JPanel hr = new JPanel(new BorderLayout());
        hr.add(h);
        hr.setAlignmentX(Component.LEFT_ALIGNMENT);
        hr.setMaximumSize(new Dimension(Integer.MAX_VALUE, hr.getPreferredSize().height));
        qualityList.add(hr);
        qualityList.add(card);
        JPanel top = new JPanel(new BorderLayout()); // keeps the cards at their own height
        top.add(qualityList, BorderLayout.NORTH);
        JScrollPane scroll = scrolling(top);
        scroll.setPreferredSize(new Dimension(WIDTH - 40, 420));
        JPanel page = new JPanel(new BorderLayout());
        page.add(hint, BorderLayout.NORTH);
        page.add(scroll, BorderLayout.CENTER);
        return page;
    }

    /** The Cookies tab: a line of help over a scrolling card with one row per site (filled by showCookieRows). */
    private JComponent cookiesPage() {
        cookieList.setLayout(new BoxLayout(cookieList, BoxLayout.Y_AXIS));
        JPanel top = new JPanel(new BorderLayout()); // keeps the card at its own height when the list is short
        top.add(cookieList, BorderLayout.NORTH);
        JScrollPane scroll = scrolling(top);
        scroll.setPreferredSize(new Dimension(WIDTH - 40, 420));
        JLabel hint = help(Lang.key("Elige el archivo de cookies de cada red social. Sin elegir, se usa el de Descargas."));
        hint.setBorder(new EmptyBorder(12, PAD, 0, PAD));
        JLabel hintOff = help(Lang.key("Apaga una red para que sus enlaces copiados no se bajen."));
        hintOff.setBorder(new EmptyBorder(2, PAD, 8, PAD));
        JPanel hints = new JPanel(new BorderLayout());
        hints.setOpaque(false);
        hints.add(hint, BorderLayout.NORTH);
        hints.add(hintOff, BorderLayout.SOUTH);
        JPanel page = new JPanel(new BorderLayout());
        page.add(hints, BorderLayout.NORTH);
        page.add(scroll, BorderLayout.CENTER);
        return page;
    }

    /** Vertical scroll only when needed; with room to spare it looks like the bare panel. */
    static JScrollPane scrolling(JComponent view) {
        JScrollPane scroll = new JScrollPane(view, ScrollPaneConstants.VERTICAL_SCROLLBAR_AS_NEEDED,
                ScrollPaneConstants.HORIZONTAL_SCROLLBAR_NEVER);
        scroll.setBorder(null);
        scroll.getVerticalScrollBar().setUnitIncrement(16);
        scroll.getVerticalScrollBar().setUI(new DownloadsWindow.GlassScrollBar()); // the main window's thin bar
        scroll.getVerticalScrollBar().setPreferredSize(new Dimension(10, 0));
        return scroll;
    }

    /** pack(), but never taller than the screen: the General tab then scrolls (small screens, big text). */
    private void fit() {
        dialog.pack();
        GraphicsConfiguration gc = dialog.getGraphicsConfiguration();
        if (gc == null) return;
        Rectangle screen = gc.getBounds();
        Insets in = Toolkit.getDefaultToolkit().getScreenInsets(gc);
        fit(screen.height - in.top - in.bottom - 20);
        if (dialog.isVisible()) { // keep it on screen after growing
            int top = screen.y + in.top, bottom = screen.y + screen.height - in.bottom;
            int y = Math.max(top, Math.min(dialog.getY(), bottom - dialog.getHeight()));
            if (y != dialog.getY()) dialog.setLocation(dialog.getX(), y);
        }
    }

    /** Caps the packed height at max, widening by the scroll bar that then shows. */
    private void fit(int max) {
        if (dialog.getHeight() <= max) return;
        dialog.setSize(dialog.getWidth() + 10, max); // GlassScrollBar's width
        dialog.validate();
    }

    /** One row per site: its name over the file in use, with "Elegir…" (and "Quitar" when the file was picked). */
    private void showCookieRows(List<WindowHost.CookieRow> rows) {
        cookieList.removeAll();
        Card card = new Card();
        boolean first = true;
        for (WindowHost.CookieRow row : rows) {
            JLabel name = new JLabel(row.name());
            name.setFont(BASE);
            JLabel file = new JLabel(row.on() ? cookieFileText(row) : Lang.t("Apagada: sus enlaces copiados no se bajan"));
            file.setFont(HELP);
            file.putClientProperty("role", "help");
            if (row.file() != null) file.setToolTipText(row.file().toString());
            JPanel buttons = new JPanel(new FlowLayout(FlowLayout.RIGHT, 6, 0));
            buttons.setOpaque(false);
            if (row.chosen()) {
                buttons.add(new DownloadsWindow.PillButton(Lang.key("Quitar"), null, false, () -> {
                    host.clearCookieFile(row.site());
                    refreshCookies();
                }));
            }
            buttons.add(new DownloadsWindow.PillButton(Lang.key("Elegir…"), null, false, () -> {
                host.chooseCookieFile(dialog, row.site());
                refreshCookies();
            }));
            DownloadsWindow.Switch on = new DownloadsWindow.Switch();
            on.setOn(row.on());
            on.setToolTipText(Lang.t("Bajar los enlaces de esta red social"));
            on.onToggle = () -> {
                host.setSiteOn(row.site(), !on.isOn());
                refreshCookies();
            };
            JPanel holder = new JPanel(new FlowLayout(FlowLayout.CENTER, 0, 5)); // the switch centred on the pills
            holder.setOpaque(false);
            holder.add(on);
            buttons.add(Box.createHorizontalStrut(6));
            buttons.add(holder);
            card.add(option(name, file, buttons), first);
            first = false;
        }
        cookieList.add(card);
        applyTheme();
        cookieList.revalidate();
    }

    private static String cookieFileText(WindowHost.CookieRow row) {
        if (row.file() == null) return Lang.t("Sin cookies");
        String name = row.file().getFileName().toString();
        if (name.length() > 44) name = name.substring(0, 43) + "…";
        return row.chosen() ? name : Lang.f("En Descargas: %s", name);
    }

    /** The Cookies tab's rows and the summary line of the General tab, again. */
    private void refreshCookies() {
        host.cookieRows(this::showCookieRows);
        host.cookiesSummary(cookies::setText);
    }

    /**
     * The switch is on whenever the system opens InstaTray at login, also when it opens another copy: the help line
     * then names that copy, and a click makes it this one (the other entries are removed).
     */
    private void showAutostart(Autostart.Status status) {
        autostart = status;
        startup.setOn(status.state() == Autostart.State.ON || status.state() == Autostart.State.OTHER);
        String other = status.other().length() > 52 ? "…" + status.other().substring(status.other().length() - 51) : status.other();
        startupHelp.setText(switch (status.state()) {
            case OTHER -> Lang.f("Ahora abre otra copia: %s. Pulsa para que abra esta.", other);
            case UNAVAILABLE -> Lang.t("Solo con la app instalada.");
            default -> Lang.t("InstaTray se abre sola cuando inicias sesión.");
        });
        startupHelp.setToolTipText(status.state() == Autostart.State.OTHER ? status.other() : null);
        if (dialog.isVisible()) fit();
    }

    private void flipAutostart() {
        if (autostart == null || autostart.state() == Autostart.State.UNAVAILABLE) return;
        boolean on = autostart.state() != Autostart.State.ON; // OFF -> on; OTHER -> on, for this copy
        autostart = null; // ignores clicks until the answer
        startup.setOn(on);
        host.setAutostart(on, this::showAutostart);
    }

    private void showPage(String which) {
        page = which;
        ((CardLayout) pages.getLayout()).show(pages, which);
        dialog.getContentPane().repaint();
    }

    /** A tab of the dialog: a pill, filled while its page is the one showing. */
    private final class Tab extends JComponent {
        private final String label, shows;
        private boolean hover;

        /** label: Spanish key. */
        Tab(String label, String shows) {
            this.label = label;
            this.shows = shows;
            setCursor(Cursor.getPredefinedCursor(Cursor.HAND_CURSOR));
            addMouseListener(new java.awt.event.MouseAdapter() {
                @Override
                public void mousePressed(java.awt.event.MouseEvent e) {
                    showPage(shows);
                }

                @Override
                public void mouseEntered(java.awt.event.MouseEvent e) {
                    hover = true;
                    repaint();
                }

                @Override
                public void mouseExited(java.awt.event.MouseEvent e) {
                    hover = false;
                    repaint();
                }
            });
        }

        @Override
        public Dimension getPreferredSize() {
            return new Dimension(getFontMetrics(BASE.deriveFont(Font.BOLD)).stringWidth(Lang.t(label)) + 36, 28);
        }

        @Override
        protected void paintComponent(Graphics g0) {
            Graphics2D g = (Graphics2D) g0.create();
            g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
            g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
            DownloadsWindow.paintButton(g, new Rectangle(0, 0, getWidth(), getHeight()), label, null, shows.equals(page), hover,
                    Theme.current());
            g.dispose();
        }
    }

    /** Labels remember their Spanish key; the cookie and tools lines are recomputed. */
    private void applyLanguage() {
        dialog.setTitle(Lang.t("Ajustes"));
        Lang.relabel(dialog.getContentPane());
        load();
        if (dialog.isVisible()) host.cookieRows(this::showCookieRows);
        if (autostart != null) showAutostart(autostart);
        if (dialog.isVisible()) host.cookiesSummary(text -> {
            cookies.setText(text);
            fit();
        });
        dialog.getContentPane().repaint();
        if (dialog.isVisible()) fit();
    }

    /** Re-reads every value, shows the dialog (blocks: it is modal). */
    void open() {
        load();
        cookies.setText(Lang.t("Buscando cookies…"));
        host.cookiesSummary(text -> {
            cookies.setText(text);
            fit(); // the summary is usually wider than "Buscando cookies…"
        });
        host.cookieRows(this::showCookieRows);
        host.autostart(this::showAutostart);
        applyTheme();
        fit();
        dialog.setLocationRelativeTo(dialog.getOwner());
        dialog.setVisible(true);
    }

    /** Looks for leftovers, says how much they are, deletes them for good after a Yes (No by default). */
    private void cleanResidue() {
        clean.setEnabled(false);
        cleanHelp.setText(Lang.t("Buscando…"));
        host.findResidue(r -> {
            String unreadable = r.folderUnreadable() ? " " + Lang.t("(La carpeta de videos no se revisó: es una carpeta general o macOS no dejó.)") : "";
            if (r.files().isEmpty()) {
                cleanHelp.setText(Lang.t("No hay residuos.") + unreadable);
                clean.setEnabled(true);
                fit();
                return;
            }
            String size = InstaTray.formatBytes(r.bytes());
            String question = r.files().size() == 1
                    ? Lang.f("Se borrará 1 archivo de residuos (%s) para siempre. ¿Seguir?", size)
                    : Lang.f("Se borrarán %d archivos de residuos (%s) para siempre. ¿Seguir?", r.files().size(), size);
            if (!DownloadsWindow.confirm(dialog, question, false)) {
                cleanHelp.setText(Lang.t(CLEAN_HELP));
                clean.setEnabled(true);
                return;
            }
            host.deleteResidue(r, text -> {
                cleanHelp.setText(text + unreadable);
                clean.setEnabled(true);
                fit();
            });
        });
    }

    private void installTools() {
        install.setEnabled(false);
        host.installTools(text -> {
            tools.setText(text);
            fit();
        }, () -> install.setEnabled(true));
    }

    private void showToolsState() {
        if (!install.isEnabled()) return; // an install is running: keep its progress line
        List<String> missing = host.missingTools();
        tools.setText(missing.isEmpty() ? Lang.t("Todo instalado ✓") : Lang.f("Falta: %s", String.join(", ", missing)));
    }

    private void load() {
        showToolsState();
        loading = true;
        folder.setText(host.videosFolderLabel());
        subfolders.setOn(host.subfolders());
        watch.setOn(host.isWatching());
        embeds.setOn(host.embeds());
        fast.setOn(host.fast());
        notify.setOn(host.notifications());
        retries.set(host.maxRetries());
        delay.set(host.retryDelaySec());
        appearance.set(host.appearance());
        language.set(host.language());
        quality.set(host.quality());
        siteQualities.forEach((site, pick) -> pick.set(new SitePick(host.siteQuality(site))));
        loading = false;
    }

    private void applyTheme() {
        Theme.Palette p = Theme.current();
        paint(dialog.getContentPane(), p);
        dialog.getContentPane().repaint();
    }

    static void paint(Component c, Theme.Palette p) {
        if (c instanceof JPanel || c instanceof JViewport) c.setBackground(p.window());
        if (c instanceof JLabel l) {
            Object role = l.getClientProperty("role");
            l.setForeground("help".equals(role) || "header".equals(role) ? p.secondary() : p.text());
        }
        if (c instanceof Container k) for (Component child : k.getComponents()) paint(child, p);
    }

    private void flip(DownloadsWindow.Switch s, java.util.function.Consumer<Boolean> set) {
        s.setOn(!s.isOn());
        set.accept(s.isOn());
        load(); // e.g. subfolders changes nothing else, but keeps every control showing the saved value
    }

    // ---------------------------------------------------------------- layout helpers

    /** Grey caps header, then a rounded card holding the rows, separated by inset hairlines. */
    static void card(JPanel root, String title, JComponent... rows) {
        JLabel h = Lang.upper(new JLabel(), title);
        h.setFont(HEADER);
        h.putClientProperty("role", "header");
        h.setBorder(new EmptyBorder(14, PAD, 6, 0));
        JPanel hr = new JPanel(new BorderLayout());
        hr.add(h);
        hr.setAlignmentX(Component.LEFT_ALIGNMENT);
        hr.setMaximumSize(new Dimension(Integer.MAX_VALUE, hr.getPreferredSize().height));
        root.add(hr);
        Card card = new Card();
        for (int i = 0; i < rows.length; i++) card.add(rows[i], i == 0);
        root.add(card);
    }

    static JComponent option(String title, String helpText, JComponent control) {
        return option(title(title), help(helpText), control);
    }

    /** One row: title over help on the left, the control right-aligned and vertically centred. */
    static JComponent option(JLabel title, JLabel help, JComponent control) {
        JPanel text = new JPanel();
        text.setOpaque(false);
        text.setLayout(new BoxLayout(text, BoxLayout.Y_AXIS));
        text.add(title);
        if (help != null) {
            text.add(Box.createVerticalStrut(2));
            text.add(help);
        }
        JPanel row = new JPanel(new GridBagLayout());
        row.setOpaque(false);
        row.setBorder(new EmptyBorder(10, PAD, 10, PAD));
        GridBagConstraints c = new GridBagConstraints();
        c.weightx = 1;
        c.fill = GridBagConstraints.HORIZONTAL;
        c.anchor = GridBagConstraints.WEST;
        row.add(text, c);
        if (control != null) {
            c.weightx = 0;
            c.fill = GridBagConstraints.NONE;
            c.anchor = GridBagConstraints.EAST;
            c.insets = new Insets(0, 16, 0, 0);
            row.add(control, c);
        }
        return row;
    }

    /** text: Spanish key. */
    static JLabel title(String text) {
        JLabel l = Lang.text(new JLabel(), text);
        l.setFont(BASE);
        return l;
    }

    static JLabel help(String text) {
        JLabel l = Lang.text(new JLabel(), text);
        l.setFont(HELP);
        l.putClientProperty("role", "help");
        return l;
    }

    /** The rounded section background (System Settings' grouped list). */
    private static final class Card extends JPanel {
        Card() {
            setOpaque(false);
            setLayout(new BoxLayout(this, BoxLayout.Y_AXIS));
            setAlignmentX(Component.LEFT_ALIGNMENT);
        }

        void add(JComponent row, boolean firstRow) {
            row.setAlignmentX(Component.LEFT_ALIGNMENT);
            if (!firstRow) add(new Hairline());
            add(row);
            setMaximumSize(new Dimension(Integer.MAX_VALUE, getPreferredSize().height));
        }

        @Override
        protected void paintComponent(Graphics g0) {
            Graphics2D g = (Graphics2D) g0.create();
            g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
            Theme.Palette p = Theme.current();
            java.awt.geom.RoundRectangle2D r = new java.awt.geom.RoundRectangle2D.Double(.5, .5, getWidth() - 1, getHeight() - 1, 16, 16);
            g.setColor(p.row());
            g.fill(r);
            g.setColor(Theme.isDark() ? Glass.rgba(0xFFFFFF, 20) : Glass.rgba(0x000000, 22));
            g.draw(r);
            g.dispose();
        }
    }

    /** Separator between rows of a card, inset like macOS lists. */
    private static final class Hairline extends JComponent {
        Hairline() {
            setAlignmentX(Component.LEFT_ALIGNMENT);
        }

        @Override
        public Dimension getPreferredSize() {
            return new Dimension(WIDTH - 40, 1);
        }

        @Override
        public Dimension getMaximumSize() {
            return new Dimension(Integer.MAX_VALUE, 1);
        }

        @Override
        protected void paintComponent(Graphics g) {
            g.setColor(Theme.current().separator());
            g.fillRect(PAD, 0, getWidth() - PAD * 2, 1);
        }
    }

    /** A pop-up menu as a clear glass pill: "2 veces ⌄"; the options open in a menu under it. */
    private static final class Choice<T> extends JComponent {
        java.util.function.Consumer<T> onChange = v -> {};
        private final T[] options;
        private final java.util.function.Function<T, String> text;
        private T value;
        private boolean hover;

        Choice(T[] options, java.util.function.Function<T, String> text) {
            this.options = options;
            this.text = text;
            value = options[0];
            setCursor(Cursor.getPredefinedCursor(Cursor.HAND_CURSOR));
            addMouseListener(new java.awt.event.MouseAdapter() {
                @Override
                public void mousePressed(java.awt.event.MouseEvent e) {
                    JPopupMenu menu = new JPopupMenu();
                    for (T o : Choice.this.options) {
                        JMenuItem item = new JCheckBoxMenuItem(text.apply(o), o.equals(value));
                        item.addActionListener(ev -> {
                            set(o);
                            onChange.accept(o);
                        });
                        menu.add(item);
                    }
                    DownloadsWindow.styleMenu(menu);
                    menu.show(Choice.this, 0, getHeight());
                }

                @Override
                public void mouseEntered(java.awt.event.MouseEvent e) {
                    hover = true;
                    repaint();
                }

                @Override
                public void mouseExited(java.awt.event.MouseEvent e) {
                    hover = false;
                    repaint();
                }
            });
        }

        void set(T v) {
            value = v;
            repaint();
        }

        @Override
        public Dimension getPreferredSize() {
            FontMetrics fm = getFontMetrics(BASE);
            int w = 0;
            for (T o : options) w = Math.max(w, fm.stringWidth(text.apply(o)));
            return new Dimension(Math.max(CONTROL_W, w + 44), 28);
        }

        @Override
        protected void paintComponent(Graphics g0) {
            Graphics2D g = (Graphics2D) g0.create();
            g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
            g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
            Theme.Palette p = Theme.current();
            Glass.button(g, new Rectangle(0, 0, getWidth(), getHeight()), false, hover, Theme.isDark());
            g.setFont(BASE);
            FontMetrics fm = g.getFontMetrics();
            g.setColor(p.buttonText());
            g.drawString(text.apply(value), 14, (getHeight() - 2 + fm.getAscent() - fm.getDescent()) / 2);
            // chevron
            double cx = getWidth() - 17, cy = (getHeight() - 2) / 2.0;
            g.setStroke(new BasicStroke(1.5f, BasicStroke.CAP_ROUND, BasicStroke.JOIN_ROUND));
            java.awt.geom.Path2D v = new java.awt.geom.Path2D.Double();
            v.moveTo(cx - 3.5, cy - 1.5);
            v.lineTo(cx, cy + 2);
            v.lineTo(cx + 3.5, cy - 1.5);
            g.setColor(p.secondary());
            g.draw(v);
            g.dispose();
        }
    }

    // ---------------------------------------------------------------- --preview

    /** java SettingsDialog --preview DIR: settings-light.png and settings-dark.png. */
    public static void main(String[] args) throws Exception {
        if (args.length < 2 || !args[0].equals("--preview")) {
            System.err.println("usage: SettingsDialog --preview DIR");
            System.exit(2);
        }
        File dir = new File(args[1]);
        dir.mkdirs();
        EventQueue.invokeAndWait(() -> {
            try {
                for (boolean dark : new boolean[]{false, true}) {
                    Theme.force(dark);
                    Lang.force(dark); // dark preview in English: both languages get looked at
                    SettingsDialog s = new SettingsDialog(null, new DownloadsWindow.PreviewHost(false));
                    s.load();
                    s.host.cookiesSummary(s.cookies::setText);
                    s.host.autostart(s::showAutostart);
                    s.applyTheme();
                    s.dialog.pack();
                    Container cp = s.dialog.getContentPane();
                    DownloadsWindow.layoutAll(cp);
                    BufferedImage img = new BufferedImage(cp.getWidth() * 2, cp.getHeight() * 2, BufferedImage.TYPE_INT_ARGB);
                    Graphics2D g = img.createGraphics();
                    g.scale(2, 2);
                    cp.printAll(g);
                    g.dispose();
                    ImageIO.write(img, "png", new File(dir, dark ? "settings-dark.png" : "settings-light.png"));
                    s.fit(480); // a short screen: the General tab scrolls
                    DownloadsWindow.layoutAll(cp);
                    BufferedImage shortImg = new BufferedImage(cp.getWidth() * 2, cp.getHeight() * 2, BufferedImage.TYPE_INT_ARGB);
                    g = shortImg.createGraphics();
                    g.scale(2, 2);
                    cp.printAll(g);
                    g.dispose();
                    ImageIO.write(shortImg, "png", new File(dir, dark ? "settings-short-dark.png" : "settings-short-light.png"));
                    s.dialog.pack();
                    DownloadsWindow.layoutAll(cp);
                    s.showPage(COOKIES);
                    s.host.cookieRows(s::showCookieRows);
                    DownloadsWindow.layoutAll(cp);
                    g = img.createGraphics();
                    g.scale(2, 2);
                    cp.printAll(g);
                    g.dispose();
                    ImageIO.write(img, "png", new File(dir, dark ? "settings-cookies-dark.png" : "settings-cookies-light.png"));
                    s.showPage(QUALITY);
                    DownloadsWindow.layoutAll(cp);
                    g = img.createGraphics();
                    g.scale(2, 2);
                    cp.printAll(g);
                    g.dispose();
                    ImageIO.write(img, "png", new File(dir, dark ? "settings-quality-dark.png" : "settings-quality-light.png"));
                    s.dialog.dispose();
                }
            } catch (Exception e) {
                throw new RuntimeException(e);
            }
        });
        System.exit(0);
    }
}
