package instatray.core;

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
        if (all.contains("No space left on device") || all.contains("Errno 28")
                || all.contains("not enough space on the disk")) {
            reason = Fetch.DISK_FULL; // first: the failing path may name "cookies", which reads as a login problem
        } else if (gallery && exit == 0) {
            reason = Fetch.NO_VIDEO_IN_POST;
        } else if (site == Site.PIXIV && (all.contains("refresh-token") || all.contains("401")
                || all.contains("Unauthorized") || all.contains("OAuth"))) {
            reason = Fetch.PIXIV_LOGIN;
        } else if (gallery && (all.contains("403") || all.contains("401") || all.contains("login")
                || all.contains("Forbidden") || all.contains("cookies"))) {
            reason = Fetch.LOGIN_NEEDED;
        } else if (all.contains("anti-bot challenge")) {
            reason = Fetch.ANTI_BOT; // retrying never helps
        } else if (all.contains("challenge solving failed")
                && (all.contains("Requested format is not available") || all.contains("Only images are available"))) {
            // YouTube without yt-dlp's challenge solver (yt-dlp-ejs) or a JS runtime: only storyboards are offered
            reason = Fetch.JS_SOLVER;
        } else if (site == Site.EMBED && (all.contains("HTTP Error 403") || all.contains("Forbidden"))) {
            reason = Fetch.PAGE_ONLY; // the server refuses anything but its own player: no workaround
        } else if (site == Site.EMBED && (tail.contains("Unsupported URL") || all.contains("404"))) {
            reason = Fetch.NO_VIDEO_ON_PAGE;
        } else if (all.contains("404") || all.contains("NotFound") || all.contains("not found")) {
            reason = Fetch.NOT_FOUND;
        } else if (exit == 0 || tail.contains("is_live")) {
            reason = Fetch.LIVE;
        } else if (tail.contains("There is no video") || tail.contains("No video could be found")) {
            reason = Fetch.NO_VIDEO;
        } else if (onlyPhotos(all)) {
            reason = Fetch.NO_VIDEO_IN_POST;
        } else if ((tail.contains("login") || tail.contains("cookies") || tail.contains("Sign in"))
                && !tail.contains("rate-limit")) {
            reason = Fetch.LOGIN_NEEDED;
        } else { // network, rate limits, server errors: worth retrying
            return new Fetch.Result(Fetch.Outcome.FAILED,
                    tail.startsWith("ERROR: ") ? tail.substring("ERROR: ".length()) : tail, java.util.List.of(), title);
        }
        return new Fetch.Result(Fetch.Outcome.FAILED_PERMANENT, reason, java.util.List.of(), title);
    }

    /**
     * Every error says the item has no video: a post of photos only. A carousel's items fail one by one and its last
     * line is the playlist's end, so the last line alone looked like a failure worth retrying.
     */
    private static boolean onlyPhotos(String all) {
        java.util.List<String> errors = all.lines().filter(l -> l.startsWith("ERROR: ")).toList();
        return !errors.isEmpty() && errors.stream().allMatch(l -> l.contains("No video formats found"));
    }
}
