// The colour of the sky and the fog blends the biomes in a cube of 6x6x6 around the camera. The game looks all 216 up again for every blend, several blends a
// frame, though the cube only changes when the camera crosses four blocks or a chunk arrives. Here the cube is kept, and each part of it is looked at again on every use.
package mchyper.bridge;

import java.util.Arrays;

/**
 * The blend itself stays the game's (or Sodium's): only its question "what colour is it here?" is answered from the cube. Before a blend is answered, one question
 * for each chunk section the cube touches and one for each biome in it are really asked: the section and the biomes it holds must be the very ones the cube was
 * read from, or the cube is read again whole. So a biome's colour is asked once a blend, and a mod that changes it is seen. A question whose code was not proved
 * to depend on the biome alone never tells its biome ({@link #saw}), and is asked every time.
 */
public final class Skies {
    private Skies() {}

    public static final Around.Part PART = new Around.Part("client-frame.sky-colour");
    static { PART.needed = 2; }

    /** What {@link #turn} and {@link #probed} say when there is no answer yet: ask the game this very question, or first the one at {@link #x}, {@link #y}, {@link #z}. */
    public static final int ASK = -1, PROBE = -2;
    private static final int SIDE = 6, CELLS = SIDE * SIDE * SIDE, PARTS = 27, KINDS = 32;

    /** What one asker's last cube held. */
    private static final class Cube {
        final Class<?> asker;
        /** Read whole, and every section it touches named itself. */
        boolean ready;
        int x, y, z, kinds, probes;
        final byte[] kind = new byte[CELLS];
        final Object[] biome = new Object[KINDS], value = new Object[KINDS], section = new Object[PARTS], held = new Object[PARTS];
        final int[] number = new int[KINDS];
        /** The cells asked before a blend is answered. */
        final int[] probe = new int[PARTS + KINDS];
        Cube(Class<?> asker) { this.asker = asker; }
        int part(int cell) { return (((x + cell / 36 >> 2) - (x >> 2)) * 3 + (y + cell / 6 % 6 >> 2) - (y >> 2)) * 3 + (z + cell % 6 >> 2) - (z >> 2); }
    }

    private static volatile Thread owner;
    private static final Cube[] cubes = new Cube[8];
    private static int next;
    /** The cube of the blend under way, null when the game answers it alone. */
    private static Cube now;
    /** Every question left in this blend is answered from {@link #now}. */
    private static boolean quick;
    private static byte[] kind = new byte[CELLS];
    private static int asked, base, probing;
    private static boolean check;
    /** Biomes whose colour was asked in this blend, and sections met, as bits. */
    private static int known, met;
    /** A question is on its way to the game; the hooks below are silent otherwise. */
    private static boolean asking;
    private static Object gotBiome, gotSection, gotHeld;

    /** A blend starts. The first thread that ever blends is the one served. */
    public static void begin(Object asker) {
        Thread t = Thread.currentThread();
        if (owner == null) owner = t;
        if (t != owner) return;
        now = null;
        quick = asking = false;
        if (asker == null || !PART.on()) return;
        Class<?> c = asker.getClass();
        Cube of = null;
        for (Cube k : cubes) if (k != null && k.asker == c) { of = k; break; }
        if (of == null) cubes[next++ & 7] = of = new Cube(c);
        asked = known = met = 0;
        check = PART.sample();
        now = of;
    }

    /** Which of the cube's biomes is at a place, or what to do first. */
    public static int turn(int x, int y, int z) {
        if (!quick || Thread.currentThread() != owner) return slow(x, y, z);
        int i = asked;
        if (i >= CELLS || (x * SIDE + y) * SIDE + z != base + i) { quick = false; now = null; return ASK; }
        asked = i + 1;
        return kind[i];
    }

    private static int slow(int x, int y, int z) {
        Cube c = now;
        if (c == null || Thread.currentThread() != owner) return ASK;
        if (asked == 0) {
            base = (x * SIDE + y) * SIDE + z;
            if (c.ready && c.x == x && c.y == y && c.z == z) {
                probing = 0;
                expect();
                return PROBE;
            }
            clear(c);
            c.x = x;
            c.y = y;
            c.z = z;
        } else if (asked >= CELLS || (x * SIDE + y) * SIDE + z != base + asked || x < c.x || x >= c.x + SIDE || y < c.y || y >= c.y + SIDE) { // not the cube, or not in its order
            clear(c);
            now = null;
            return ASK;
        }
        expect();
        return ASK;
    }

