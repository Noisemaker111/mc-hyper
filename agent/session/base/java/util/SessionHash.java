// Identity hashes that repeat from launch to launch. Java's own come from a per-thread random number, and mods walk maps ordered by them.
package java.util;

import java.util.concurrent.atomic.AtomicInteger;

public final class SessionHash {
    /** Every game, mod and library class that would inherit Object's hash implements this (SessionAgent adds it). */
    public interface Counted { int session$hash(); }

    private static final class Counts {
        static final ClassValue<AtomicInteger> OF = new ClassValue<>() {
            @Override protected AtomicInteger computeValue(Class<?> c) { return new AtomicInteger(); }
        };
    }

    /** A registry key is its two names, whichever mod's thread made it first. */
    public static int text(int known, Object o) { return known != 0 ? known : o.toString().hashCode(); }

    /** The n-th hashed object of its class. */
    public static int count(int known, Object o) {
        if (known != 0) return known;
        int h = (o.getClass().getName().hashCode() * 31 + Counts.OF.get(o.getClass()).incrementAndGet()) * 0x9E3779B9;
        h ^= h >>> 15;
        return h == 0 ? 1 : h;
    }

    /** Set once Java itself is up. Before that String.hashCode would initialise its helper class too early. */
    static boolean up;

    /** String.hashCode's value. */
    public static int name(String s) {
        if (up) return s.hashCode();
        int h = 0;
        for (int i = 0; i < s.length(); i++) h = 31 * h + s.charAt(i);
        return h;
    }

    public static int named(Enum<?> e) { return name(e.name()); }

    /** What System.identityHashCode is for the game and for IdentityHashMap. */
    public static int of(Object o) {
        if (o instanceof Counted c) return c.session$hash();
        if (o instanceof Class<?> || o instanceof Enum<?> || o instanceof String) return o.hashCode();
        return System.identityHashCode(o);
    }
}
