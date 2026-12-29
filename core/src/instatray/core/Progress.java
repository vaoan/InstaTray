package instatray.core;

import java.util.Locale;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Reading the tools' progress lines. yt-dlp prints {@link #PREFIX} lines through the progress template that
 * {@link Fetch#command} gives it ("PROG downloaded total speed eta"); gallery-dl in terminal mode prints
 * " 45%  1.20MB 300.00kB/s". One instance follows one yt-dlp run (it needs the earlier lines to weigh video and
 * audio parts).
 */
public final class Progress {

    /** yt-dlp progress-template lines: "PROG downloaded_bytes total_bytes speed eta". */
    public static final String PREFIX = "PROG ";
    /** yt-dlp's line for each file it starts writing: "[download] Destination: /path". */
    static final String DESTINATION = "[download] Destination:";
    /** Shares of the bar for the two files of a "video+audio" format: the video is by far the larger one. */
    private static final double VIDEO_SHARE = 0.9, AUDIO_SHARE = 0.1;
    /** Bytes in a kibibyte and a mebibyte (what "KB/s" and "MB/s" count). */
    private static final double KIB = 1024, MIB = KIB * KIB;
    private static final Pattern WHITE_SPACE = Pattern.compile("\\s+");

    /** One reading: fraction 0..1 or -1 while unknown; speed and eta formatted for people, "" when unknown. */
    public record Update(double fraction, String speed, String eta) {}

    /** gallery-dl terminal-mode progress: " 45%  1.20MB 300.00kB/s". */
    private static final Pattern GALLERY_DL_PERCENT =
            Pattern.compile("^\\s*(\\d{1,3})%\\s+\\S+\\s+([\\d.]+[kMG]?B/s)?");
    private static final Pattern FORMATS = Pattern.compile("Downloading \\d+ format\\(s\\): (\\S+)");

    private int parts = 1;
    private int part = -1;
    /** Highest fraction of the current file: with fragments downloaded in parallel the readings arrive out of order. */
    private double best = -1;

    /**
     * Turns yt-dlp's per-file byte progress into one overall fraction. A "video+audio" format downloads two files
     * back to back ({@link #onLine} counts them); the video gets 90% of the bar since it is by far the larger one.
     * Returns -1 while the size is unknown ("NA").
     */
    public double update(String data) {
        return fraction(fields(data));
    }

    /** {@link #update} for a line already split into its fields. */
    private double fraction(String[] f) {
        if (f.length < 2) return -1;
        try {
            double done = Double.parseDouble(f[0]);
            double total = Double.parseDouble(f[1]);
            if (total <= 0) return -1;
            double frac = Math.min(1, done / total);
            int idx = Math.max(0, part);
            double overall = parts == 2 ? (idx == 0 ? frac * VIDEO_SHARE : VIDEO_SHARE + frac * AUDIO_SHARE) : frac;
            best = Math.max(best, overall); // never backwards (concurrent fragments report out of order)
            return best;
        } catch (NumberFormatException e) {
            return -1; // "NA" while the size is unknown
        }
    }

    /** Every other yt-dlp output line: notices how many parts the format has and when the next one starts. */
    public void onLine(String line) {
        Matcher m = FORMATS.matcher(line);
        if (m.find()) parts = m.group(1).contains("+") ? 2 : 1;
        if (line.startsWith(DESTINATION)) {
            part++;
            if (parts == 1) best = -1; // the next item of a list starts from zero; a video's audio part continues
        }
    }

    /** A yt-dlp {@link #PREFIX} line (with the prefix), or null if it isn't one. */
    public Update ytDlp(String line) {
        if (!line.startsWith(PREFIX)) return null;
        String[] pf = fields(line.substring(PREFIX.length()));
        String speed = pf.length > 2 && !pf[2].equals("NA") ? formatSpeed(parseOr(pf[2], 0)) : "";
        String eta = pf.length > 3 && !pf[3].equals("NA") ? formatEta((long) parseOr(pf[3], 0)) : "";
        return new Update(fraction(pf), speed, eta);
    }

    /** A gallery-dl progress line, or null if it isn't one. The percentage stays below 100 until the file is saved. */
    public static Update galleryDl(String line) {
        Matcher gp = GALLERY_DL_PERCENT.matcher(line);
        if (!gp.find()) return null;
        String speed = gp.group(2) != null ? gp.group(2).replace("kB/s", " KB/s").replace("MB/s", " MB/s") : "";
        int pct = Math.min(99, Integer.parseInt(gp.group(1)));
        return new Update(pct / 100.0, speed, "");
    }

    /** Whole percent for a fraction, never 100 before the download ends; -1 for an unknown fraction. */
    public static int percent(double fraction) {
        return fraction < 0 ? -1 : (int) Math.min(99, Math.round(fraction * 100));
    }

    public static String formatSpeed(double bytesPerSec) {
        if (bytesPerSec >= MIB) return String.format(Locale.ROOT, "%.1f MB/s", bytesPerSec / MIB);
        if (bytesPerSec >= KIB) return String.format(Locale.ROOT, "%.0f KB/s", bytesPerSec / KIB);
        return String.format(Locale.ROOT, "%.0f B/s", bytesPerSec);
    }

    public static String formatEta(long seconds) {
        long h = seconds / 3600, m = seconds % 3600 / 60, sec = seconds % 60;
        return h > 0 ? String.format(Locale.ROOT, "%d:%02d:%02d", h, m, sec)
                : String.format(Locale.ROOT, "%d:%02d", m, sec);
    }

    /** "downloaded total speed eta" split into its fields. */
    private static String[] fields(String data) {
        return WHITE_SPACE.split(data.trim());
    }

    private static double parseOr(String s, double fallback) {
        try {
            return Double.parseDouble(s);
        } catch (NumberFormatException e) {
            return fallback;
        }
    }
}
