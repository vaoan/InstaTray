import instatray.core.Link;
import instatray.core.Links;
import java.awt.Rectangle;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.Date;
import java.util.List;

/**
 * What the downloads window shows for a job: which filter it belongs to, its buttons, its grey status line.
 * Pure functions with no Swing state, so they are testable headless.
 */
final class JobView {

    private JobView() {
    }

    enum Filter {
        ALL(Lang.key("Todas")), DOWNLOADING(Lang.key("Descargando")), QUEUED(Lang.key("En cola")), DONE(Lang.key("Listas")),
        FAILED(Lang.key("Fallidas"));

        final String label; // Spanish key

        Filter(String label) {
            this.label = label;
        }

        String text() {
            return Lang.t(label);
        }
    }

    enum Action {
        CANCEL(Lang.key("Cancelar")), TOP(Lang.key("Poner primero")), REMOVE(Lang.key("Quitar")), PLAY(Lang.key("Ver")),
        REVEAL(Platform.revealLabel(Platform.WINDOWS)), OPEN_PAGE(Lang.key("Abrir página")), RETRY(Lang.key("Reintentar")),
        DELETE(Lang.key("Borrar de la lista")), DELETE_FILE(Lang.key("Borrar archivo")), ACTIONS(Lang.key("Acciones"));

        final String label; // Spanish key: paintButton translates it

        Action(String label) {
            this.label = label;
        }

        String text() {
            return Lang.t(label);
        }
    }

    /** Job.message of a download that finished without new data: its files were already in the folder. */
    static final String ALREADY_THERE = Lang.key("Ya estaba en la carpeta");

    /** Links the clipboard watcher saw but did not download; one line in the window with a button to get them. */
    record Notice(Kind kind, List<Link> links) {
        enum Kind { ALREADY_DONE, COPIED_BEFORE }

        String text() {
            Link l = links.get(0);
            String id = Links.shortKey(l.key());
            if (kind == Kind.ALREADY_DONE) {
                return links.size() > 1 ? Lang.f("%d enlaces ya descargados", links.size()) : Lang.f("Ya descargado: %s %s", SiteNames.label(l), id);
            }
            return links.size() > 1 ? Lang.f("%d enlaces copiados antes de abrir InstaTray", links.size())
                    : Lang.f("Copiado antes de abrir InstaTray: %s %s", SiteNames.label(l), id);
        }

        String action() {
            return kind == Kind.ALREADY_DONE ? Lang.t("Bajar de nuevo") : Lang.t("Descargar");
        }

        /** The banner's bold line. */
        String headline() {
            if (kind == Kind.ALREADY_DONE) {
                return links.size() > 1 ? Lang.f("%d enlaces ya descargados", links.size()) : Lang.t("Ya lo habías descargado");
            }
            return links.size() > 1 ? Lang.f("%d enlaces copiados antes de abrir InstaTray", links.size())
                    : Lang.t("Copiado antes de abrir InstaTray");
        }

        /**
         * The banner's grey line: "Site · title" when the earlier download's title is known (titleOf: key → title or
         * null), else "Site · id"; with several links, their sites.
         */
        String detail(java.util.function.Function<String, String> titleOf) {
            if (links.size() > 1) {
                java.util.LinkedHashSet<String> sites = new java.util.LinkedHashSet<>();
                for (Link l : links) sites.add(SiteNames.label(l));
                return String.join(", ", sites);
            }
            Link l = links.get(0);
            String title = titleOf.apply(l.key());
            return SiteNames.label(l) + " · " + (title == null || title.isBlank() ? Links.shortKey(l.key()) : title);
        }
    }

    enum Tone { NORMAL, OK, BAD, MUTED }

    enum Bar { NONE, DETERMINATE, INDETERMINATE }

    enum FooterAction { PAUSE, CANCEL_ALL, RETRY_ALL, DELETE_ALL_FAILED, REMOVE_ALL_DONE, DETAILS }

    static boolean matches(Filter f, Job j) {
        return switch (f) {
            case ALL -> true;
            case DOWNLOADING -> j.status == Job.Status.DOWNLOADING;
            case QUEUED -> j.status == Job.Status.QUEUED;
            case DONE -> j.status == Job.Status.DONE;
            case FAILED -> j.status == Job.Status.FAILED || j.status == Job.Status.CANCELLED;
        };
    }

    /** The blue button, or null for an empty slot. */
    static Action primary(Job j) {
        return switch (j.status) {
            case DOWNLOADING -> null;
            case QUEUED -> Action.TOP;
            case DONE -> j.files.isEmpty() || j.missing ? Action.OPEN_PAGE : Action.PLAY;
            case FAILED, CANCELLED -> Action.OPEN_PAGE;
        };
    }

