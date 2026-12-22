/** How links get in: typed or pasted into the window, or seen on the clipboard and left for the user to decide. */
interface IntakeHost {

    /** Downloads every link in text (like the clipboard, re-downloads allowed); runs onNothingFound on the EDT. */
    void submit(String text, Runnable onNothingFound);

    /** Links the clipboard watcher did not download, or null. */
    JobView.Notice notice();

    /** Downloads the links of the notice and clears it. */
    void acceptNotice();

    void dismissNotice();

    /** Copies text without the clipboard watcher treating it as a new link to download. */
    void copyToClipboardSilently(String text);
}
