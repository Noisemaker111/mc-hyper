// The chunk tick's own copy of what it reads of chunks: a row for each chunk that ticks and a map for each section it looked into, kept current by the
// patched game (patch/TickPatch). The class beside the game's chunk cache (src/game/.../HyperTick) fills them; blood-dropin/ticks.blood reads them.
package mchyper.bridge;

import java.lang.ref.WeakReference;
import java.nio.*;
import java.util.*;

public final class Ticks {
    private Ticks() {}

    public static final Around.Part PART = new Around.Part("chunk-tick.walk");
    /** Chunks that tick at once and sections with a map (1 KB each); past the first the game ticks its chunks itself, past the second it is asked for each pick. */
    public static final int ROWS = 8192, ROW = 336, SOME = 16, CODES = 144, HEIGHTS = 208, SECTIONS = 64, MAPS = 24576, WORDS = 128;
    /** A code of a section without room for a map: ask the game. */
    public static final int ASK = -5;
    /** Goes up whenever which chunks tick could have changed. */
    public static int lists;
    /** Chunks where what may happen could have changed, in any level, in the order it did; each level reads on from where it was. Emptied when full, and {@link #emptied} goes up. */
    public static final long[] changed = new long[1 << 14];
    public static int changes, emptied;
    /** A mod answers whether a player is near enough too. */
    public static volatile boolean asks;

    /** What the game says of a block: bit 0 it surely conducts redstone wherever it is, bit 1 it or its fluid ticks at random. */
    public interface Kinds {
        int of(Object state);
        void heights(Object map);
    }

    public static volatile Kinds kinds;

    /** The buffers, made when the first level ticks. */
    private static final class Room {
        static final ByteBuffer ROWS_B = Moves.room(ROWS * ROW * 4), MAPS_B = Moves.room(MAPS * WORDS * 8);
        static final IntBuffer R = ROWS_B.asIntBuffer();
        static final LongBuffer M = MAPS_B.asLongBuffer();
        static final long RA = Moves.address(ROWS_B), MA = Moves.address(MAPS_B);
        static final int[] freeRows = new int[ROWS], freeMaps = new int[MAPS];
        static final Object[] owner = new Object[ROWS];
        static int rows = ROWS, maps = MAPS;
        static {
            for (int i = 0; i < ROWS; i++) freeRows[i] = ROWS - 1 - i;
            for (int i = 0; i < MAPS; i++) freeMaps[i] = MAPS - i;
        }
    }

    public static long rows() { return Room.RA; }
    public static long maps() { return Room.MA; }
    public static int get(int row, int at) { return Room.R.get(row * ROW + at); }
    public static void set(int row, int at, int v) { Room.R.put(row * ROW + at, v); }

    /** A row for a chunk of {@code level}'s, or -1. Rows of a level that is gone are taken back when none is left. */
    public static int take(WeakReference<?> level) {
        if (Room.rows == 0) for (int r = 0; r < ROWS; r++) if (Room.owner[r] != null && ((WeakReference<?>) Room.owner[r]).get() == null) free(r);
        if (Room.rows == 0) return -1;
        int r = Room.freeRows[--Room.rows];
        Room.owner[r] = level;
        for (int i = 0; i < SECTIONS; i++) code(r, i, 0); // nothing is known of it yet
        return r;
    }

    public static void free(int row) {
        for (int i = 0; i < SECTIONS; i++) drop(row, i);
        Room.owner[row] = null;
        Room.freeRows[Room.rows++] = row;
    }

    /** Forgets a section's map. */
    private static void drop(int row, int section) {
        int c = get(row, CODES + section);
        if (c > 0) Room.freeMaps[Room.maps++] = c;
        code(row, section, 0);
    }

    /** A section's code, and with it which 64 cells of it may hold one that ticks; for one with a map {@link #summed} says that once the map is filled. */
    public static void code(int row, int section, int code) {
        set(row, CODES + section, code);
        some(row, section, code < 0 && (-code - 1 & 6) == 0 ? 0 : -1L);
    }