    /** The plain button; every row has one, so the columns read as a complete grid. */
    static Action secondary(Job j) {
        return switch (j.status) {
            case DOWNLOADING, QUEUED -> Action.OPEN_PAGE;
            case DONE -> j.files.isEmpty() || j.missing ? Action.RETRY : Action.REVEAL; // gone: like a failure
            case FAILED, CANCELLED -> Action.RETRY;
        };
    }

    /**
     * The icon-only last column, on every row: ✕ takes a job out of the queue; 🗑 on a finished one deletes its file
     * first (the row stays, as "gone"), and once there is no file takes it off the list (user asked: one button,
     * two steps, each confirmed).
     */
    static Action dismiss(Job j) {
        return switch (j.status) {
            case DOWNLOADING -> Action.CANCEL;
            case QUEUED -> Action.REMOVE;
            case DONE, FAILED, CANCELLED -> canDeleteFile(j) ? Action.DELETE_FILE : Action.DELETE;
        };
    }

    /** "Borrar archivo" (Acciones, context menu): a finished download whose file is still there. */
    static boolean canDeleteFile(Job j) {
        return j.status == Job.Status.DONE && !j.files.isEmpty() && !j.missing;
    }

    /** Rows the Delete key may take out of the list: everything but the download in progress. */
    static boolean removableByKey(Job j) {
        return j.status != Job.Status.DOWNLOADING;
    }

    static String title(Job j) {
        return j.title.isBlank() ? j.link.url() : j.title;
    }

    /** queuePosition: 1-based place among waiting jobs (only used for QUEUED). */
    static String subtitle(Job j, int queuePosition, long nowMs) {
        return subtitle(j, queuePosition, nowMs, false);
    }

    /** toolsBusy: the queue is on hold while the download tools are being installed or replaced. */
    static String subtitle(Job j, int queuePosition, long nowMs, boolean toolsBusy) {
        String site = SiteNames.label(j.link);
        return switch (j.status) {
            case DOWNLOADING -> {
                StringBuilder sb = new StringBuilder(site);
                sb.append(" · ").append(j.percent >= 0 ? j.percent + (Lang.isEnglish() ? "%" : " %") : Lang.t("preparando…"));
                if (!j.speed.isBlank()) sb.append(" · ").append(j.speed);
                if (!j.eta.isBlank()) sb.append(" · ").append(Lang.f("quedan %s", j.eta));
                yield sb.toString();
            }
            case QUEUED -> j.notBefore > nowMs
                    ? site + " · " + Lang.f("reintento en %d s", Math.max(1, (j.notBefore - nowMs) / 1000))
                    : toolsBusy ? site + " · " + Lang.t("actualizando herramientas…")
                    : site + " · " + Lang.f("en cola (%s)", Lang.ordinal(queuePosition));
            case DONE -> j.missing ? "✕ " + Lang.t("El video ya no está en la carpeta") + " · " + ago(j.createdAt, nowMs)
                    : "✓ " + (ALREADY_THERE.equals(j.message) ? Lang.t(ALREADY_THERE) : Lang.t("Listo")) + " · " + ago(j.createdAt, nowMs)
                    + (j.bytes >= 0 ? " · " + Format.bytes(j.bytes) : "")
                    + postedBy(j);
            // the reason was saved in the language of the moment; t() converts it if it is a whole table entry
            case FAILED -> "✕ " + (j.message.isBlank() ? Lang.t("Falló") : Lang.t(j.message));
            case CANCELLED -> Lang.t("Cancelado");
        };
    }

    /** " · publicado 20/12/2026 por horse dentist", " · por …", " · publicado …" or "". */
    static String postedBy(Job j) {
        if (j.hasPublished() && j.hasAuthor()) return " · " + Lang.f("publicado %s por %s", publishedDate(j.published), j.author);
        if (j.hasPublished()) return " · " + Lang.f("publicado %s", publishedDate(j.published));
        if (j.hasAuthor()) return " · " + Lang.f("por %s", j.author);
        return "";
    }

    /** "20261220" -> "20/12/2026" (English: "Dec 20, 2026"); anything else as it is. */
    static String publishedDate(String yyyymmdd) {
        try {
            java.time.LocalDate d = java.time.LocalDate.parse(yyyymmdd, java.time.format.DateTimeFormatter.BASIC_ISO_DATE);
            return Lang.isEnglish() ? d.format(java.time.format.DateTimeFormatter.ofPattern("MMM d, yyyy", java.util.Locale.ENGLISH))
                    : d.format(java.time.format.DateTimeFormatter.ofPattern("dd/MM/yyyy"));
        } catch (RuntimeException e) {
            return yyyymmdd;
        }
    }

