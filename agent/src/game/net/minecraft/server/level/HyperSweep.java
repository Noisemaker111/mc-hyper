// Who sees whom, for one level: each time a player moves the game asks every tracked entity whether that player starts or stops seeing it. The
// answers' inputs are kept in columns as they change, Blood marks the entities whose answer changed, and the game's own loop gets only those.
package net.minecraft.server.level;

import java.lang.invoke.*;
import java.nio.ByteBuffer;
import java.util.*;
import it.unimi.dsi.fastutil.longs.*;
import mchyper.bridge.*;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.phys.Vec3;

/**
 * A pair is left out only when the game's updatePlayer would change nothing: the player is in the entity's watcher set exactly when it
 * should be. An entity whose class answers for itself (its own position, chunk, riders or broadcastToPlayer: every player does) or that
 * carries riders is always handed to the game. When anything changes while the loop runs (a pairing told a mod, which moved something),
 * the rest is marked again before the loop goes on.
 */
public final class HyperSweep implements Sweeps.Watch {
    private static final int X = 0, Z = 1, RANGE = 2, CX = 3, CZ = 4, REST = 1024;
    private static final MethodHandles.Lookup LOOKUP = MethodHandles.lookup();

    /** Whether everything updatePlayer asks this class of entity is answered by Entity itself. */
    private static final ClassValue<Boolean> PLAIN = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) {
            try {
                return !ServerPlayer.class.isAssignableFrom(c) && own(c, "position", Vec3.class) && own(c, "chunkPosition", ChunkPos.class)
                    && own(c, "getPassengers", List.class) && own(c, "getIndirectPassengers", Iterable.class) && own(c, "broadcastToPlayer", boolean.class, ServerPlayer.class);
            } catch (Throwable t) { return false; }
        }
        private boolean own(Class<?> c, String name, Class<?> result, Class<?>... args) throws Exception {
            return LOOKUP.revealDirect(LOOKUP.findVirtual(c, name, MethodType.methodType(result, args))).getDeclaringClass() == Entity.class;
        }
    };

    private final ChunkMap map;
    private final Thread thread = Thread.currentThread();

    // one row an entity
    private ChunkMap.TrackedEntity[] entries = new ChunkMap.TrackedEntity[0];
    private int[] free = new int[0], ranges = new int[0];
    private boolean[] plain = new boolean[0], kept = new boolean[0];
    private int cap, used, freed;
    private ByteBuffer cols, force, need;
    private long colsAt, forceAt, needAt;
    private long[] bits = new long[0];

    // what each range means after the server's own scaling
    private int[] range = new int[8], scaled = new int[8];
    private int rangeCount;

    // one set of watcher bits a connection
    private static final class Watcher { ByteBuffer seen; long at; }
    private final IdentityHashMap<Object, Watcher> watchers = new IdentityHashMap<Object, Watcher>();

    private ByteBuffer pending = Sweeps.room(8 * 64), mark = Sweeps.room(8 * 128);
    private long pendingAt = Sweeps.address(pending), markAt = Sweeps.address(mark);

    // the order the map gave its entities last time, and their rows
    private ChunkMap.TrackedEntity[] order = new ChunkMap.TrackedEntity[0];
    private int[] rows = new int[0];

    private int version, unknown = Sweeps.unknown, sweeps;
    /** The watcher set of the entity the game's loop has now: a change of it is that entity's own answer and moves no other. */
    private Object current;
    private boolean currentChanged, checking;

    private HyperSweep(ChunkMap map) { this.map = map; }

    /** The game's iterator over the tracked entities, or one over those of them this player's move can change. */
    static Iterator<?> sweep(Iterator<?> all, ChunkMap map, ServerPlayer p) {
        if (!Sweeps.on() || map.entityMap.size() < Sweeps.FEWEST) return all;
        HyperSweep s = (HyperSweep) map.mchyper$sweep;
        if (s == null) map.mchyper$sweep = s = new HyperSweep(map);
        if (Thread.currentThread() != s.thread) return all;
        if ((++s.sweeps & (REST - 1)) == 0) s.tidy();
        s.version++; // a sweep this one interrupts marks its rest again
        return s.new Walk(all, p, Sweeps.sample());
    }

    private final class Walk implements Iterator<Object> {
        private final Iterator<?> all;
        private final ServerPlayer player;
        private final boolean sampled;
        private boolean stock;      // the rest of this sweep is the game's
        private int i, at;
        private ChunkMap.TrackedEntity next;

        Walk(Iterator<?> all, ServerPlayer player, boolean sampled) {
            this.all = all;
            this.player = player;
            this.sampled = sampled;
            again();
        }

        private void again() {
            if (!stock && !(Sweeps.on() && marks(player))) { stock = true; Sweeps.fallback(); }
            at = version;
        }

        @Override public boolean hasNext() {
            if (next != null) return true;
            if (checking && currentChanged) Sweeps.mismatch("the game changed who sees an entity that was marked unchanged");
            checking = false;
            current = null;
            while (all.hasNext()) {
                ChunkMap.TrackedEntity te = (ChunkMap.TrackedEntity) all.next();
                if (!stock) {
                    int r = i < order.length && order[i] == te ? rows[i] : place(te, i);
                    i++;
                    if (version != at || Sweeps.unknown != unknown) again();
                    if (!stock && (bits[r >>> 6] >>> r & 1) == 0) {
                        if (!sampled) continue;
                        String stale = stale(te, r);
                        if (stale != null) { Sweeps.mismatch(stale); stock = true; }
                        else checking = true;
                    }
                }
                current = te.seenBy;
                currentChanged = false;
                next = te;
                return true;
            }
            if (sampled && !stock) Sweeps.verified();
            return false;
        }

        @Override public Object next() {
            if (!hasNext()) throw new NoSuchElementException();
            Object te = next;
            next = null;
            return te;
        }
    }

    // ---- marking ----

    private boolean marks(ServerPlayer p) {
        if (Sweeps.unknown != unknown) resync();
        ChunkTrackingView v = p.getChunkTrackingView();
        int vx = 0, vz = 0, view = -1, waits = 0;
        if (v instanceof ChunkTrackingView.Positioned) {
            ChunkTrackingView.Positioned at = (ChunkTrackingView.Positioned) v;
            vx = at.center().x;
            vz = at.center().z;
            view = at.viewDistance();
        } else if (v != ChunkTrackingView.EMPTY) return false;
        if (view > 256 || p.connection == null) return false;
        if (view >= 0) {
            LongSet s = p.connection.chunkSender.pendingChunks;
            int n = s.size();
            if (n > 0) {
                if (n * 8 > pending.capacity()) { pending = Sweeps.room(n * 16); pendingAt = Sweeps.address(pending); }
                for (LongIterator i = s.iterator(); i.hasNext() && waits < n; ) pending.putLong(waits++ * 8, i.nextLong());
                int words = ((2 * view + 3) * (2 * view + 3) + 63) >>> 6;
                if (words * 8 > mark.capacity()) { mark = Sweeps.room(words * 8); markAt = Sweeps.address(mark); }
            }
        }
        for (int i = 0; i < rangeCount; i++) {
            int now = scale(range[i]);
            if (now == scaled[i]) continue;
            scaled[i] = now;
            for (int r = 0; r < used; r++) if (entries[r] != null && ranges[r] == i) put(RANGE, r, now);
        }
        int words = (used + 63) >>> 6;
        if (words == 0) return true;
        Vec3 at = p.position();
        long n = SweepNative.need(at.x, at.z, map.getPlayerViewDistance(p) * 16, vx, vz, view, colsAt, 5L * cap, cap, watcher(p.connection).at, words, forceAt, words,
            pendingAt, waits, markAt, mark.capacity() >>> 3, needAt, words);
        if (n <= 0) { Sweeps.mismatch("the sweep stopped in Blood"); return false; }
        for (int w = 0; w < words; w++) bits[w] = need.getLong(w * 8);
        return true;
    }

    private int scale(int blocks) { return map.level.getServer().getScaledTrackingDistance(blocks); }

    private Watcher watcher(Object connection) {
        Watcher w = watchers.get(connection);
        if (w == null) {
            watchers.put(connection, w = new Watcher());
            w.seen = Sweeps.room(cap >>> 3);
            w.at = Sweeps.address(w.seen);
        }
        return w;
    }

    private void put(int column, int row, double value) { cols.putDouble((column * cap + row) * 8, value); }

    private double get(int column, int row) { return cols.getDouble((column * cap + row) * 8); }

    private static void bit(ByteBuffer b, int row, boolean on) {
        int at = (row >>> 6) * 8;
        long m = 1L << row, v = b.getLong(at);
        b.putLong(at, on ? v | m : v & ~m);
    }

    // ---- rows ----

    private int place(ChunkMap.TrackedEntity te, int i) {
        int r = te.mchyper$row - 1;
        if (r < 0 || r >= used || entries[r] != te) r = bind(te);
        if (i >= order.length) {
            order = Arrays.copyOf(order, Math.max(256, i * 2));
            rows = Arrays.copyOf(rows, order.length);
        }
        order[i] = te;
        rows[i] = r;
        return r;
    }

    private int bind(ChunkMap.TrackedEntity te) {
        Entity e = te.entity;
        if (e.mchyper$at != null) ((HyperSweep) e.mchyper$at).release(e.mchyper$row); // tracked before, by another entry or level
        if (freed == 0 && used == cap) grow();
        int r = freed > 0 ? free[--freed] : used++;
        entries[r] = te;
        te.mchyper$row = r + 1;
        int k = 0;
        while (k < rangeCount && range[k] != te.range) k++;
        if (k == rangeCount) {
            if (k == range.length) { range = Arrays.copyOf(range, k * 2); scaled = Arrays.copyOf(scaled, k * 2); }
            range[k] = te.range;
            scaled[k] = scale(te.range);
            rangeCount++;
        }
        ranges[r] = k;
        put(RANGE, r, scaled[k]);
        plain[r] = PLAIN.get(e.getClass()) && (Object) te.seenBy instanceof SeenSet;
        e.mchyper$row = r;
        e.mchyper$at = this;
        read(e, r);
        watchers(te, r);
        version++;
        return r;
    }

    private void watchers(ChunkMap.TrackedEntity te, int r) {
        for (Watcher w : watchers.values()) bit(w.seen, r, false);
        if (!((Object) te.seenBy instanceof SeenSet)) return;
        SeenSet<?> s = (SeenSet<?>) (Object) te.seenBy;
        s.watch = this;
        s.row = r;
        for (Object key : s) bit(watcher(key).seen, r, true);
    }

    private void read(Entity e, int r) {
        Vec3 p = e.position();
        ChunkPos c = e.chunkPosition();
        put(X, r, p.x);
        put(Z, r, p.z);
        put(CX, r, c.x);
        put(CZ, r, c.z);
        bit(force, r, !plain[r] || !e.getPassengers().isEmpty());
    }

    private void release(int r) {
        ChunkMap.TrackedEntity te = entries[r];
        te.mchyper$row = 0;
        te.entity.mchyper$at = null;
        if ((Object) te.seenBy instanceof SeenSet) ((SeenSet<?>) (Object) te.seenBy).watch = null;
        entries[r] = null;
        put(X, r, Double.NaN);
        bit(force, r, false);
        for (Watcher w : watchers.values()) bit(w.seen, r, false);
        free[freed++] = r;
        version++;
    }

    private void grow() {
        int n = Math.max(1024, cap * 2);
        ByteBuffer c = Sweeps.room(5 * n * 8), f = Sweeps.room(n >>> 3);
        for (int k = 0; k < 5; k++) for (int r = 0; r < n; r++) c.putDouble((k * n + r) * 8, r < cap ? get(k, r) : Double.NaN);
        copy(force, f);
        for (Watcher w : watchers.values()) {
            ByteBuffer s = Sweeps.room(n >>> 3);
            copy(w.seen, s);
            w.seen = s;
            w.at = Sweeps.address(s);
        }
        cols = c;
        force = f;
        need = Sweeps.room(n >>> 3);
        colsAt = Sweeps.address(cols);
        forceAt = Sweeps.address(force);
        needAt = Sweeps.address(need);
        bits = Arrays.copyOf(bits, n >>> 6);
        entries = Arrays.copyOf(entries, n);
        free = Arrays.copyOf(free, n);
        ranges = Arrays.copyOf(ranges, n);
        plain = Arrays.copyOf(plain, n);
        kept = new boolean[n];
        cap = n;
    }

    private static void copy(ByteBuffer from, ByteBuffer to) {
        if (from != null) for (int i = 0; i < from.capacity(); i += 8) to.putLong(i, from.getLong(i));
    }

    /** Lets go of entities the game no longer tracks and of connections that see nothing. */
    private void tidy() {
        Arrays.fill(kept, false);
        for (ChunkMap.TrackedEntity te : map.entityMap.values()) {
            int r = te.mchyper$row - 1;
            if (r >= 0 && r < used && entries[r] == te) kept[r] = true;
        }
        for (int r = 0; r < used; r++) if (entries[r] != null && !kept[r]) release(r);
        Arrays.fill(order, null);
        for (Iterator<Watcher> i = watchers.values().iterator(); i.hasNext(); ) {
            ByteBuffer s = i.next().seen;
            long any = 0;
            for (int b = 0; b < s.capacity(); b += 8) any |= s.getLong(b);
            if (any == 0) i.remove();
        }
    }

    private void resync() {
        unknown = Sweeps.unknown;
        for (int r = 0; r < used; r++) if (entries[r] != null) {
            read(entries[r].entity, r);
            watchers(entries[r], r);
        }
        version++;
    }

    /** What a sampled sweep finds different between a row and the game's own objects. */
    private String stale(ChunkMap.TrackedEntity te, int r) {
        Entity e = te.entity;
        if (e.mchyper$at != this || e.mchyper$row != r) return "an entity's row is another's";
        if (Double.compare(get(X, r), e.position().x) != 0 || Double.compare(get(Z, r), e.position().z) != 0) return "an entity moved unseen";
        if (get(CX, r) != e.chunkPosition().x || get(CZ, r) != e.chunkPosition().z) return "an entity changed chunk unseen";
        if (!e.getPassengers().isEmpty()) return "an entity took a rider unseen";
        if (get(RANGE, r) != scale(te.range)) return "an entity's range changed unseen";
        return null;
    }

    // ---- told of changes ----

    @Override public void touched(Object entity) {
        if (Thread.currentThread() != thread) { Sweeps.changedSomewhere(); return; }
        Entity e = (Entity) entity;
        read(e, e.mchyper$row);
        version++;
    }

    @Override public void changed(SeenSet<?> set, Object key, boolean added) {
        if (Thread.currentThread() != thread) { Sweeps.changedSomewhere(); return; }
        bit(watcher(key).seen, set.row, added);
        if (set == current) currentChanged = true;
        else version++;
    }

    @Override public void cleared(SeenSet<?> set) {
        if (Thread.currentThread() != thread) { Sweeps.changedSomewhere(); return; }
        for (Watcher w : watchers.values()) bit(w.seen, set.row, false);
        if (set == current) currentChanged = true;
        else version++;
    }
}
