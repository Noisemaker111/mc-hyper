// One level's entities as a search for "who is in this box" needs them: every box in Blood's memory, in the game's own order (blood-dropin/near.blood).
// Blood answers with the entities whose box touches; what else the asker wants of them is asked by the game's own code, in the same order.
package net.minecraft.world.level.entity;

import java.nio.*;
import java.util.*;
import mchyper.bridge.*;
import net.minecraft.util.AbortableIterationConsumer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.phys.AABB;

public final class HyperNear implements Nears.Watch {
    private static final int ROWS = 16, WIDE = 4096;

    /** A section's chain of blocks. */
    private static final class Seat {
        long key;
        int first = -1, last = -1, used, live;
    }

    /** Which kinds of entity a class covers, as bits. */
    private static final class Mask {
        final ByteBuffer bits;
        final long at;
        boolean any;
        Mask(int kinds) { bits = Moves.room(Math.max(1, (kinds + 63) / 64) * 8); at = Moves.address(bits); }
    }

    private final EntitySectionStorage<Entity> of;
    private final Thread owner = Thread.currentThread();
    private volatile boolean dead;
    private final IdentityHashMap<Object, Seat> seats = new IdentityHashMap<>();
    private final IdentityHashMap<Class<?>, Integer> kindOf = new IdentityHashMap<>();
    private final ArrayList<Class<?>> kinds = new ArrayList<>();
    /** By class, or by HyperKinds. */
    private final IdentityHashMap<Object, Mask> masks = new IdentityHashMap<>();
    private int slots = 1024, filled, blocks = 256, taken;
    private int[] free = new int[64];
    private int frees;
    private Entity[] entities = new Entity[blocks * ROWS];
    private ByteBuffer keys, firsts, heads, boxes, kind, out;
    private long keysAt, firstsAt, headsAt, boxesAt, kindAt, outAt;
    /** Entities found by searches still being answered: one asked for inside another's answer goes above it. */
    private Entity[] found = new Entity[256];
    private int top;

    private HyperNear(EntitySectionStorage<Entity> of) {
        this.of = of;
        table(slots);
        grow(blocks);
    }

    // ---- the search ----