    private static String ago(long then, long now) {
        long min = (now - then) / 60_000;
        if (min < 1) return Lang.t("ahora");
        if (min < 60) return Lang.f("hace %d min", min);
        if (min < 24 * 60) return Lang.f("hace %d h", min / 60);
        if (min < 48 * 60) return Lang.t("ayer");
        if (Lang.isEnglish()) return new SimpleDateFormat("MMM d", java.util.Locale.ENGLISH).format(new Date(then));
        return new SimpleDateFormat("dd/MM").format(new Date(then));
    }

    /** Downloading rows always show a bar; before yt-dlp reports a percentage it sweeps back and forth. */
    static Bar barMode(Job j) {
        if (j.status != Job.Status.DOWNLOADING) return Bar.NONE;
        return j.percent >= 0 ? Bar.DETERMINATE : Bar.INDETERMINATE;
    }

    static Tone tone(Job j) {
        return switch (j.status) {
            case DONE -> j.missing ? Tone.BAD : Tone.OK;
            case FAILED -> Tone.BAD;
            case CANCELLED -> Tone.MUTED;
            default -> Tone.NORMAL;
        };
    }

    static List<FooterAction> footer(Filter f) {
        return switch (f) {
            case ALL -> List.of(FooterAction.PAUSE, FooterAction.DETAILS);
            case DOWNLOADING, QUEUED -> List.of(FooterAction.PAUSE, FooterAction.CANCEL_ALL, FooterAction.DETAILS);
            case FAILED -> List.of(FooterAction.RETRY_ALL, FooterAction.DELETE_ALL_FAILED, FooterAction.DETAILS);
            case DONE -> List.of(FooterAction.REMOVE_ALL_DONE, FooterAction.DETAILS);
        };
    }

    static String footerLabel(FooterAction a, boolean paused, boolean detailsOpen) {
        return switch (a) {
            case PAUSE -> paused ? "▶ " + Lang.t("Reanudar") : "⏸ " + Lang.t("Pausar");
            case CANCEL_ALL -> "✕ " + Lang.t("Cancelar todas");
            case RETRY_ALL -> "↻ " + Lang.t("Reintentar todas");
            case DELETE_ALL_FAILED -> "🗑 " + Lang.t("Borrar todas");
            case REMOVE_ALL_DONE -> "🗑 " + Lang.t("Quitar todas de la lista");
            case DETAILS -> Lang.t("Detalles") + (detailsOpen ? " ▾" : " ▸");
        };
    }

    static String emptyText(Filter f) {
        return switch (f) {
            case ALL -> Lang.t("Copia el enlace de un video y aparecerá aquí.");
            case DOWNLOADING -> Lang.t("No se está descargando nada.");
            case QUEUED -> Lang.t("No hay nada en cola.");
            case DONE -> Lang.t("Todavía no hay descargas listas.");
            case FAILED -> Lang.t("No hay descargas fallidas.");
        };
    }

    /** What is downloading and waiting (in queue order), then finished jobs, newest first. */
    static List<Job> ordered(List<Job> queue, List<Job> finished) {
        List<Job> list = new ArrayList<>(queue);
        finished.stream().sorted(Comparator.comparingLong((Job j) -> j.createdAt).reversed()).forEach(list::add);
        return list;
    }

    static final int RIGHT_INSET = 14, BUTTON_W = 150, BUTTON_H = 24, GAP = 6, TRASH_W = 26;

    /**
     * [primary, secondary, trash, actions] in a row of this size: the same column for every row. Left to right: ⋯
     * (Acciones, every row), icon, blue, plain, so the two wide buttons end flush with the window edge like the
     * toolbar's (user asked for it).
     */
    static Rectangle[] buttonBounds(int rowWidth, int rowHeight) {
        int y = (rowHeight - BUTTON_H) / 2;
        int secondX = rowWidth - RIGHT_INSET - BUTTON_W;
        int firstX = secondX - GAP - BUTTON_W;
        int trashX = firstX - GAP - TRASH_W;
        int actionsX = trashX - GAP - TRASH_W;
        return new Rectangle[]{
                new Rectangle(firstX, y, BUTTON_W, BUTTON_H),
                new Rectangle(secondX, y, BUTTON_W, BUTTON_H),
                new Rectangle(trashX, y, TRASH_W, BUTTON_H),
                new Rectangle(actionsX, y, TRASH_W, BUTTON_H)};
    }
}
