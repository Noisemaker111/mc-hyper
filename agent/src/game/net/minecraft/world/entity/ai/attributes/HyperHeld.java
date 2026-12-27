// A creature's attribute by its name, found once. The game hashes the name, makes a lambda and compares names at every question, dozens a tick; an attribute once made stays
// the same object for as long as the creature is there, so it is kept beside the name it was asked by. The game's own map stays as it is.
package net.minecraft.world.entity.ai.attributes;

import mchyper.bridge.Held;
import net.minecraft.core.Holder;

public final class HyperHeld {
    private static final int SEATS = 32, EVERY = 1024;

    /** An answer. {@code of} is the map's own, or null when its kind of creature has no such attribute; with {@code size} not -1, the map held none while it had that many, and this is its kind's. */
    private static final class Seat {
        final Holder<?> name; final AttributeInstance of; final int size;
        Seat(Holder<?> name, AttributeInstance of, int size) { this.name = name; this.of = of; this.size = size; }
    }

    private final Seat[] seats = new Seat[SEATS];
    /** Every creature's questions together; two threads may lose one between them, which only moves the next check. */
    private static int asked;
    /** The first answers there are, are all compared. */
    private static int young = 64;

    private static int at(Holder<?> name) { return System.identityHashCode(name) & SEATS - 1; }

    /** Whether this answer is to be compared with the game's. */
    private static boolean check() {
        if (young > 0) { young--; Held.PART.count(); return true; }
        if (++asked % EVERY != 0) return false;
        Held.PART.count(EVERY);
        return true;
    }

    private static HyperHeld of(AttributeMap m) {
        HyperHeld k = (HyperHeld) m.mchyper$held;
        if (k == null) m.mchyper$held = k = new HyperHeld();
        return k;
    }

    /** Stands in for {@code getInstance}. */
    static AttributeInstance instance(AttributeMap m, Holder<?> name) {
        if (!Held.PART.on() || name == null) return m.mchyper$getInstance(name);
        HyperHeld k = of(m);
        Seat s = k.seats[at(name)];
        if (s == null || s.name != name || s.size != -1) {
            AttributeInstance is = m.mchyper$getInstance(name);
            k.seats[at(name)] = new Seat(name, is, -1);
            return is;
        }
        if (!check()) return s.of;
        AttributeInstance want = m.mchyper$getInstance(name);
        Held.PART.verified();
        if (want != s.of) Held.PART.mismatch("another " + name + " was kept");
        return want;
    }

    /** Stands in for {@code getValue}. */
    static double value(AttributeMap m, Holder<?> name) {
        if (!Held.PART.on() || name == null) return m.mchyper$getValue(name);
        HyperHeld k = of(m);
        Seat s = k.seats[at(name)];
        if (s == null || s.name != name || s.of == null || s.size != -1 && s.size != m.attributes.size()) {
            int size = m.attributes.size(); // read first: one that comes in between makes this seat stale, not wrong
            AttributeInstance is = m.attributes.get(name);
            boolean own = is != null;
            if (!own) is = m.supplier.mchyper$open$getAttributeInstance(name); // throws as the game does when there is none
            k.seats[at(name)] = new Seat(name, is, own ? -1 : size);
            return is.getValue();
        }
        if (!check()) return s.of.getValue();
        double want = m.mchyper$getValue(name), got = s.of.getValue();
        Held.PART.verified();
        if (Double.doubleToRawLongBits(want) != Double.doubleToRawLongBits(got)) Held.PART.mismatch(name + " is " + want + ", kept as " + got);
        return want;
    }
}
