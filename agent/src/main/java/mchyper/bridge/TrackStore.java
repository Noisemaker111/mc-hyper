// Tracking pass 2: entity x/z of every tracker entry kept current by a write barrier on the entity's position field, and watcher sets as one bit per (player key, entry), so a sweep skips a pair without touching the entity.
package mchyper.bridge;

import java.util.*;
import java.util.concurrent.ConcurrentLinkedQueue;

/**
 * One store for the one proved tracker kind. Slots are tracker entries, bound the first time a pass-2 sweep visits one: the
 * entry's position is read through the proved accessors once, and from then on {@link #moved} (inserted before every write of
 * the position field outside constructors, see mchyper.patch.TrackPass2) keeps xs/zs equal to what the stock update would read.
 * Watcher sets are {@link SeenSet}s (wrapped where the tracker's constructor stores them), and their adds and removes flip
 * bit (row of the key, slot). Game-thread only; writes from any other thread are queued and re-read at the next sweep.
 * Slots not visited for {@link #STALE} sweeps are freed (an entry leaves the tracker map by being removed, which no barrier
 * sees). Everything here is checked against live state on the shadow's sampled sweeps (Track.update).
 */
public final class TrackStore {
    private TrackStore() {}

    static final int STOCK = 1;          // slot flag: always run stock (getter overridden by the entity's class, null position)
    static final int NOSEEN = 2;         // slot flag: watcher set is not a SeenSet, ask the set itself
    static final int STALE = 1024;

    static volatile boolean on;
    static volatile boolean faultPos;    // fault injection: the barrier drops every write (the shadow must catch stale positions)
    static Thread main;
    static TrackOps ops;
    static String getterOwner, getterName; // the position getter's declaring class (internal name) and name, or null for a field read

    static final IdMap teMap = new IdMap(), entMap = new IdMap(), rowMap = new IdMap();
    static Object[] tes = new Object[0], ents = new Object[0], owners = new Object[0];
    /** The entry field the range bound reads (owner) is final, so a bound slot keeps its owner and a hit needs no read of the entry. */
    static boolean ownerFixed;
    static double[] xs = new double[0], zs = new double[0];
    static int[] visit = new int[0];
    static byte[] flags = new byte[0];
    static int cap, hi, nfree, words;
    static int[] free = new int[0];
    static long[][] rows = new long[0][];
    static Object[] rowKeys = new Object[0];
    static int nrows, rowsVersion;
    static int epoch;
    private static final IdMap overridden = new IdMap();
    private static final ConcurrentLinkedQueue<Object> offMoves = new ConcurrentLinkedQueue<Object>();
    private static volatile boolean offSeen;
    static long binds, frees, barrierHits, offThread, fastAdds, fastRemoves;

    /** Called by the patched tracker constructor in place of storing its watcher set: the same set, observed. */
    public static Object wrapSeen(Object set) {
        if (set instanceof Set && !(set instanceof SeenSet)) {
            @SuppressWarnings("unchecked") Set<Object> s = (Set<Object>) set;
            return new SeenSet<Object>(s);
        }
        return set;
    }

    /** Called by the patched entity class before each write of its position field (entity, the new position). */
    public static void moved(Object e, Object pos) {
        if (!on) return;
        try {
            if (Thread.currentThread() != main) { offMoves.add(e); offThread++; return; }
            if (faultPos) return;
            int s = entMap.get(e);
            if (s < 0) return;
            barrierHits++;
            if (pos == null) { flags[s] |= STOCK; return; }
            xs[s] = ops.vx(pos);
            zs[s] = ops.vz(pos);
        } catch (Throwable t) {
            stop("the position barrier failed: " + t); // never into game code; sweeps go back to pass 1
        }
    }

    /** A position object's coordinate may have changed in place (stored positions all re-read at the next sweep). */
    static volatile boolean dirty;
    static volatile long inPlaceWrites;

    /**
     * Called by the patched position class before each write of a coordinate outside its constructors (only when a mod made
     * the coordinates non-final; TrackPass2.inPlace). Which entity owns the object is unknown, so every stored position is
     * re-read before the next sweep uses it, and a masked sweep running now on the game thread runs stock from here on.
     */
    public static void inPlace() {
        Sweeps.changedSomewhere();
        if (!on) return;
        try {
            dirty = true;
            inPlaceWrites++;
            if (Thread.currentThread() == main) Track.abort();
        } catch (Throwable t) {
            stop("the in-place barrier failed: " + t);
        }
    }

    /** Stops the store for good (pass 2 is never trusted again this run): sweeps go back to pass 1. */
    public static void stopFor(String why) {
        if (ops == null) { // arming (the write index is watched from before the store starts): the store never starts
            if (refused == null) refused = why;
            return;
        }
        stop(why);
        mchyper.agent.Log.info("entity tracking: pass 2 store stopped: " + why);
    }

    /** A writer of a watched field was defined while pass 2 was arming: start() refuses. */
    static volatile String refused;