    private static void some(int row, int section, long bits) {
        set(row, SOME + section * 2, (int) bits);
        set(row, SOME + section * 2 + 1, (int) (bits >>> 32));
    }

    /** A section's map is filled. */
    public static void summed(int row, int section) {
        int w = (get(row, CODES + section) - 1) * WORDS + 64;
        long bits = 0;
        for (int i = 0; i < 64; i++) if (Room.M.get(w + i) != 0) bits |= 1L << i;
        some(row, section, bits);
    }

    /** Room for a section's map: its address, or 0 with the section left to the game. */
    public static long map(int row, int section) {
        drop(row, section);
        if (Room.maps == 0) { code(row, section, ASK); return 0; }
        int c = Room.freeMaps[--Room.maps];
        code(row, section, c);
        return Room.MA + (c - 1L) * WORDS * 8;
    }

    // ---- told by the patched game; `at` is 0 for what no ticking chunk holds ----

    /** A section's container stored a block; {@code at} is one more than row * 64 + section. */
    public static void stored(int at, int cell, Object state) {
        if (at == 0) return;
        int row = at - 1 >> 6, section = at - 1 & 63, code = get(row, CODES + section);
        if (code == 0 || code == ASK) return;
        int k = kinds.of(state);
        if (code < 0) { if (-code - 1 != k) code(row, section, 0); return; }
        int w = (code - 1) * WORDS + (cell >> 6);
        long bit = 1L << cell, a = Room.M.get(w), b = Room.M.get(w + 64);
        Room.M.put(w, (k & 1) != 0 ? a | bit : a & ~bit);
        long now = (k & 2) != 0 ? b | bit : b & ~bit;
        if (now == b) return;
        Room.M.put(w + 64, now);
        if (b != 0 && now != 0) return;
        int word = SOME + section * 2 + (cell >> 11), part = 1 << (cell >> 6), was = get(row, word);
        set(row, word, now != 0 ? was | part : was & ~part);
    }

    /** The container was given new contents. */
    public static void replaced(int at) { if (at != 0) drop(at - 1 >> 6, at - 1 & 63); }

    /** A section counted its blocks that tick again. */
    public static void counted(int at, boolean ticks) {
        if (at == 0) return;
        int row = at - 1 >> 6, w = 4 + (at - 1 >> 5 & 1), bit = 1 << (at - 1 & 31), was = get(row, w);
        set(row, w, ticks ? was | bit : was & ~bit);
    }

    /** A column's height, as the game keeps it: the lowest free block. {@code at} is one more than the row. */
    public static void height(int at, int x, int z, int y) { if (at != 0) height(at - 1, x + z * 16, y); }

    public static void height(int row, int column, int y) {
        int w = HEIGHTS + (column >> 1), h = y - get(row, 6) * 16 & 0xffff, was = get(row, w);
        set(row, w, (column & 1) == 0 ? was & 0xffff0000 | h : was & 0xffff | h << 16);
    }

    /** A height map was read in whole. */
    public static void reread(Object map) { if (kinds != null) kinds.heights(map); }

    /** A mod left work for the chunk's next tick. */
    public static void wants(int at) { if (at != 0) set(at - 1, 2, get(at - 1, 2) | 16); }

    public static void listed() { lists++; }

    public static void gate(long chunk) {
        if (changes == changed.length) { changes = 0; emptied++; }
        changed[changes++] = chunk;
    }

    /** A ticket came or went; only one that keeps its chunk ticking matters here, and the game hands out others all the time. */
    public static void ticket(boolean forces, long chunk) { if (forces) gate(chunk); }

    /** The game's tags changed, and with them what it says of its blocks. */
    static void again() { if (kinds != null) for (int r = 0; r < ROWS; r++) if (Room.owner[r] != null) for (int i = 0; i < SECTIONS; i++) drop(r, i); }
}
