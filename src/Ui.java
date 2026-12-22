/** How background work reaches the user: the tray's status line, icon, tooltip and notifications. */
interface Ui {
    /** The status line. es: Spanish key (pass it through Lang.key), formatted with args in the current language. */
    void status(String es, Object... args);

    /** Back to "nothing happening". */
    void statusIdle();

    /** A system notification, unless the user muted them. */
    void notify(String title, String text);

    /** The queue changed: icon, badge and tooltip anew. */
    void refresh();

    /** Speed or time left changed: the tooltip anew, at most about once a second. */
    void refreshTooltip();
}
