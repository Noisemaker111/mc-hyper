// Tickets that have run out (DistanceManager.purgeStaleTickets). The game goes through every ticket of every chunk each tick, though only a few kinds ever end; here the chunks that hold one with
// an end are kept apart. What has run out goes in the order the game's own walk over its table would meet it, by the same calls.
package net.minecraft.server.level;

import it.unimi.dsi.fastutil.longs.*;
import java.lang.invoke.*;
import java.util.*;
import mchyper.bridge.Tickets;
import net.minecraft.util.SortedArraySet;

public final class HyperTickets {
    /** The table's own parts: where a chunk is in it decides when the game comes to it. */
    private static final class Table {
        static final VarHandle KEYS, MASK, FILL, LEAST;
        static {
            try {
                MethodHandles.Lookup in = MethodHandles.privateLookupIn(Long2ObjectOpenHashMap.class, MethodHandles.lookup());
                KEYS = in.findVarHandle(Long2ObjectOpenHashMap.class, "key", long[].class);
                MASK = in.findVarHandle(Long2ObjectOpenHashMap.class, "mask", int.class);
                FILL = in.findVarHandle(Long2ObjectOpenHashMap.class, "maxFill", int.class);
                LEAST = in.findVarHandle(Long2ObjectOpenHashMap.class, "minN", int.class);
            } catch (ReflectiveOperationException e) { throw new ExceptionInInitializerError(e); }
        }
    }

    /** Chunks that hold a ticket with an end, each once. */
    private final LongOpenHashSet known = new LongOpenHashSet();
    private long[] chunks = new long[64];
    private int count;
    /** What runs out this tick: its place in the table above, its place in {@code out} below. */
    private long[] order = new long[16], out = new long[16];

    private HyperTickets() {}

    /** A chunk was given a ticket. */
    static void dated(DistanceManager d, long at, Ticket<?> t) {
        if (t.getType().timeout() == 0) return;
        HyperTickets h = (HyperTickets) d.mchyper$dated;
        if (h == null) d.mchyper$dated = h = new HyperTickets();
        if (!h.known.add(at)) return;
        if (h.count == h.chunks.length) h.chunks = Arrays.copyOf(h.chunks, h.count * 2);
        h.chunks[h.count++] = at;
    }

    /** Stands in for {@code purgeStaleTickets}; false, with nothing done, when the game must do it. */
    static boolean purge(DistanceManager d) {
        if (!Tickets.PART.on()) return false;
        HyperTickets h = (HyperTickets) d.mchyper$dated;
        if (h == null) d.mchyper$dated = h = new HyperTickets();
        return h.run(d);
    }

    private boolean run(DistanceManager d) {
        long now = d.ticketTickCounter + 1;
        Long2ObjectOpenHashMap<SortedArraySet<Ticket<?>>> all = d.tickets;
        int n = 0, empty = 0;
        long[] keys = null;
        int mask = 0;
        for (int i = count - 1; i >= 0; i--) {
            long at = chunks[i];
            SortedArraySet<Ticket<?>> s = all.get(at);
            boolean ends = false, over = false, whole = true;
            if (s != null) for (Ticket<?> t : s) {
                if (t.getType().timeout() != 0) ends = true;
                if (t.timedOut(now)) over = true; else whole = false;
            }
            if (!ends) {
                known.remove(at);
                chunks[i] = chunks[--count];
                continue;
            }
            if (!over) continue;
            if (keys == null) { keys = (long[]) Table.KEYS.get(all); mask = (int) Table.MASK.get(all); }
            int slot = mask + 1; // the chunk at 0 0 has a place of its own, which comes first
            if (at != 0) {
                long m = at * -7046029254386353131L;
                m ^= m >>> 32;
                slot = (int) (m ^ m >>> 16) & mask;
                while (keys[slot] != at) slot = slot + 1 & mask;
            }
            if (whole) {
                empty++;
                // taking a chunk out moves those after it back; where that goes round the table's end, the game meets some of them later than their place
                if (at != 0) { int k = slot; while (k <= mask && keys[k] != 0) k++; if (k > mask && keys[0] != 0) { Tickets.PART.fallback(); return false; } }
            }
            if (n == out.length) { out = Arrays.copyOf(out, n * 2); order = Arrays.copyOf(order, n * 2); }
            out[n] = at;
            order[n] = (long) slot << 32 | n;
            n++;
        }
        // the game's walk never makes the table smaller, an ordinary removal does
        if (empty > 0 && mask + 1 > 16 && mask + 1 > (int) Table.LEAST.get(all) && all.size() - empty < (int) Table.FILL.get(all) / 4) { Tickets.PART.fallback(); return false; }
        Arrays.sort(order, 0, n);
        if (Tickets.PART.sample() && !same(all, now, n)) return false;
        d.ticketTickCounter = now;
        for (int i = n - 1; i >= 0; i--) {
            long at = out[(int) order[i]];
            SortedArraySet<Ticket<?>> s = all.get(at);
            for (Iterator<Ticket<?>> t = s.iterator(); t.hasNext(); ) {
                Ticket<?> one = t.next();
                if (!one.timedOut(now)) continue;
                t.remove();
                d.tickingTicketsTracker.removeTicket(at, one);
            }
            d.ticketTracker.update(at, DistanceManager.mchyper$open$getTicketLevelAt(s), false);
            if (s.isEmpty()) all.remove(at);
        }
        return true;
    }

    /** Whether the game's walk would meet the same chunks in the same order. */
    private boolean same(Long2ObjectOpenHashMap<SortedArraySet<Ticket<?>>> all, long now, int n) {
        int i = n;
        for (Long2ObjectMap.Entry<SortedArraySet<Ticket<?>>> e : all.long2ObjectEntrySet()) {
            boolean over = false;
            for (Ticket<?> t : e.getValue()) over |= t.timedOut(now);
            if (over && (--i < 0 || out[(int) order[i]] != e.getLongKey())) { i = -1; break; }
        }
        Tickets.PART.verified();
        if (i == 0) return true;
        Tickets.PART.mismatch("other tickets have run out than the " + n + " chunks known to hold one that does");
        return false;
    }
}
