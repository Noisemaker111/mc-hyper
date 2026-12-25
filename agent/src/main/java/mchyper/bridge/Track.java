// Entity-tracking sweep at run time: one native range mask per (player, all tracked entities) sweep; stock per-pair update runs only for marked or already-seen pairs; shadow-verified.
package mchyper.bridge;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.*;
import mchyper.agent.Json;
import mchyper.agent.Log;

/**
 * Patched sweep loops (TrackSweep) call {@link #begin} with the collection they are about to iterate and the player, then
 * {@link #update} instead of the per-pair stock call. begin snapshots the entries in iteration order, reads each entity's and
 * the player's coordinates through the generated {@link TrackOps}, and asks the native kernel which pairs are within the
 * player-only bound B (with the entity bound set to infinity, so the mask is a superset of stock's in-range set whatever the
 * entity's own range is). update then runs stock for a pair when it is marked or the player is in the entry's watcher set;
 * every other pair is one stock proved to be a no-op (TrackShape). Anything unexpected (entry not in the snapshot, another
 * thread, another player, a nested sweep) makes that call, or the rest of that sweep, run stock.
 */
public final class Track {
    public interface Kernel {
        /** Range mask for one player over n entities: returns set bits, or negative on error. */
        long track(ByteBuffer players, long pa, ByteBuffer entities, long ea, int n, int stride, ByteBuffer out, long oa);
        boolean nativeMemory();
    }

    static final Kernel NATIVE = new Kernel() {
        @Override public long track(ByteBuffer players, long pa, ByteBuffer entities, long ea, int n, int stride, ByteBuffer out, long oa) {
            int words = (n + 63) >>> 6;
            for (int i = 0; i < words; i++) out.putLong(i << 3, 0L);
            // docs/bridge.md layout: x column, z column, then the int ranges; one player in a stride of 4
            long r = Native.trackRow(players.getDouble(0), players.getDouble(32), players.getInt(64),
                ea, n, ea + 8L * stride, n, ea + 16L * stride, n, oa, words);
            return r - 1;       // the call answers one more than its count; a trap in Blood answers 0
        }
        @Override public boolean nativeMemory() { return true; }
    };

    public static void useNative() { kernel = NATIVE; }

    /** Set by the agent when libmchyper.so loaded (or by tests); null leaves every sweep stock. */
    public static volatile Kernel kernel;
    /**
     * Sweeps over fewer entries stay stock. Below this a sweep saves a few microseconds at best, while arming costs Java a second
     * compilation of everything that touches an entity's position (measured in the recorded session, agent/session).
     */
    public static volatile int minEntries = 512;
    /** After this many masked sweeps a site whose loop called the update for fewer than 1/SPARSE_RATIO of its entries goes stock. */
    static final long SPARSE_AFTER = 64, SPARSE_RATIO = 8;
    /** When most pairs stay (players standing among the entities) the bookkeeping costs more than the few skips save: after a window that skipped under 1/PAYS of its pairs, sweeps run stock for REST sweeps, then one window tries again. */
    static final long WINDOW = 128, PAYS = 3, REST = 4096;
    /** Fault injection: shrink the bound to a quarter, a deliberately wrong mask the shadow must catch. */
    public static volatile boolean fault;
    /** Builds the accessors for a site once its tracker class is loaded; installed by the agent (mchyper.patch.TrackSweep). */
    public interface Armer {
        TrackOps arm(Site s, Class<?> tracker, Object lookup, boolean forwardOnly) throws Exception;
        /** Arms pass 2 (TrackStore) for an armed site: watcher sets wrapped, position barrier in place. Returns what it hooked. */
        String arm2(Site s, Object firstEntry, Object player) throws Exception;
        /** Does the slow part of both ahead of time, so arming itself takes no noticeable part of a tick. Runs on a thread of its own. */
        void prepare(Site s, Class<?> tracker, Object lookup, Object firstEntry) throws Exception;
        /** Pass 2's hooks in the entity and position classes; slow, and makes Java recompile what touches a position. */
        void hooks(Site s, Class<?> tracker, Object first) throws Exception;
    }
    /** Prepare each site on a spare thread, once its sweeps reach half of minEntries; they run stock until that is done. Off in tests, which arm on the spot. */
    public static volatile boolean ahead;