    /** Stands in for both of the storage's {@code getEntities}; false when the game must answer. {@code type} is null when any entity will do. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    static boolean search(EntitySectionStorage s, EntityTypeTest type, AABB b, AbortableIterationConsumer to) {
        if (!Nears.PART.on()) return false;
        HyperNear n = (HyperNear) s.mchyper$near;
        if (n == null) {
            if (!Moves.own("net/minecraft/world/level/entity/EntitySection")) { Nears.PART.refuse("a section's add and remove are not the game's own"); return false; }
            n = new HyperNear(s);
            s.mchyper$near = n;
            for (it.unimi.dsi.fastutil.longs.Long2ObjectMap.Entry<EntitySection<Entity>> e : ((EntitySectionStorage<Entity>) s).sections.long2ObjectEntrySet()) n.section(e.getLongKey(), e.getValue());
        }
        return n.answer(type, b, to);
    }

    private static int at(double v) { int i = (int) v; return (v < i ? i - 1 : i) >> 4; }

    @SuppressWarnings({"unchecked", "rawtypes"})
    private boolean answer(EntityTypeTest type, AABB b, AbortableIterationConsumer to) {
        if (dead || Thread.currentThread() != owner) { Nears.PART.fallback(); return false; }
        int x0 = at(b.minX - 2), y0 = at(b.minY - 4), z0 = at(b.minZ - 2), x1 = at(b.maxX + 2), y1 = at(b.maxY), z1 = at(b.maxZ + 2);
        if ((x1 - (long) x0 + 1) * (y1 - (long) y0 + 1) > WIDE || (x1 - (long) x0 + 1) * (y1 - (long) y0 + 1) * (z1 - (long) z0 + 1) > WIDE) { Nears.PART.fallback(); return false; }
        boolean check = Nears.PART.sample();
        long want = 0, words = 0;
        if (type != null) {
            Class<?> c = type.getBaseClass();
            if (!Entity.class.isAssignableFrom(c)) { Nears.PART.fallback(); return false; }
            if (c != Entity.class) {
                Mask m = mask(type instanceof HyperKinds ? type : c);
                if (!m.any && !check) return true; // nothing of the kind has been here
                want = m.at;
                words = m.bits.capacity() / 8;
            }
        }
        int n = (int) NearNative.find(keysAt, slots, firstsAt, slots, headsAt, blocks * 2L, boxesAt, blocks * 96L, kindAt, (long) blocks * ROWS, want, words, b.minX, b.minY, b.minZ, b.maxX, b.maxY, b.maxZ, x0, y0, z0, x1, y1, z1, outAt, (long) blocks * ROWS) - 1;
        if (n < 0) { Nears.PART.fallback(); return false; }
        int from = top, end = from;
        if (from + n > found.length) found = Arrays.copyOf(found, Math.max(from + n, found.length * 2));
        for (int i = 0; i < n; i++) {
            Entity e = entities[out.getInt(i * 4)];
            if (type == null || type.tryCast(e) != null) found[end++] = e;
        }
        if (check && !same(type, b, from, end)) { dead = true; return false; }
        top = end;
        try {
            for (int i = from; i < end; i++) if (to.accept(type == null ? found[i] : type.tryCast(found[i])).shouldAbort()) break;
        } finally {
            Arrays.fill(found, from, end, null);
            top = from;
        }
        return true;
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    private boolean same(EntityTypeTest type, AABB b, int from, int end) {
        ArrayList<Object> want = new ArrayList<>();
        AbortableIterationConsumer all = e -> { want.add(e); return AbortableIterationConsumer.Continuation.CONTINUE; };
        if (type == null) of.mchyper$inBox(b, all);
        else ((EntitySectionStorage) of).mchyper$ofType(type, b, all);
        Nears.PART.verified();
        boolean same = want.size() == end - from;
        for (int i = 0; same && i < want.size(); i++) same = want.get(i) == found[from + i];
        if (!same) Nears.PART.mismatch(want.size() + " entities in the box at " + b.minX + " " + b.minY + " " + b.minZ + " in the game, " + (end - from) + " found");
        return same;
    }

    private Mask mask(Object of) {
        Mask m = masks.get(of);
        if (m != null) return m;
        m = new Mask(kinds.size());
        for (int i = 0; i < kinds.size(); i++) if (of instanceof HyperKinds ? ((HyperKinds) of).takes(kinds.get(i)) : ((Class<?>) of).isAssignableFrom(kinds.get(i))) {
            m.bits.putLong(i / 64 * 8, m.bits.getLong(i / 64 * 8) | 1L << i);
            m.any = true;
        }
        masks.put(of, m);
        return m;
    }

    // ---- who cannot be on screen (client/renderer/culling/HyperCull) ----

    /** The view the bits in {@code hid} are for: whose planes, from where. A row whose box changes since loses its bit, and the game judges it. */
    private Object view;
    private double viewX, viewY, viewZ;
    private ByteBuffer hid, planes;
    private long hidAt, planesAt;
    /** By row: 1 when its class and its renderer leave the question to the game's own code, 2 when not, 0 before anyone looked. */
    private byte[] fit = new byte[0];

    /** Whether this view has not been looked at yet. */
    public boolean looks(Object view, double x, double y, double z) { return this.view != view || viewX != x || viewY != y || viewZ != z; }

    /** Looks at every box; false when the game must judge them. */
    public boolean look(Object view, double[] of, double x, double y, double z, double grow) {
        this.view = null;
        if (away()) return false;
        if (planes == null) planesAt = Moves.address(planes = Moves.room(of.length * 8));
        if (hid == null || hid.capacity() < blocks * 4) {
            hidAt = Moves.address(hid = Moves.room(blocks * 4));
            fit = Arrays.copyOf(fit, blocks * ROWS);
        }
        for (int i = 0; i < of.length; i++) planes.putDouble(i * 8, of[i]);
        if (VisibleNative.hidden(boxesAt, taken * 96L, planesAt, of.length, x, y, z, grow, hidAt, taken) != taken + 1L) return false;
        viewX = x;
        viewY = y;
        viewZ = z;
        this.view = view;
        return true;
    }

    public boolean hides(Entity e) {
        int row = e.mchyper$seatRow;
        return !dead && (hid.getInt(row / ROWS * 4) >> row % ROWS & 1) != 0;
    }

