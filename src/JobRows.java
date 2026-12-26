import instatray.core.Site;
import java.awt.*;
import java.awt.event.MouseAdapter;
import java.awt.event.MouseEvent;
import java.awt.geom.RoundRectangle2D;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import javax.swing.*;

/**
 * The list of downloads: one painted row per job, its buttons in a fixed column (JobView.buttonBounds).
 * Selection follows Job objects, not row indexes, across reloads.
 */
final class JobRows {
    /** What a click on a row asks of the window. */
    interface Clicks {
        void run(JobView.Action action, Job job);

        void showMenu(Job job, MouseEvent e);
    }

    static final int ROW_H = 54;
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
            g.setFont(Fonts.BASE);
            g.setColor(Theme.current().secondary());
            String text = searching ? Lang.t("Nada coincide con la búsqueda.") : JobView.emptyText(filter);
            FontMetrics fm = g.getFontMetrics();
            Rectangle view = getVisibleRect();
            g.drawString(text, view.x + (view.width - fm.stringWidth(text)) / 2, view.y + view.height / 2);
            g.dispose();
        }
    };

    /** The search box has text: an empty list says nothing matched, not that there is nothing. */
    boolean searching;

    /** The rows the list shows, in its order. */
    List<Job> shown() {
        List<Job> out = new java.util.ArrayList<>();
        for (int i = 0; i < model.size(); i++) out.add(model.get(i));
        return out;
    }

    /** shown: what the back's filter kept of ordered, in its order. */
    void reload(List<Job> ordered, List<Job> shown, JobView.Filter f) {
        all = ordered;
        filter = f;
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
            h = 31 * h + java.util.Objects.hash(j.status, j.percent, j.speed, j.eta, j.title, j.message, j.bytes, j.missing, j.published,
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

    /** Makes the list show the rows and answer the mouse. Without it (tests) the list is only a model. */
    void attach(Clicks clicks) {
        list.setCellRenderer(new RowRenderer());
        list.setFixedCellHeight(ROW_H);
        RowMouse mouse = new RowMouse(clicks);
        list.addMouseListener(mouse);
        list.addMouseMotionListener(mouse);
    }

    private final class RowMouse extends MouseAdapter {
        private final Clicks clicks;

        RowMouse(Clicks clicks) {
            this.clicks = clicks;
        }

        @Override
        public void mouseMoved(MouseEvent e) {
            int[] hit = hit(e);
            RowRenderer r = (RowRenderer) list.getCellRenderer();
            int row = hit == null ? -1 : hit[0], button = hit == null ? -1 : hit[1];
            if (row != r.hoverRow || button != r.hoverButton) {
                r.hoverRow = row;
                r.hoverButton = button;
                list.setCursor(button >= 0 ? Cursor.getPredefinedCursor(Cursor.HAND_CURSOR) : Cursor.getDefaultCursor());
                // the icon-only columns: the tooltip names the action
                list.setToolTipText(button == 2 ? JobView.dismiss(model.get(row)).text()
                        : button == 3 ? JobView.Action.ACTIONS.text() : null);
                list.repaint();
            }
        }

        @Override
        public void mouseExited(MouseEvent e) {
            RowRenderer r = (RowRenderer) list.getCellRenderer();
            r.hoverRow = r.hoverButton = -1;
            list.repaint();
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
            Job j = model.get(hit[0]);
            JobView.Action a = switch (hit[1]) {
                case 0 -> JobView.primary(j);
                case 1 -> JobView.secondary(j);
                case 2 -> JobView.dismiss(j);
                default -> JobView.Action.ACTIONS;
            };
            if (a != null) clicks.run(a, j);
        }

        @Override
        public void mouseClicked(MouseEvent e) {
            if (e.getClickCount() != 2 || !SwingUtilities.isLeftMouseButton(e)) return;
            int[] hit = hit(e);
            if (hit == null || hit[1] >= 0) return; // a button handles its own click
            Job j = model.get(hit[0]);
            if (JobView.primary(j) != null) clicks.run(JobView.primary(j), j);
        }

        private void popup(MouseEvent e) {
            int[] hit = hit(e);
            if (hit == null) return;
            Job j = model.get(hit[0]);
            if (!list.isSelectedIndex(hit[0])) list.setSelectedIndex(hit[0]);
            clicks.showMenu(j, e);
        }

        /** {row, button} with button -1 = none, 0 primary, 1 secondary, 2 trash; null outside any row. */
        private int[] hit(MouseEvent e) {
            int row = list.locationToIndex(e.getPoint());
            if (row < 0) return null;
            Rectangle cell = list.getCellBounds(row, row);
            if (cell == null || !cell.contains(e.getPoint())) return null;
            Job j = model.get(row);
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
            g.setFont(Fonts.BOLD);
            g.setColor(p.text());
            JobView.Bar barMode = JobView.barMode(job);
            boolean bar = barMode != JobView.Bar.NONE;
            int titleY = bar ? 19 : 23;
            g.drawString(PillButton.ellipsize(JobView.title(job), g.getFontMetrics(), textW), textX, titleY);
            g.setFont(Fonts.SMALL);
            g.setColor(switch (JobView.tone(job)) {
                case OK -> p.ok();
                case BAD -> p.bad();
                case MUTED, NORMAL -> p.secondary();
            });
            g.drawString(PillButton.ellipsize(JobView.subtitle(job, queuePosition(job), System.currentTimeMillis(), toolsBusy),
                    g.getFontMetrics(), textW), textX, titleY + 17);
            if (bar) {
                Rectangle track = new Rectangle(textX, titleY + 23, textW, 8);
                long now = System.currentTimeMillis();
                if (barMode == JobView.Bar.DETERMINATE) Glass.progress(g, track, job.percent / 100.0, now, Theme.isDark());
                else Glass.indeterminate(g, track, now, Theme.isDark());
            }

            JobView.Action a1 = JobView.primary(job), a2 = JobView.secondary(job);
            if (a1 != null) PillButton.paintButton(g, b[0], a1.label, Glyph.of(a1), true, hoverRow == index && hoverButton == 0, p);
            if (a2 != null) PillButton.paintButton(g, b[1], a2.label, Glyph.of(a2), false, hoverRow == index && hoverButton == 1, p);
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
}