    private static boolean prepared(final Site s, final Object first) {
        if (s.ready) return true;
        if (!s.preparing) {
            s.preparing = true;
            Thread t = new Thread("mc-hyper tracking set-up") {
                @Override public void run() {
                    try {
                        armer.prepare(s, trackerClass(s, first), s.lookup, first);
                    } catch (Throwable e) {
                        Log.info("entity tracking: preparing " + s.outer + " ended early, arming will say why: " + e); // arm() meets the same reason
                    } finally {
                        s.ready = true;
                    }
                }
            };
            t.setDaemon(true);
            t.start();
        }
        return false;
    }
    /** Pass 2 wanted (option trackPass=2, the default): positions and watcher bits kept by TrackStore instead of gathered per sweep. */
    public static volatile boolean pass2 = true;
    public static volatile Armer armer;

    public static final class Site {
        public final int id;
        public final String outer, t, u, udesc;
        volatile TrackOps ops;
        volatile boolean masked;            // ops include the mask accessors (the shape was proved on the loaded class)
        boolean preparing, hooking, p2tried, pays;
        volatile boolean hooked;            // pass 2's hooks are in, or failed
        volatile boolean ready;             // the slow part of arming is done
        volatile boolean tried;             // arming ran (masked says whether it worked)
        volatile String state = "waiting for the first sweep", detail;
        Class<?> tracker;
        Object lookup;                      // the sweep class's own full-privilege Lookup, for defining the accessors in its nest
        final Shadow shadow;
        long windowPairs, windowSkipped, rest, rested;
        long sweeps, masks, small, fallbacks, pairs, skipped, called, checked, gatherNs, kernelNs, entries;
        /** The loop calls the update for too few of its entries for a whole-collection mask to pay (a conditional body, such as
         *  "entities in this chunk"): the site runs stock from then on. */
        volatile boolean sparse;
        /** Residual mode (TrackShape): a pair the mask skips runs ops.far, the stock update with its compare fixed to out of
         *  range, so code injected past the compare (mods' hooks) runs for it as in stock. Set when armed. */
        volatile boolean residual;
        long far;                           // pairs that ran the residual copy
        volatile boolean p2;                // pass 2 armed: sweeps read TrackStore, no gather
        volatile String p2state = "not tried";
        int[] next = new int[0];            // pass 2: slot + 1 that followed each slot (index slot + 1; index 0 = first) last sweep

        Site(int id, String outer, String t, String u, String udesc) {
            this.id = id; this.outer = outer; this.t = t; this.u = u; this.udesc = udesc;
            shadow = Shadow.of("entity-tracking");
        }

        public long skipped() { return skipped; }
        public String detail() { return detail; }
        public TrackOps ops() { return ops; }
        public Class<?> tracker() { return tracker; }
        public boolean pass2() { return p2; }
        public boolean residual() { return residual; }
        public long residualPairs() { return far; }
        public String pass2State() { return p2state; }
        public long masks() { return masks; }
        public long checked() { return checked; }
        public String state() { return state + (detail != null ? ": " + detail : ""); }
    }

    private static volatile Site[] sites = new Site[0];

    public static Site site(int id) { return sites[id]; }

    public static int sites() { return sites.length; }

    public static synchronized int register(String outer, String t, String u, String udesc, String detail) {
        Site[] s = Arrays.copyOf(sites, sites.length + 1);
        s[s.length - 1] = new Site(s.length - 1, outer, t, u, udesc);
        s[s.length - 1].detail = detail;
        sites = s;
        return s.length - 1;
    }

    // ---- the current sweep (one at a time, on the thread that began it) ----
    private static Site cur;
    private static Thread thread;
    private static Object player;
    private static Object[] snap = new Object[256];
    private static int n, cursor;
    private static long[] bits = new long[4];
    private static boolean shadowSweep;
    private static Site last;
    private static int filled;
    private static ByteBuffer eb, pb, ob;
    private static long ea, pa, oa;
    private static int stride;