    public int fit(Entity e) { return fit[e.mchyper$seatRow]; }

    public void fits(Entity e, int how) { fit[e.mchyper$seatRow] = (byte) how; }

    // ---- what the game tells ----

    /** Anything this cannot follow (another thread's hand, one entity in two sections) leaves this level's searches to the game for good. */
    private boolean lost(boolean how, String why) {
        if (!how) return dead;
        if (!dead) { dead = true; Nears.PART.fallback(); System.getLogger("mc-hyper").log(System.Logger.Level.DEBUG, why); }
        return true;
    }

    private boolean away() { return dead || lost(Thread.currentThread() != owner, "entities changed on another thread"); }

    /** A section the storage has just made. */
    @Override public void made(long key, Object section) { section(key, (EntitySection<?>) section); }

    private void section(long key, EntitySection<?> s) {
        if (away()) return;
        Seat t = new Seat();
        t.key = key;
        seats.put(s, t);
        s.mchyper$seat = this;
        s.getEntities().forEach(e -> added(s, e));
    }

    @Override public void added(Object section, Object entity) {
        if (away()) return;
        Seat t = seats.get(section);
        if (lost(t == null || !(entity instanceof Entity) || ((Entity) entity).mchyper$near != null, "an entity is in two sections")) return;
        Entity e = (Entity) entity;
        if (t.first < 0) {
            t.first = t.last = block();
            open(t.first, ((EntitySection<?>) section).getStatus());
            place(t);
        } else if (t.used == ROWS) {
            if (!pack(t)) {
                int b = block();
                heads.putInt(b * 8 + 4, heads.getInt(t.first * 8 + 4));
                heads.putInt(t.last * 8, b);
                t.last = b;
                t.used = 0;
            }
        }
        Integer k = kindOf.get(e.getClass());
        if (k == null) {
            kindOf.put(e.getClass(), k = kinds.size());
            kinds.add(e.getClass());
            masks.clear();
        }
        int row = t.last * ROWS + t.used++;
        t.live++;
        entities[row] = e;
        kind.putInt(row * 4, k);
        if (row < fit.length) fit[row] = 0;
        e.mchyper$near = this;
        e.mchyper$seatRow = row;
        write(row, e.getBoundingBox());
    }

    @Override public void removed(Object section, Object entity) {
        if (away()) return;
        Seat t = seats.get(section);
        Entity e = (Entity) entity;
        if (lost(t == null || e.mchyper$near != this, "an entity left a section it was not in")) return;
        int row = e.mchyper$seatRow;
        entities[row] = null;
        boxes.putDouble(place(row), Double.NaN);
        e.mchyper$near = null;
        if (--t.live > 0) return;
        for (int b = heads.getInt(t.first * 8); b >= 0; ) { int next = heads.getInt(b * 8); free(b); b = next; }
        heads.putInt(t.first * 8, -1);
        t.last = t.first;
        t.used = 0;
    }

    @Override public void box(Object entity) {
        if (away()) return;
        Entity e = (Entity) entity;
        write(e.mchyper$seatRow, e.getBoundingBox());
    }

    @Override public void status(Object section) {
        if (away()) return;
        Seat t = seats.get(section);
        if (lost(t == null, "a section without a seat")) return;
        for (int b = t.first; b >= 0; b = heads.getInt(b * 8)) open(b, ((EntitySection<?>) section).getStatus());
    }

    @Override public void gone(long key) {
        if (away()) return;
        EntitySection<Entity> s = of.sections.get(key);
        Seat t = s == null ? null : seats.remove(s);
        if (t == null) return;
        s.mchyper$seat = null;
        s.getEntities().forEach(e -> { if (e.mchyper$near == this) { entities[e.mchyper$seatRow] = null; e.mchyper$near = null; } });
        if (t.first < 0) return;
        firsts.putInt(slot(key) * 4, -1);
        for (int b = t.first; b >= 0; ) { int next = heads.getInt(b * 8); free(b); b = next; }
    }

    // ---- Blood's memory ----

    /** The byte of a row's low x; its five other numbers follow a block's width apart. */
    private static int place(int row) { return (row / ROWS * 96 + row % ROWS) * 8; }