    static void seenChanged(SeenSet<?> ss, Object key, boolean added) {
        if (!on) return;
        try {
            if (Thread.currentThread() != main) { offSeen = true; return; }
            int s = ss.slot;
            if (s < 0) return;
            int r = rowMap.get(key);
            if (r < 0) {
                if (!added) return;
                r = newRow(key);
            }
            long[] row = rows[r];
            if (added) row[s >>> 6] |= 1L << s; else row[s >>> 6] &= ~(1L << s);
        } catch (Throwable t) {
            stop("a watcher-set update failed: " + t);
        }
    }

    /** The current sweep's player key and its row (Track.beginP2), so the common add during a sweep needs no hash probe. */
    static Object curKey;
    static int curRow = -1;

    /** Whether the watcher bit says key is in ss (only on the game thread, for a bound set and a key with a row). */
    static boolean present(SeenSet<?> ss, Object key) {
        if (!on || fastAddOff || offSeen || Thread.currentThread() != main) return false; // bits wait for a rebuild after off-thread changes
        int r = key == curKey ? curRow : -1;
        if (r < 0) return false;
        int s = ss.slot;
        if (s < 0 || (rows[r][s >>> 6] & (1L << s)) == 0) return false;
        fastAdds++;
        return true;
    }

    /**
     * Whether the watcher bit says key is not in ss: the current sweep's key, and either no set holds it (no row) or ss's bit is
     * clear. Same conditions as {@link #present}: the game thread, no off-thread change waiting for a rebuild.
     */
    static boolean absent(SeenSet<?> ss, Object key) {
        if (!on || fastAddOff || offSeen || Thread.currentThread() != main || key != curKey || key == null) return false;
        int s = ss.slot;
        if (s < 0) return false;
        int r = curRow;
        if (r >= 0 && (rows[r][s >>> 6] & (1L << s)) != 0) return false;
        fastRemoves++;
        return true;
    }

    /** Option trackFastAdd=off: every add and remove goes to the set. */
    public static volatile boolean fastAddOff;

    static void seenCleared(SeenSet<?> ss) {
        if (!on) return;
        try {
            if (Thread.currentThread() != main) { offSeen = true; return; }
            int s = ss.slot;
            if (s >= 0) clearColumn(s);
        } catch (Throwable t) {
            stop("a watcher-set clear failed: " + t);
        }
    }

    /** Why the store stopped (null while it runs); a stopped store is never trusted again this run. */
    static volatile String stopped;

    static void stop(String why) {
        on = false;
        if (stopped == null) stopped = why;
    }

    /** Starts the store on the game thread with the armed accessors. */
    public static void start(TrackOps o, Thread t, String gOwner, String gName, boolean fixedOwner) {
        if (refused != null) throw new IllegalStateException(refused);
        ownerFixed = fixedOwner;
        stopped = null;
        ops = o;
        main = t;
        getterOwner = gOwner;
        getterName = gName;
        on = true;
    }

    static boolean seenBit(int row, int s) { return row >= 0 && (rows[row][s >>> 6] & (1L << s)) != 0; }

    static int row(Object key) { return key == null ? -1 : rowMap.get(key); }

    /** At the start of each pass-2 sweep: apply writes from other threads, and free slots no sweep visited for a while. */
    public static boolean started() { return ops != null; }

    public static void faultPos(boolean on) { faultPos = on; }

    /** Test hook: back to the state before start. */
    public static void testReset() {
        on = false;
        stopped = null;
        ops = null;
        teMap.clear(); entMap.clear(); rowMap.clear(); overridden.clear();
        tes = new Object[0]; ents = new Object[0]; owners = new Object[0]; xs = new double[0]; zs = new double[0];
        visit = new int[0]; flags = new byte[0]; free = new int[0];
        cap = hi = nfree = words = nrows = 0;
        rows = new long[0][]; rowKeys = new Object[0];
        offMoves.clear();
        curKey = null;
        curRow = -1;
        binds = frees = barrierHits = offThread = fastAdds = fastRemoves = inPlaceWrites = 0;
        dirty = false;
        refused = null;
    }

    static void sweepStart() {
        epoch++;
        if (dirty) {
            dirty = false;
            for (int s = 0; s < hi; s++) if (tes[s] != null) refresh(s);
        }
        if (!offMoves.isEmpty()) {
            Object e;
            while ((e = offMoves.poll()) != null) {
                int s = entMap.get(e);
                if (s >= 0) refresh(s);
            }
        }
        if (offSeen) {
            offSeen = false;
            rebuildRows();
        }
        if ((epoch & (STALE - 1)) == 0) {
            for (int s = 0; s < hi; s++) if (tes[s] != null && epoch - visit[s] > STALE) release(s);
        }
    }

