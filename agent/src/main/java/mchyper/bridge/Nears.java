// Searches for entities in a box: what the class beside the game's entity sections (src/game/.../HyperNear) needs from the drop-in.
package mchyper.bridge;

public final class Nears {
    private Nears() {}

    public static final Around.Part PART = new Around.Part("entity-tick.nearby-search"), FLEE = new Around.Part("entity-tick.flee-search");

    /** Told by the patched game of every change of what a search reads. */
    public interface Watch {
        void box(Object entity);
        void made(long key, Object section);
        void added(Object section, Object entity);
        void removed(Object section, Object entity);
        void status(Object section);
        void gone(long section);
    }

    /** {@code near} is what the entity has a row in, or null. */
    public static void box(Object near, Object entity) { if (near != null) ((Watch) near).box(entity); }

    public static void made(Object near, Object section, long key) { if (near != null) ((Watch) near).made(key, section); }

    public static void added(Object seat, Object section, Object entity) { if (seat != null) ((Watch) seat).added(section, entity); }

    public static boolean removed(boolean was, Object seat, Object section, Object entity) { if (was && seat != null) ((Watch) seat).removed(section, entity); return was; }

    public static void status(Object seat, Object section) { if (seat != null) ((Watch) seat).status(section); }

    public static void gone(Object near, long section) { if (near != null) ((Watch) near).gone(section); }
}