    private Track() {}

    public static void begin(Object coll, Object p, int id, Object lookup) {
        cur = null;
        Site s = sites[id];
        if (s.lookup == null) s.lookup = lookup;
        if (s.t.equals(Sweeps.TRACKER) && Sweeps.on()) return; // the loop already gets only the entries that change
        s.sweeps++;
        if (shadowSweep && last == s && !s.shadow.disabled()) s.shadow.verified(); // the previous sampled sweep passed
        last = null;
        if (s.sparse || (s.tried && !s.masked)) return;
        if (s.p2) { beginP2(s, coll, p); return; }
        if (ahead && s.masked && resting(s)) return;
        if (s.masks == SPARSE_AFTER && s.pairs * SPARSE_RATIO < s.entries) {
            s.sparse = true;
            s.state = "stock";
            s.detail = "the loop called the update for " + s.pairs + " of " + s.entries + " entries over " + s.masks
                + " sweeps (a conditional body), so a mask over every entry costs more than it saves";
            Log.info("entity tracking: " + s.outer + " sweep back to stock: " + s.detail);
            return;
        }
        Kernel k = kernel;
        if (k == null || s.shadow.disabled() || !(coll instanceof Iterable)) return;
        long t0 = System.nanoTime();
        int count = 0;
        Object[] a = snap;
        for (Object o : (Iterable<?>) coll) {
            if (count == a.length) snap = a = Arrays.copyOf(a, a.length * 2);
            a[count++] = o;
        }
        if (filled > count) Arrays.fill(a, count, filled, null); // drop references a longer earlier sweep left
        filled = count;
        if (ahead && !s.tried && count >= minEntries / 2 && !prepared(s, a[0])) { s.small++; return; }
        if (count < minEntries) { s.small++; return; }
        if (!s.tried) {
            if (!arm(s, a[0])) return;
            if (pass2 && !ahead) { s.p2tried = true; player0 = p; arm2(s, a[0]); player0 = null; }
        }
        if (ahead && pass2 && !s.p2tried && s.pays) {
            player0 = p;
            hook(s, a[0]);
            player0 = null;
            if (s.p2) return; // this sweep runs stock, the next one reads the store
        }
        TrackOps ops = s.ops;
        Class<?> tc = s.tracker;
        try {
            Object own = ops.owner(a[0]);
            int range = ops.range(a[0], p);
            if (s.masks == 0) { // every accessor update() uses links here, inside this try, or the site goes stock
                ops.seen(a[0], p);
                if (s.residual) ops.inRange(a[0], p);
            }
            if (range < 0) { s.fallbacks++; return; }
            buffers(count, k);
            for (int i = 0; i < count; i++) {
                Object o = a[i];
                if (o == null || o.getClass() != tc || ops.owner(o) != own) { s.fallbacks++; return; }
                eb.putDouble(i << 3, ops.ex(o));
                eb.putDouble((stride + i) << 3, ops.ez(o));
            }
            pb.putDouble(0, ops.px(p));
            pb.putDouble(32, ops.pz(p));
            pb.putInt(64, fault ? range >> 2 : range);
            long t1 = System.nanoTime();
            long r = k.track(pb, pa, eb, ea, count, stride, ob, oa);
            long t2 = System.nanoTime();
            s.gatherNs += t1 - t0;
            s.kernelNs += t2 - t1;
            if (r < 0) { s.fallbacks++; return; }
            int words = (count + 63) >>> 6;
            if (bits.length < words) bits = new long[Math.max(words, bits.length * 2)];
            for (int w = 0; w < words; w++) bits[w] = ob.getLong(w << 3);
        } catch (RuntimeException e) {
            s.fallbacks++; // this sweep runs stock; stock meets the same condition at its own point
            return;
        } catch (LinkageError e) {
            stock(s, "accessor failed to link: " + e);
            return;
        }
        n = count;
        cursor = 0;
        player = p;
        thread = Thread.currentThread();
        shadowSweep = s.shadow.sample();
        s.masks++;
        s.entries += count;
        cur = s;
        last = s;
    }

