import instatray.core.Quality;
import java.nio.file.Path;
import java.util.function.Consumer;

/** What the Acciones window asks about one download's file. Both answers are worked out off the EDT. */
interface ActionsHost {

    /**
     * What the Acciones window shows of a download. file: its first file (null when it has none); exists: still at
     * that path; fileHeight: the file's video height (0 unknown); setting: the cap Ajustes gives its site now
     * (ownSetting: the site has its own, else the general one); plannedHeight: what a download today would get, -1
     * while still asking the site, 0 unknown; original: gallery-dl site (always the original file, no quality).
     */
    record Inspection(Path file, boolean exists, int fileHeight, Quality setting, boolean ownSetting,
                      int plannedHeight, boolean original) {
        /**
         * Downloading again would give another quality: compared with what the site offers today when known,
         * otherwise only a file above the cap counts (whether the site has more than the file is unknown).
         */
        boolean differs() {
            if (original || fileHeight <= 0) return false;
            if (plannedHeight > 0) return plannedHeight != fileHeight;
            return setting.height() > 0 && fileHeight > setting.height();
        }

        /** Both conditions for "Borrar y volver a bajar": the file is there and its quality differs. */
        boolean canRedownload() {
            return exists && differs();
        }
    }

    /**
     * Reads the download's file and qualities. onEdt runs twice: first with plannedHeight -1 (the file is known),
     * then with the site's answer.
     */
    void inspect(Job job, Consumer<Inspection> onEdt);

    /**
     * Saves the sound of the download's video next to it, with the quality it has (AudioExtract).
     * Nothing is overwritten: an audio file already there is the answer.
     */
    void extractAudio(Job job, Consumer<AudioExtract.Result> onEdt);
}