    private void write(int row, AABB b) {
        int p = place(row);
        if (view != null) hid.putInt(row / ROWS * 4, hid.getInt(row / ROWS * 4) & ~(1 << row % ROWS));
        boxes.putDouble(p, b.minX).putDouble(p + 128, b.minY).putDouble(p + 256, b.minZ).putDouble(p + 384, b.maxX).putDouble(p + 512, b.maxY).putDouble(p + 640, b.maxZ);
    }

    private void open(int block, Visibility v) { heads.putInt(block * 8 + 4, v.isAccessible() ? 1 : 0); }

    private int block() {
        int b = frees > 0 ? free[--frees] : taken++;
        if (b >= blocks) grow(blocks * 2);
        for (int i = 0; i < ROWS; i++) boxes.putDouble((b * 96 + i) * 8, Double.NaN);
        heads.putInt(b * 8, -1);
        return b;
    }

    private void free(int b) {
        if (frees == free.length) free = Arrays.copyOf(free, frees * 2);
        for (int i = 0; i < ROWS; i++) entities[b * ROWS + i] = null;
        free[frees++] = b;
    }

    /** Closes the gaps left by entities that went, when that frees at least a block. */
    private boolean pack(Seat t) {
        int count = 0;
        for (int b = t.first; b >= 0; b = heads.getInt(b * 8)) count++;
        if (count * ROWS - t.live < ROWS) return count == 1 && t.live < ROWS && close(t);
        return close(t);
    }

    private boolean close(Seat t) {
        int to = t.first, n = 0;
        for (int b = t.first; b >= 0; b = heads.getInt(b * 8)) for (int i = 0; i < ROWS; i++) {
            Entity e = entities[b * ROWS + i];
            if (e == null) continue;
            if (n == ROWS) { to = heads.getInt(to * 8); n = 0; }
            int row = to * ROWS + n++, was = b * ROWS + i;
            if (row == was) continue;
            entities[was] = null;
            boxes.putDouble(place(was), Double.NaN);
            entities[row] = e;
            kind.putInt(row * 4, kind.getInt(was * 4));
            e.mchyper$seatRow = row;
            if (row < fit.length) fit[row] = 0;
            write(row, e.getBoundingBox());
        }
        for (int b = heads.getInt(to * 8); b >= 0; ) { int next = heads.getInt(b * 8); free(b); b = next; }
        heads.putInt(to * 8, -1);
        t.last = to;
        t.used = n;
        return n < ROWS;
    }

    private int slot(long key) {
        long s = NearNative.slot(keysAt, slots, firstsAt, slots, key) - 1;
        if (s < 0) throw new IllegalStateException("no place for a section");
        return (int) s;
    }

    private void place(Seat t) {
        if (filled * 2 >= slots) {
            int n = 0;
            for (Seat s : seats.values()) if (s.first >= 0) n++;
            table(n * 4 > slots ? slots * 2 : slots);
            for (Seat s : seats.values()) if (s.first >= 0 && s != t) put(s);
        }
        put(t);
    }

    private void put(Seat t) {
        int s = slot(t.key);
        if (firsts.getInt(s * 4) == 0) filled++;
        keys.putLong(s * 8, t.key);
        firsts.putInt(s * 4, t.first + 1);
    }

    private void table(int n) {
        slots = n;
        filled = 0;
        keys = Moves.room(n * 8); keysAt = Moves.address(keys);
        firsts = Moves.room(n * 4); firstsAt = Moves.address(firsts);
    }

    private void grow(int n) {
        blocks = n;
        view = null;
        entities = Arrays.copyOf(entities, n * ROWS);
        heads = more(heads, n * 8); headsAt = Moves.address(heads);
        boxes = more(boxes, n * 768); boxesAt = Moves.address(boxes);
        kind = more(kind, n * ROWS * 4); kindAt = Moves.address(kind);
        out = Moves.room(n * ROWS * 4); outAt = Moves.address(out);
    }

    private static ByteBuffer more(ByteBuffer had, int bytes) {
        ByteBuffer b = Moves.room(bytes);
        if (had != null) { b.put(had.duplicate().order(had.order())); b.clear(); }
        return b;
    }
}