    public static void update(Object te, Object p, int id) {
        Site s = cur;
        if (s != null && s.id == id && p == player && Thread.currentThread() == thread) {
            if (n < 0) {
                if (updateP2(s, te, p)) return;
                forward(sites[id], te, p);
                return;
            }
            Object[] a = snap;
            int i = cursor;
            while (i < n && a[i] != te) i++; // entries stock skipped (its own branch for the player's entry) are passed over
            if (i < n) {
                cursor = i + 1;
                a[i] = null;
                TrackOps ops = s.ops;
                s.pairs++;
                if (s.residual) {
                    if ((bits[i >>> 6] & (1L << i)) != 0) { s.called++; ops.update(te, p); return; }
                    if (shadowSweep) {
                        // sampled sweep: stock's own compare must put the pair out of range, the one case far is exact for
                        s.checked++;
                        if (ops.inRange(te, p)) {
                            s.shadow.mismatch("entry " + i + " of " + n + " was skipped by the range mask but stock's range compare puts it in range");
                            cur = null;
                            s.called++;
                            ops.update(te, p);
                            return;
                        }
                    }
                    s.skipped++;
                    s.far++;
                    ops.far(te, p);
                    return;
                }
                if ((bits[i >>> 6] & (1L << i)) != 0 || ops.seen(te, p)) { s.called++; ops.update(te, p); return; }
                if (!shadowSweep) { s.skipped++; return; }
                // sampled sweep: run stock on the pair the mask would skip; it must stay a no-op
                ops.update(te, p);
                s.checked++;
                if (ops.seen(te, p)) {
                    s.shadow.mismatch("entry " + i + " of " + n + " was skipped by the range mask but stock added the pair");
                    cur = null;
                }
                return;
            }
            cur = null; // not in the snapshot: the rest of this sweep runs stock
            s.fallbacks++;
        }
        forward(sites[id], te, p);
    }

    /** The current masked sweep runs stock from here on (TrackStore.inPlace: a position changed in place mid-sweep). */
    static void abort() { cur = null; }

    private static void forward(Site s, Object te, Object p) {
        TrackOps ops = s.ops;
        if (ops == null) {
            synchronized (s) {
                if (s.ops == null) {
                    try {
                        s.tracker = trackerClass(s, te);
                        s.ops = armer.arm(s, s.tracker, s.lookup, true);
                    } catch (Throwable e) {
                        throw new IllegalStateException("mc-hyper: cannot call " + s.t + "." + s.u + " for a patched sweep", e);
                    }
                }
            }
            ops = s.ops;
        }
        ops.update(te, p);
    }

    // ---- pass 2 ----
    private static double px, pz, r2;
    private static Object player0;
    private static int prevSlot;
    private static Object own, seenKey;
    private static int row, rowsVersion;

    private static void arm2(Site s, Object first) {
        synchronized (s) {
            try {
                String d = armer.arm2(s, first, player0);
                s.p2 = true;
                s.p2state = "armed: " + d;
                Log.info("entity tracking: " + s.outer + " pass 2 armed (" + d + ")");
            } catch (Throwable e) {
                s.p2state = "pass 1: " + (e.getMessage() != null ? e.getMessage() : String.valueOf(e));
                Log.info("entity tracking: " + s.outer + " stays on pass 1: " + s.p2state);
            }
        }
    }

    /** Whether this sweep runs stock because the last window saved too little. A window that paid sets pays. */
    private static boolean resting(Site s) {
        if (s.rest > 0) { s.rest--; s.rested++; return true; }
        if (s.masks % WINDOW != 0) return false;
        long pairs = s.pairs - s.windowPairs, skips = s.skipped - s.windowSkipped;
        s.windowPairs = s.pairs;
        s.windowSkipped = s.skipped;
        if (pairs == 0) return false;
        s.pays = skips * PAYS >= pairs;
        if (s.pays) return false;
        s.masks++;
        s.rest = REST;
        return true;
    }