    private static void clear(Cube c) {
        c.ready = false;
        c.kinds = 0;
        Arrays.fill(c.biome, null);
        Arrays.fill(c.value, null);
        Arrays.fill(c.section, null);
        Arrays.fill(c.held, null);
    }

    private static void expect() {
        gotBiome = gotSection = gotHeld = null;
        asking = true;
    }

    public static int x() { return now.x + now.probe[probing] / 36; }
    public static int y() { return now.y + now.probe[probing] / 6 % 6; }
    public static int z() { return now.z + now.probe[probing] % 6; }

    public static int number(int k) { return now.number[k]; }
    public static Object value(int k) { return now.value[k]; }

    public static int probed(int v) { return probed(v, null); }
    public static int probed(Object v) { return probed(0, v); }
    public static void told(int v) { told(v, null); }
    public static void told(Object v) { told(0, v); }

    private static int probed(int number, Object value) {
        Cube c = now;
        asking = false;
        int cell = c.probe[probing], part = c.part(cell), k = c.kind[cell];
        if (c.biome[k] != gotBiome || c.section[part] != gotSection || c.held[part] != gotHeld) { // something arrived: read it all
            clear(c);
            known = 0;
            expect();
            return ASK;
        }
        if (!colour(c, k, number, value)) return ASK;
        if (++probing < c.probes) { expect(); return PROBE; }
        if (check) { expect(); return ASK; }
        kind = c.kind;
        asked = 1;
        quick = true;
        return kind[0];
    }

    /** Keeps a biome's colour for this blend; false, and the family off, when it had another one a moment ago. */
    private static boolean colour(Cube c, int k, int number, Object value) {
        if ((known >> k & 1) == 0) {
            known |= 1 << k;
            c.number[k] = number;
            c.value[k] = value;
            return true;
        }
        if (c.number[k] == number && (c.value[k] == value || value != null && value.equals(c.value[k]))) return true;
        wrong(c, "one biome has two colours in one blend");
        return false;
    }

    private static void wrong(Cube c, String why) {
        clear(c);
        now = null;
        PART.mismatch(why);
    }

    private static void told(int number, Object value) {
        Cube c = now;
        if (c == null || Thread.currentThread() != owner) return;
        asking = false;
        int cell = asked++, part = c.part(cell);
        if (c.ready) { // a blend that is checked: every answer the cube would have given
            if (c.biome[c.kind[cell]] != gotBiome) { wrong(c, "a biome changed inside a section that did not"); return; }
            if (colour(c, c.kind[cell], number, value) && asked == CELLS) PART.verified();
            return;
        }
        int k = 0;
        while (k < c.kinds && c.biome[k] != gotBiome) k++;
        if (gotBiome == null || k == KINDS) { // not a proved question
            clear(c);
            now = null;
            PART.fallback();
            return;
        }
        if (k == c.kinds) c.biome[c.kinds++] = gotBiome;
        if (!colour(c, k, number, value)) return;
        c.kind[cell] = (byte) k;
        if ((met >> part & 1) == 0) {
            met |= 1 << part;
            c.section[part] = gotSection;
            c.held[part] = gotHeld;
        } else if (c.section[part] != gotSection || c.held[part] != gotHeld) c.held[part] = null;
        if (asked == CELLS) c.ready = plan(c);
    }

    /** The first cell of each section, and of each biome those do not show; false when a section did not name itself. */
    private static boolean plan(Cube c) {
        int parts = 0, kinds = 0;
        c.probes = 0;
        for (int pass = 0; pass < 2; pass++) for (int i = 0; i < CELLS; i++) {
            int p = c.part(i), k = c.kind[i];
            if (pass == 0 ? (parts >> p & 1) != 0 : (kinds >> k & 1) != 0) continue;
            if (c.held[p] == null) return false;
            parts |= 1 << p;
            kinds |= 1 << k;
            c.probe[c.probes++] = i;
        }
        return true;
    }

    /** The biome a proved question found. */
    public static void saw(Object biome) { if (asking && Thread.currentThread() == owner) gotBiome = biome; }

    /** A chunk section is asked for a biome, and what it holds them in. */
    public static void section(Object section, Object held) {
        if (asking && Thread.currentThread() == owner) {
            gotSection = section;
            gotHeld = held;
        }
    }
}
