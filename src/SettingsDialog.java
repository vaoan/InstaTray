import java.awt.*;
import java.awt.event.ActionEvent;
import java.awt.event.KeyEvent;
import java.io.File;
import java.util.List;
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
    private static final int WIDTH = 520;

    private final Prefs prefs;
    private final SetupHost host;
    private final JDialog dialog;
    private final JLabel folder = new JLabel();
    private final Switch subfolders = new Switch();
    private final Switch watch = new Switch();
    private final Switch embeds = new Switch();
    private final Switch fast = new Switch();
    /** The interface opens (hidden) with InstaTray; off = only the back runs until the window is asked for. */
    private final Switch withFront = new Switch();
    private static final String CLEAN_HELP = Lang.key("Descargas a medias, pedazos sueltos y copias temporales de cookies.");
    private final JLabel cleanHelp = new JLabel();
    private final PillButton clean =
            new PillButton(Lang.key("Limpiar…"), null, false, this::cleanResidue);
    private final Choice<Integer> retries = new Choice<>(RETRIES, n -> n == 1 ? Lang.t("1 vez") : Lang.f("%d veces", n));
    private final Choice<Integer> delay = new Choice<>(DELAYS, sec -> sec < 60 ? sec + " s" : sec / 60 + " min");
    private final Choice<Theme.Mode> appearance = new Choice<>(Theme.Mode.values(), m -> Lang.t(m.label));
    private final Choice<Lang.Choice> language = new Choice<>(Lang.Choice.values(), Lang.Choice::display);
    private final Switch notify = new Switch();
    private final Switch startup = new Switch();
    private final JLabel startupHelp = new JLabel();
    private Autostart.Status autostart; // null until the host answers
    private final JLabel cookies = new JLabel();
    private final JLabel tools = new JLabel();
    private final PillButton install;
    private static final String GENERAL = "general", QUALITY = "quality", COOKIES = "cookies";
    private final Choice<Quality> quality = new Choice<>(Quality.values(), Form::qualityText);
    /** One menu per site: "Predeterminada (…)" (null) or a cap of its own. */
    private final java.util.Map<Site, Choice<SitePick>> siteQualities = new java.util.LinkedHashMap<>();
    private final JPanel qualityList = new JPanel();
    private final JPanel pages = new JPanel(new CardLayout());
    private final JPanel cookieList = new JPanel();
    private String page = GENERAL;
    private boolean loading;

    SettingsDialog(Frame owner, Prefs prefs, SetupHost host) {
        this.prefs = prefs;
        this.host = host;
        dialog = new JDialog(owner, Lang.t("Ajustes"), true);
        install = new PillButton(Lang.key("Instalar o actualizar"), null, true, this::installTools);
        dialog.setDefaultCloseOperation(WindowConstants.HIDE_ON_CLOSE);

        pages.add(generalPage(), GENERAL);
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

        saveChoices();
        Keys.closeWith(root, () -> dialog.setVisible(false));
        dialog.setContentPane(root);
        Theme.addListener(this::applyTheme);
        Lang.addListener(this::applyLanguage);
    }

    /** The "General" tab: one card per section. */
    private JComponent generalPage() {
        JPanel general = new JPanel();
        general.setLayout(new BoxLayout(general, BoxLayout.Y_AXIS));
        PillButton change = new PillButton(Lang.key("Cambiar…"), null, false, () -> {
            host.chooseVideosDir(dialog);
            load();
        });
        change.setPreferredSize(new Dimension(Form.CONTROL_W, 28));
        clean.setPreferredSize(new Dimension(Form.CONTROL_W, 28)); // the same column as "Cambiar…" and the menus
        asHelp(folder, null);
        asHelp(startupHelp, Lang.t("Revisando…"));
        asHelp(cleanHelp, Lang.t(CLEAN_HELP));
        cookies.setFont(Fonts.BASE);
        cookies.setText(Lang.t("Buscando cookies…")); // sizes the row before the real summary arrives
        tools.setFont(Fonts.BASE);
        tools.setText(Lang.t("Revisando…"));

        Form.card(general, Lang.key("Apariencia"),
                Form.option(Lang.key("Tema"), Lang.key("Claro, oscuro o igual que el sistema."), appearance),
                Form.option(Lang.key("Idioma"), Lang.key("Español, inglés o el del sistema."), language));
        Form.card(general, Lang.key("Carpeta"),
                Form.option(Form.title(Lang.key("Carpeta de videos")), folder, change),
                Form.option(Lang.key("Una subcarpeta por red social"), Lang.key("Videos/Instagram, Videos/YouTube…"), subfolders));
        Form.card(general, Lang.key("Descargas"),
                Form.option(Lang.key("Vigilar portapapeles"), Lang.key("Descarga sola cada enlace de video que copies."), watch),
                Form.option(Lang.key("Buscar video embebido en otras páginas"),
                        Lang.key("Reproductores, HLS y <video> de sitios que no están en la lista."), embeds),
                Form.option(Lang.key("Descarga rápida"),
                        Lang.key("Baja en paralelo los pedazos de los videos largos (Twitch, Kick…)."), fast),
                Form.option(Lang.key("Si falla, reintentar"), Lang.key("Solo errores temporales: red, servidor, límite de peticiones."), retries),
                Form.option(Lang.key("Espera entre reintentos"), Lang.key("Cada reintento espera un poco más."), delay));
        Form.card(general, Lang.key("Inicio"),
                Form.option(Form.title(Lang.key("Abrir al iniciar sesión")), startupHelp, startup),
                Form.option(Lang.key("Cargar también la ventana"),
                        Lang.key("Apagada, solo arranca lo que descarga: la ventana tarda un poco más en abrir."), withFront));
        Form.card(general, Lang.key("Avisos"),
                Form.option(Lang.key("Avisar si una descarga falla"), Lang.key("Las descargas que salen bien nunca avisan."), notify));
        Form.card(general, Lang.key("Cookies"),
                Form.option(cookies, Form.help(Lang.key("Exporta las cookies de cada sitio a Descargas para videos privados.")), null));
        Form.card(general, Lang.key("Mantenimiento"),
                Form.option(Form.title(Lang.key("Limpiar residuos")), cleanHelp, clean));
        Form.card(general, Lang.key("Requisitos"),
                Form.option(tools, Form.help(Platform.WINDOWS ? Lang.key("Instala lo que falte con winget y actualiza yt-dlp, gallery-dl, ffmpeg y deno.")
                        : Lang.key("Instala lo que falte con Homebrew y actualiza yt-dlp, gallery-dl, ffmpeg y deno.")),
                        install));
        return Form.scrolling(general);
    }

    /** A grey line under a row's title whose text changes (the fixed ones are {@link Form#help}). */
    private static void asHelp(JLabel label, String text) {
        label.setFont(Form.HELP);
        label.putClientProperty("role", "help");
        if (text != null) label.setText(text);
    }

    /** Every control saves what the user picks (and nothing while {@link #load} is filling them in). */
    private void saveChoices() {
        subfolders.onToggle = () -> flip(subfolders, prefs::setSubfolders);
        watch.onToggle = () -> flip(watch, prefs::setWatching);
        embeds.onToggle = () -> flip(embeds, prefs::setEmbeds);
        fast.onToggle = () -> flip(fast, prefs::setFast);
        withFront.onToggle = () -> flip(withFront, prefs::setFrontAtStart);
        notify.onToggle = () -> flip(notify, prefs::setNotifications);
        startup.onToggle = this::flipAutostart;
        retries.onChange = picked(prefs::setMaxRetries);
        delay.onChange = picked(prefs::setRetryDelaySec);
        appearance.onChange = picked(prefs::setAppearance);
        language.onChange = picked(prefs::setLanguage);
        quality.onChange = picked(q -> {
            prefs.setQuality(q);
            siteQualities.values().forEach(Component::repaint); // "Predeterminada (…)" names it
        });
    }

    private <T> java.util.function.Consumer<T> picked(java.util.function.Consumer<T> save) {
        return value -> {
            if (!loading) save.accept(value);
        };
    }


    /** A site's pick in the Calidad tab: its own cap, or null to follow the general one. */
    private record SitePick(Quality quality) {
    }

    private static final SitePick[] SITE_PICKS = java.util.stream.Stream.concat(
            java.util.stream.Stream.of(new SitePick(null)),
            java.util.Arrays.stream(Quality.values()).map(SitePick::new)).toArray(SitePick[]::new);

    /** The Calidad tab: the general cap, then one menu per yt-dlp site (gallery-dl takes the original file). */
    private JComponent qualityPage() {
        JLabel hint = Form.help(Lang.key("La resolución más alta que se descarga. Si el video no la tiene más baja, se baja la que haya."));
        hint.setBorder(new EmptyBorder(12, Form.PAD, 0, Form.PAD));
        qualityList.setLayout(new BoxLayout(qualityList, BoxLayout.Y_AXIS));
        Form.card(qualityList, Lang.key("General"),
                Form.option(Lang.key("Calidad predeterminada"), Lang.key("La usan todas las redes sin una propia."), quality));
        Form.Card card = new Form.Card();
        boolean first = true;
        for (Site site : prefs.qualitySites()) {
            Choice<SitePick> pick = new Choice<>(SITE_PICKS, p -> p.quality() == null
                    ? Lang.f("Predeterminada (%s)", Form.qualityText(prefs.quality())) : Form.qualityText(p.quality()));
            pick.onChange = p -> {
                if (!loading) prefs.setSiteQuality(site, p.quality());
            };
            siteQualities.put(site, pick);
            JLabel name = Lang.text(new JLabel(), SiteNames.folderName(site));
            name.setFont(Fonts.BASE);
            card.add(Form.option(name, null, pick), first);
            first = false;
        }
        JLabel h = Lang.upper(new JLabel(), Lang.key("Por red social"));
        h.setFont(Form.HEADER);
        h.putClientProperty("role", "header");
        h.setBorder(new EmptyBorder(14, Form.PAD, 6, 0));
        JPanel hr = new JPanel(new BorderLayout());
        hr.add(h);
        hr.setAlignmentX(Component.LEFT_ALIGNMENT);
        hr.setMaximumSize(new Dimension(Integer.MAX_VALUE, hr.getPreferredSize().height));
        qualityList.add(hr);
        qualityList.add(card);
        JPanel top = new JPanel(new BorderLayout()); // keeps the cards at their own height
        top.add(qualityList, BorderLayout.NORTH);
        JScrollPane scroll = Form.scrolling(top);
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
        JScrollPane scroll = Form.scrolling(top);
        scroll.setPreferredSize(new Dimension(WIDTH - 40, 420));
        JLabel hint = Form.help(Lang.key("Elige el archivo de cookies de cada red social. Sin elegir, se usa el de Descargas."));
        hint.setBorder(new EmptyBorder(12, Form.PAD, 0, Form.PAD));
        JLabel hintOff = Form.help(Lang.key("Apaga una red para que sus enlaces copiados no se bajen."));
        hintOff.setBorder(new EmptyBorder(2, Form.PAD, 8, Form.PAD));
        JPanel hints = new JPanel(new BorderLayout());
        hints.setOpaque(false);
        hints.add(hint, BorderLayout.NORTH);
        hints.add(hintOff, BorderLayout.SOUTH);
        JPanel page = new JPanel(new BorderLayout());
        page.add(hints, BorderLayout.NORTH);
        page.add(scroll, BorderLayout.CENTER);
        return page;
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
    private void showCookieRows(List<SetupHost.CookieRow> rows) {
        cookieList.removeAll();
        Form.Card card = new Form.Card();
        boolean first = true;
        for (SetupHost.CookieRow row : rows) {
            JLabel name = new JLabel(row.name());
            name.setFont(Fonts.BASE);
            JLabel file = new JLabel(row.on() ? cookieFileText(row) : Lang.t("Apagada: sus enlaces copiados no se bajan"));
            file.setFont(Form.HELP);
            file.putClientProperty("role", "help");
            if (row.file() != null) file.setToolTipText(row.file().toString());
            JPanel buttons = new JPanel(new FlowLayout(FlowLayout.RIGHT, 6, 0));
            buttons.setOpaque(false);
            if (row.chosen()) {
                buttons.add(new PillButton(Lang.key("Quitar"), null, false, () -> {
                    prefs.setChosenCookies(row.site(), null);
                    refreshCookies();
                }));
            }
            buttons.add(new PillButton(Lang.key("Elegir…"), null, false, () -> {
                host.chooseCookieFile(dialog, row.site());
                refreshCookies();
            }));
            Switch on = new Switch();
            on.setOn(row.on());
            on.setToolTipText(Lang.t("Bajar los enlaces de esta red social"));
            on.onToggle = () -> {
                prefs.setSiteOn(row.site(), !on.isOn());
                refreshCookies();
            };
            JPanel holder = new JPanel(new FlowLayout(FlowLayout.CENTER, 0, 5)); // the switch centred on the pills
            holder.setOpaque(false);
            holder.add(on);
            buttons.add(Box.createHorizontalStrut(6));
            buttons.add(holder);
            card.add(Form.option(name, file, buttons), first);
            first = false;
        }
        cookieList.add(card);
        applyTheme();
        cookieList.revalidate();
    }

    private static String cookieFileText(SetupHost.CookieRow row) {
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
            return new Dimension(getFontMetrics(Fonts.BASE.deriveFont(Font.BOLD)).stringWidth(Lang.t(label)) + 36, 28);
        }

        @Override
        protected void paintComponent(Graphics g0) {
            Graphics2D g = (Graphics2D) g0.create();
            g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
            g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
            PillButton.paintButton(g, new Rectangle(0, 0, getWidth(), getHeight()), label, null, shows.equals(page), hover,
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
            String size = Format.bytes(r.bytes());
            String question = r.files().size() == 1
                    ? Lang.f("Se borrará 1 archivo de residuos (%s) para siempre. ¿Seguir?", size)
                    : Lang.f("Se borrarán %d archivos de residuos (%s) para siempre. ¿Seguir?", r.files().size(), size);
            if (!Dialogs.confirm(dialog, question, false)) {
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
        folder.setText(prefs.videosFolderLabel());
        subfolders.setOn(prefs.subfolders());
        watch.setOn(prefs.isWatching());
        embeds.setOn(prefs.embeds());
        fast.setOn(prefs.fast());
        withFront.setOn(prefs.frontAtStart());
        notify.setOn(prefs.notifications());
        retries.set(prefs.maxRetries());
        delay.set(prefs.retryDelaySec());
        appearance.set(prefs.appearance());
        language.set(prefs.language());
        quality.set(prefs.quality());
        siteQualities.forEach((site, pick) -> pick.set(new SitePick(prefs.siteQuality(site))));
        loading = false;
    }

    private void applyTheme() {
        Theme.Palette p = Theme.current();
        Form.paint(dialog.getContentPane(), p);
        dialog.getContentPane().repaint();
    }

    private void flip(Switch s, java.util.function.Consumer<Boolean> set) {
        s.setOn(!s.isOn());
        set.accept(s.isOn());
        load(); // e.g. subfolders changes nothing else, but keeps every control showing the saved value
    }

    // ---------------------------------------------------------------- layout helpers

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
                    SettingsDialog s = new SettingsDialog(null, new PreviewHost.PreviewPrefs(), new PreviewHost(false));
                    s.load();
                    s.host.cookiesSummary(s.cookies::setText);
                    s.host.autostart(s::showAutostart);
                    s.applyTheme();
                    s.dialog.pack();
                    Container cp = s.dialog.getContentPane();
                    Previews.png(cp, new File(dir, dark ? "settings-dark.png" : "settings-light.png"));
                    s.fit(480); // a short screen: the General tab scrolls
                    Previews.png(cp, new File(dir, dark ? "settings-short-dark.png" : "settings-short-light.png"));
                    s.dialog.pack();
                    Previews.layoutAll(cp);
                    s.showPage(COOKIES);
                    s.host.cookieRows(s::showCookieRows);
                    Previews.png(cp, new File(dir, dark ? "settings-cookies-dark.png" : "settings-cookies-light.png"));
                    s.showPage(QUALITY);
                    Previews.png(cp, new File(dir, dark ? "settings-quality-dark.png" : "settings-quality-light.png"));
                    s.dialog.dispose();
                }
            } catch (Exception e) {
                throw new RuntimeException(e);
            }
        });
        System.exit(0);
    }
}