    /**
     * Pass 2 rewrites the class every entity position goes through, and Java then compiles again whatever touches a position. In a
     * crowd, where little can be skipped, that is wasted. So its hooks wait for a pass 1 window that paid, and go in on a thread of
     * their own.
     */
    private static void hook(final Site s, final Object first) {
        if (s.hooked) { s.p2tried = true; arm2(s, first); return; }
        if (s.hooking) return;
        s.hooking = true;
        Thread t = new Thread("mc-hyper tracking hooks") {
            @Override public void run() {
                try { armer.hooks(s, s.tracker, first); }
                catch (Throwable e) { Log.info("entity tracking: hooks for " + s.outer + " ended early, arming will say why: " + e); }
                finally { s.hooked = true; }
            }
        };
        t.setDaemon(true);
        t.start();
    }

    private static void beginP2(Site s, Object coll, Object p) {
        if (s.shadow.disabled()) { TrackStore.on = false; return; }
        if (!TrackStore.on) {
            s.p2 = false;
            s.p2state = "pass 1: the store stopped: " + TrackStore.stopped;
            Log.info("entity tracking: " + s.outer + " back to pass 1: " + s.p2state);
            return;
        }
        int count = coll instanceof Collection ? ((Collection<?>) coll).size() : Integer.MAX_VALUE;
        if (count < minEntries) { s.small++; return; }
        if (resting(s)) return;
        TrackOps ops = s.ops;
        long t0 = System.nanoTime();
        try {
            TrackStore.sweepStart();
            px = ops.px(p);
            pz = ops.pz(p);
            seenKey = ops.seenKey(p);
            row = TrackStore.row(seenKey);
            rowsVersion = TrackStore.rowsVersion;
            TrackStore.curKey = seenKey;
            TrackStore.curRow = row;
        } catch (RuntimeException e) {
            s.fallbacks++;
            return;
        }
        s.gatherNs += System.nanoTime() - t0;
        own = null;
        prevSlot = -1;
        n = -1;
        player = p;
        thread = Thread.currentThread();
        shadowSweep = s.shadow.sample();
        s.masks++;
        if (count != Integer.MAX_VALUE) s.entries += count;
        cur = s;
        last = s;
    }

