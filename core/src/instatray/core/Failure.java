package instatray.core;

import java.util.List;

/** Why a download that ended without files failed, from the tool's output, and whether retrying could help. */
final class Failure {

    private Failure() {
    }

    /**
     * @param exit the tool's exit code
     * @param tail the last output line
     * @param all  the output (the last lines of it)
     */
    static Fetch.Result classify(Site site, int exit, String tail, String all, String title) {
        boolean gallery = site.engine() == Engine.GALLERY_DL;
        String reason;
        if (anyIn(all, "No space left on device", "Errno 28", "not enough space on the disk")) {
            reason = Fetch.DISK_FULL; // first: the failing path may name "cookies", which reads as a login problem
        } else if (gallery && exit == 0) {
            reason = Fetch.NO_VIDEO_IN_POST;
        } else if (site == Site.PIXIV && anyIn(all, "refresh-token", "401", "Unauthorized", "OAuth")) {
            reason = Fetch.PIXIV_LOGIN;
        } else if (gallery && anyIn(all, "403", "401", "login", "Forbidden", "cookies")) {
            reason = Fetch.LOGIN_NEEDED;
        } else if (all.contains("anti-bot challenge")) {
            reason = Fetch.ANTI_BOT; // retrying never helps
        } else if (all.contains("challenge solving failed")
                && anyIn(all, "Requested format is not available", "Only images are available")) {
            // YouTube without yt-dlp's challenge solver (yt-dlp-ejs) or a JS runtime: only storyboards are offered
            reason = Fetch.JS_SOLVER;
        } else if (site == Site.EMBED && anyIn(all, "HTTP Error 403", "Forbidden")) {
            reason = Fetch.PAGE_ONLY; // the server refuses anything but its own player: no workaround
        } else if (site == Site.EMBED && (tail.contains("Unsupported URL") || all.contains("404"))) {
            reason = Fetch.NO_VIDEO_ON_PAGE;
        } else if (anyIn(all, "404", "NotFound", "not found") || anyIn(all, GONE)) {
            reason = Fetch.NOT_FOUND;
        } else if (exit == 0 || tail.contains("is_live")) {
            reason = Fetch.LIVE;
        } else if (anyIn(tail, "There is no video", "No video could be found")) {
            reason = Fetch.NO_VIDEO;
        } else if (onlyPhotos(all)) {
            reason = Fetch.NO_VIDEO_IN_POST;
        } else if (anyIn(tail, "login", "cookies", "Sign in") && !tail.contains("rate-limit")) {
            reason = Fetch.LOGIN_NEEDED;
        } else { // network, rate limits, server errors: worth retrying
            String said = tail.startsWith(ERROR) ? tail.substring(ERROR.length()) : tail;
            return new Fetch.Result(Fetch.Outcome.FAILED, said, List.of(), title);
        }
        return new Fetch.Result(Fetch.Outcome.FAILED_PERMANENT, reason, List.of(), title);
    }

    /** How yt-dlp starts an error line. */
    private static final String ERROR = "ERROR: ";

    /**
     * What a site says of a video that isn't there (never was, or taken down): asking again gets the same answer.
     * YouTube's sentences; "unavailable" alone would also take "Service Unavailable" and blocks that do pass.
     */
    private static final String[] GONE = {"This video is unavailable", "This video has been removed",
            "This video is no longer available"};

    private static boolean anyIn(String text, String... words) {
        for (String w : words) {
            if (text.contains(w)) return true;
        }
        return false;
    }

    /**
     * Every error says the item has no video: a post of photos only. A carousel's items fail one by one and its last
     * line is the playlist's end, so the last line alone looked like a failure worth retrying.
     */
    private static boolean onlyPhotos(String all) {
        List<String> errors = all.lines().filter(l -> l.startsWith(ERROR)).toList();
        return !errors.isEmpty() && errors.stream().allMatch(l -> l.contains("No video formats found"));
    }
}