    /** Binds a tracker entry to a slot (first visit); returns the slot, or -1 when the entry must run stock. */
    static int bind(Object te) {
        Object ent = ops.entity(te);
        if (ent == null) return -1;
        int old = entMap.get(ent);
        if (old >= 0) release(old); // the entity is tracked by a new entry now
        if (nfree == 0 && hi == cap) grow();
        int s = nfree > 0 ? free[--nfree] : hi++;
        tes[s] = te;
        ents[s] = ent;
        owners[s] = ops.owner(te);
        teMap.put(te, s);
        entMap.put(ent, s);
        visit[s] = epoch;
        flags[s] = (byte) (overridden(ent.getClass()) ? STOCK : 0);
        refresh(s);
        Object set = ops.seenSet(te);
        if (set instanceof SeenSet) {
            SeenSet<?> ss = (SeenSet<?>) set;
            if (ss.slot >= 0 && ss.slot != s) clearColumn(ss.slot);
            ss.slot = s;
            for (Object k : ss.d) {
                int r = rowMap.get(k);
                if (r < 0) r = newRow(k);
                rows[r][s >>> 6] |= 1L << s;
            }
        } else flags[s] |= NOSEEN;
        binds++;
        return s;
    }

    private static void refresh(int s) {
        xs[s] = ops.ex(tes[s]);
        zs[s] = ops.ez(tes[s]);
    }

    private static void release(int s) {
        Object te = tes[s];
        teMap.remove(te, s);
        entMap.remove(ents[s], s);
        try {
            Object set = ops.seenSet(te);
            if (set instanceof SeenSet && ((SeenSet<?>) set).slot == s) ((SeenSet<?>) set).slot = -1;
        } catch (RuntimeException ignored) {
            // the column is cleared below either way
        }
        clearColumn(s);
        tes[s] = null;
        ents[s] = null;
        owners[s] = null;
        xs[s] = zs[s] = Double.NaN;
        flags[s] = 0;
        free[nfree++] = s;
        frees++;
    }

    private static void clearColumn(int s) {
        long m = ~(1L << s);
        int w = s >>> 6;
        for (int r = 0; r < nrows; r++) rows[r][w] &= m;
    }

    private static int newRow(Object key) {
        if (nrows == rows.length) {
            int n = Math.max(8, nrows * 2);
            rows = Arrays.copyOf(rows, n);
            rowKeys = Arrays.copyOf(rowKeys, n);
        }
        rows[nrows] = new long[words];
        rowKeys[nrows] = key;
        if (key == curKey) curRow = nrows;
        rowMap.put(key, nrows);
        rowsVersion++;
        return nrows++;
    }

    private static void rebuildRows() {
        for (int r = 0; r < nrows; r++) Arrays.fill(rows[r], 0);
        for (int s = 0; s < hi; s++) {
            if (tes[s] == null) continue;
            Object set = ops.seenSet(tes[s]);
            if (!(set instanceof SeenSet) || ((SeenSet<?>) set).slot != s) continue;
            for (Object k : ((SeenSet<?>) set).d) {
                int r = rowMap.get(k);
                if (r < 0) r = newRow(k);
                rows[r][s >>> 6] |= 1L << s;
            }
        }
    }

    private static void grow() {
        int n = Math.max(1024, cap * 2);
        tes = Arrays.copyOf(tes, n);
        ents = Arrays.copyOf(ents, n);
        owners = Arrays.copyOf(owners, n);
        xs = Arrays.copyOf(xs, n);
        zs = Arrays.copyOf(zs, n);
        visit = Arrays.copyOf(visit, n);
        flags = Arrays.copyOf(flags, n);
        free = Arrays.copyOf(free, n);
        words = (n + 63) >>> 6;
        for (int r = 0; r < nrows; r++) rows[r] = Arrays.copyOf(rows[r], words);
        cap = n;
    }

    /** Whether the entity's class (or one between it and the getter's declaring class) declares its own position getter. */
    private static boolean overridden(Class<?> c) {
        if (getterName == null) return false;
        int v = overridden.get(c);
        if (v >= 0) return v == 1;
        boolean o = false;
        try {
            for (Class<?> k = c; k != null && !k.getName().replace('.', '/').equals(getterOwner); k = k.getSuperclass()) {
                for (java.lang.reflect.Method m : k.getDeclaredMethods())
                    if (m.getName().equals(getterName) && m.getParameterTypes().length == 0) { o = true; break; }
                if (o) break;
            }
        } catch (Throwable t) {
            o = true;
        }
        overridden.put(c, o ? 1 : 0);
        return o;
    }

    static Map<String, Object> report() {
        int live = 0, stock = 0, noseen = 0;
        for (int s = 0; s < hi; s++) {
            if (tes[s] == null) continue;
            live++;
            if ((flags[s] & STOCK) != 0) stock++;
            if ((flags[s] & NOSEEN) != 0) noseen++;
        }
        return mchyper.agent.Json.map("on", on, "stopped", stopped, "slots", live, "stockSlots", stock, "unwrappedWatcherSets", noseen, "binds", binds, "frees", frees,
            "barrierWrites", barrierHits, "noOpAddsByBit", fastAdds, "noOpRemovesByBit", fastRemoves, "inPlaceWrites", inPlaceWrites, "offThreadWrites", offThread, "seenRows", nrows);
    }
}