    /** One pair of a pass-2 sweep; false = run this pair stock. */
    private static boolean updateP2(Site s, Object te, Object p) {
        // entries come in the same order sweep after sweep: try the slot that followed the previous entry last time (an entity
        // added or removed breaks one link, not every position after it), probe the hash only on a miss. A hit reads only the
        // store's arrays, never the entry object (a cache miss per pair): its class was checked when it was bound, and its owner
        // is the bound one when that field is final.
        int[] next = s.next;
        if (next.length < TrackStore.cap + 1) s.next = next = Arrays.copyOf(next, TrackStore.cap + 1);
        int link = prevSlot + 1; // next[0] = first entry's slot; next[k + 1] = the slot after slot k
        int sl = next[link] - 1;
        boolean hit = te != null && sl >= 0 && sl < TrackStore.hi && TrackStore.tes[sl] == te;
        if (!hit && (te == null || te.getClass() != s.tracker)) { s.fallbacks++; return false; }
        TrackOps ops = s.ops;
        Object o = hit && TrackStore.ownerFixed ? TrackStore.owners[sl] : ops.owner(te);
        if (o != own) {
            if (own != null) return false;
            int rr = ops.range(te, p);
            if (rr < 0) { cur = null; s.fallbacks++; return false; }
            own = o;
            double r = fault ? (double) (rr >> 2) : (double) rr;
            r2 = r * r;
        }
        s.pairs++;
        if (!hit) {
            sl = TrackStore.teMap.get(te);
            if (sl < 0) {
                sl = TrackStore.bind(te);
                if (sl >= 0) {
                    if (s.next.length < TrackStore.cap + 1) s.next = Arrays.copyOf(s.next, TrackStore.cap + 1);
                    s.next[link] = sl + 1;
                }
                prevSlot = sl;
                s.called++;
                ops.update(te, p);
                return true;
            }
            next[link] = sl + 1;
        }
        prevSlot = sl;
        TrackStore.visit[sl] = TrackStore.epoch;
        int f = TrackStore.flags[sl];
        if ((f & TrackStore.STOCK) != 0) { s.called++; ops.update(te, p); return true; }
        if (row < 0 && rowsVersion != TrackStore.rowsVersion) { row = TrackStore.row(seenKey); rowsVersion = TrackStore.rowsVersion; }
        double dx = px - TrackStore.xs[sl], dz = pz - TrackStore.zs[sl];
        if (s.residual) return residualP2(s, te, p, ops, sl, f, dx * dx + dz * dz <= r2);
        boolean seen = (f & TrackStore.NOSEEN) != 0 ? ops.seen(te, p) : TrackStore.seenBit(row, sl);
        if (dx * dx + dz * dz <= r2 || seen) {
            if (shadowSweep && seen != ops.seen(te, p)) p2mismatch(s, "the watcher bit of an entry disagrees with its watcher set");
            s.called++;
            ops.update(te, p);
            return true;
        }
        if (!shadowSweep) { s.skipped++; return true; }
        // sampled sweep: the store must match live state, and stock must leave the skipped pair untouched
        if (TrackStore.owners[sl] != ops.owner(te)) { p2mismatch(s, "a bound entry's owner changed"); ops.update(te, p); return true; }
        if (Double.doubleToRawLongBits(TrackStore.xs[sl]) != Double.doubleToRawLongBits(ops.ex(te))
            || Double.doubleToRawLongBits(TrackStore.zs[sl]) != Double.doubleToRawLongBits(ops.ez(te))) {
            p2mismatch(s, "the stored position of a skipped entry is stale (a position write the barrier did not see)");
            ops.update(te, p);
            return true;
        }
        if (ops.seen(te, p)) { p2mismatch(s, "a skipped entry's watcher bit is clear but the player is in its watcher set"); ops.update(te, p); return true; }
        ops.update(te, p);
        s.checked++;
        if (ops.seen(te, p)) p2mismatch(s, "a skipped pair was added by stock");
        return true;
    }

    /**
     * A pass-2 pair of a residual site: in range by the stored position runs stock, out of range runs the residual copy (the
     * watcher bit does not decide anything here; it only answers the set's no-op adds and removes, which sampled sweeps check).
     */
    private static boolean residualP2(Site s, Object te, Object p, TrackOps ops, int sl, int f, boolean near) {
        if (shadowSweep && (f & TrackStore.NOSEEN) == 0 && TrackStore.seenBit(row, sl) != ops.seen(te, p)) {
            p2mismatch(s, "the watcher bit of an entry disagrees with its watcher set");
            s.called++;
            ops.update(te, p);
            return true;
        }
        if (near) { s.called++; ops.update(te, p); return true; }
        if (shadowSweep) {
            if (TrackStore.owners[sl] != ops.owner(te)) { p2mismatch(s, "a bound entry's owner changed"); s.called++; ops.update(te, p); return true; }
            if (Double.doubleToRawLongBits(TrackStore.xs[sl]) != Double.doubleToRawLongBits(ops.ex(te))
                || Double.doubleToRawLongBits(TrackStore.zs[sl]) != Double.doubleToRawLongBits(ops.ez(te))) {
                p2mismatch(s, "the stored position of a skipped entry is stale (a position write the barrier did not see)");
                s.called++;
                ops.update(te, p);
                return true;
            }
            s.checked++;
            if (ops.inRange(te, p)) {
                p2mismatch(s, "a pair the stored positions put out of range is in range by stock's own compare");
                s.called++;
                ops.update(te, p);
                return true;
            }
        }
        s.skipped++;
        s.far++;
        ops.far(te, p);
        return true;
    }

    private static void p2mismatch(Site s, String why) {
        s.shadow.mismatch(why);
        cur = null;
        TrackStore.stop("shadow mismatch: " + why);
    }

