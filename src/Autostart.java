/**
 * Ajustes → Inicio → "Abrir al iniciar sesión", as the window shows it. Reading and changing the login entry is the
 * back's (back/app/src/autostart.rs); the window gets this answer through the channel (PROTOCOL.md).
 */
final class Autostart {
    private Autostart() {
    }

    /** OTHER: the system opens InstaTray, but another copy (or also another copy). */
    enum State { OFF, ON, OTHER, UNAVAILABLE }

    /** other: the copy opened instead of this one (OTHER only), as a path to show. */
    record Status(State state, String other) {
    }
}
