package instatray.core;

/**
 * The highest video resolution to download (yt-dlp sites; gallery-dl always takes the original file). A cap, not a
 * demand: the best format that fits is taken, and when none fits the download still happens at what there is.
 */
public enum Quality {
    BEST(0), P2160(2160), P1440(1440), P1080(1080), P720(720), P480(480), P360(360);

    private final int height;

    Quality(int height) {
        this.height = height;
    }

    /** Maximum height in pixels; 0 for BEST (no cap). */
    public int height() {
        return height;
    }

    /** "Best" or "720p", "2160p"… */
    public String label() {
        return height == 0 ? "Best" : height + "p";
    }

    /** yt-dlp's -f: video+audio within the cap first, then a single file within it, then anything. */
    public String ytDlpFormat() {
        if (height == 0) return "bv*+ba/b";
        String cap = "[height<=" + height + "]";
        return "bv*" + cap + "+ba/b" + cap + "/bv*+ba/b";
    }

    /** The enum name as saved (e.g. "P720"); anything unknown or null is BEST. */
    public static Quality parse(String name) {
        if (name != null) {
            for (Quality q : values()) if (q.name().equals(name)) return q;
        }
        return BEST;
    }
}