    private static boolean arm(Site s, Object first) {
        synchronized (s) {
            if (s.tried) return s.masked;
            s.tried = true;
            try {
                s.tracker = trackerClass(s, first);
                TrackOps full = armer.arm(s, s.tracker, s.lookup, false);
                s.residual = full.residual();
                s.ops = full;
                s.masked = true;
                s.state = "armed";
                Log.info("entity tracking: " + s.outer + " sweep armed on " + s.t + "." + s.u + ": " + s.detail);
                return true;
            } catch (Throwable e) {
                s.state = "stock";
                s.detail = String.valueOf(e.getMessage() != null ? e.getMessage() : e);
                Log.info("entity tracking: " + s.outer + " sweep stays stock: " + s.detail);
                if (s.ops == null && s.tracker != null) try {
                    s.ops = armer.arm(s, s.tracker, s.lookup, true);
                } catch (Throwable ignored) {
                    // forward() retries and reports
                }
                return false;
            }
        }
    }

    private static void stock(Site s, String why) {
        s.masked = false;
        s.state = "stock";
        s.detail = why;
        Log.say("entity tracking switched to stock: " + why);
    }

    private static Class<?> trackerClass(Site s, Object te) {
        String name = s.t.replace('/', '.');
        for (Class<?> c = te.getClass(); c != null; c = c.getSuperclass()) if (c.getName().equals(name)) return c;
        throw new IllegalStateException("entry " + te.getClass().getName() + " is not a " + name);
    }

    public static void detail(Site s, String d) { s.detail = d; }

    /**
     * The tracker class as defined (after every other transformer and mixin) failed the per-pair proof: every sweep over it
     * stays stock before its first sweep, so it is never masked (begin returns at once and update calls the update unchanged).
     */
    public static int refuse(String tracker, String why) {
        int n = 0;
        for (Site s : sites) {
            if (!s.t.equals(tracker)) continue;
            synchronized (s) {
                if (s.tried && !s.masked) continue;
                s.tried = true;
                s.masked = false;
                s.state = "stock";
                s.detail = why;
            }
            n++;
            Log.info("entity tracking: " + s.outer + " sweep stays stock: " + why);
        }
        return n;
    }

    private static void buffers(int count, Kernel k) {
        if (eb != null && count <= stride) return;
        int st = (Math.max(count, 1024) * 3 / 2 + 3) & ~3;

        if (pb == null) { pb = alloc(80, k); pa = address(pb, k); }
        eb = alloc(20L * st, k);
        ob = alloc(8L * ((st + 63) >>> 6), k);
        ea = address(eb, k);
        oa = address(ob, k);
        for (int i = 0; i < st; i++) eb.putInt((16 * st) + 4 * i, Integer.MAX_VALUE); // entity bound: infinity, so B alone decides
        pb.putInt(64, Integer.MAX_VALUE);
        stride = st;
    }

    private static ByteBuffer alloc(long bytes, Kernel k) {
        ByteBuffer b = ByteBuffer.allocateDirect((int) bytes);
        return b.order(ByteOrder.nativeOrder());
    }

    private static long address(ByteBuffer b, Kernel k) { return k.nativeMemory() ? Native.address(b) : 0; }

    public static List<Object> report() {
        List<Object> out = new ArrayList<Object>();
        for (Site s : sites) {
            out.add(Json.map("sweep", s.outer, "tracker", s.t.replace('/', '.') + "." + s.u + s.udesc, "state", s.shadow.disabled() ? "disabled by shadow" : s.state,
                "detail", s.detail, "sweeps", s.sweeps, "maskedSweeps", s.masks, "smallSweeps", s.small, "restedSweeps", s.rested, "fallbackSweeps", s.fallbacks,
                "pairs", s.pairs, "skippedPairs", s.skipped, "stockPairs", s.called, "shadowCheckedPairs", s.checked, "residual", s.residual, "residualPairs", s.far,
                "gatherNanos", s.gatherNs, "kernelNanos", s.kernelNs, "pass2", s.p2state));
        }
        if (TrackStore.ops != null) out.add(Json.map("store", TrackStore.report()));
        return out;
    }
}
