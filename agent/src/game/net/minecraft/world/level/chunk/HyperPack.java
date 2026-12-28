// A chunk section made ready to be saved (PalettedContainer.pack): Blood numbers its blocks in the order they come and packs the numbers
// (blood-dropin/pack.blood); the game says which block each number is and how wide a number is to be.
package net.minecraft.world.level.chunk;

import java.nio.*;
import java.util.*;
import java.util.stream.LongStream;
import mchyper.bridge.*;
import net.minecraft.core.IdMap;
import net.minecraft.util.BitStorage;

public final class HyperPack {
    private static final int CELLS = 4096, WORDS = CELLS;
    /** A server may save on several threads. */
    private static final ThreadLocal<HyperPack> MINE = ThreadLocal.withInitial(HyperPack::new);

    private final ByteBuffer rawB = Moves.room(WORDS * 8), orderB = Moves.room(CELLS * 4), idsB = Moves.room(CELLS * 2), outB = Moves.room(WORDS * 8);
    private final LongBuffer raw = rawB.asLongBuffer(), out = outB.asLongBuffer();
    private final IntBuffer order = orderB.asIntBuffer();
    private final long rawAt = Moves.address(rawB), orderAt = Moves.address(orderB), idsAt = Moves.address(idsB), outAt = Moves.address(outB);
    private ByteBuffer seenB;
    private long seenAt;
    private int seen;

    private static final long[] NONE = new long[0];
    /** Set while the game's own packing is wanted, to compare with. */
    private boolean stock;

    /** Whether this thread's containers are packed by the game itself until it is told otherwise. */
    public static void stock(boolean on) { MINE.get().stock = on; }

    /** What the container's own {@code pack} answers, or null when the game must do it. */
    static <T> PalettedContainerRO.PackedData<T> pack(PalettedContainer<T> of, IdMap<T> ids, PalettedContainer.Strategy how) {
        if (!Packs.PART.on() || MINE.get().stock) return null;
        ArrayList<T> entries = new ArrayList<>();
        long[] words = pack(of, ids, how, entries);
        if (words == null) return null;
        PalettedContainerRO.PackedData<T> got = new PalettedContainerRO.PackedData<>(entries, words.length == 0 ? Optional.empty() : Optional.of(Arrays.stream(words)));
        if (!Packs.PART.sample()) return got;
        PalettedContainerRO.PackedData<T> want = of.mchyper$pack(ids, how);
        Packs.PART.verified();
        long[] theirs = want.storage().map(LongStream::toArray).orElse(null); // a stream is read once: what is handed on is made again
        if (!same(got.paletteEntries(), want.paletteEntries()) || !Arrays.equals(words, theirs == null ? NONE : theirs)) Packs.PART.mismatch("a section of " + want.paletteEntries().size() + " kinds came out of Blood as " + got.paletteEntries().size());
        return new PalettedContainerRO.PackedData<>(want.paletteEntries(), theirs == null ? Optional.empty() : Optional.of(Arrays.stream(theirs)));
    }

    /** Puts a container's kinds in {@code entries} and answers its packed words, none when it is all one kind; null when the game must do it. Its caller has asked {@link Packs#PART}, and compares. */
    public static <T> long[] pack(PalettedContainer<T> of, IdMap<T> ids, PalettedContainer.Strategy how, ArrayList<T> entries) {
        of.acquire();
        try {
            BitStorage s = of.data.storage();
            Palette<T> palette = of.data.palette();
            int cells = how.size(), width = s.getBits();
            if (s.getSize() != cells || cells > CELLS || width > 24) { Packs.PART.fallback(); return null; }
            if (width == 0) {
                entries.add(palette.valueFor(0));
                if (how.calculateBitsForSerialization(ids, 1) == 0) return NONE;
                Packs.PART.fallback();
                return null;
            }
            HyperPack my = MINE.get();
            int n = my.number(s.getRaw(), width, cells);
            if (n == 0) { Packs.PART.mismatch("numbering a section stopped in Blood"); return null; }
            entries.ensureCapacity(n);
            Map<T, Integer> many = n > 16 ? new IdentityHashMap<>(n) : null;
            for (int i = 0; i < n; i++) {
                T t = palette.valueFor(my.order.get(i));
                int had = many == null ? at(entries, t) : many.getOrDefault(t, -1); // two ids can be one block, which then has one number
                if (had < 0) {
                    had = entries.size();
                    entries.add(t);
                    if (many != null) many.put(t, had);
                }
                my.order.put(i, had);
            }
            int bits = how.calculateBitsForSerialization(ids, entries.size());
            if (bits == 0) return NONE;
            int len = (int) PackNative.pack(my.idsAt, cells, my.orderAt, n, bits, my.outAt, WORDS);
            if (len == 0) { Packs.PART.fallback(); return null; }
            long[] words = new long[len];
            my.out.clear();
            my.out.get(words);
            return words;
        } finally { of.release(); }
    }

    private static int at(ArrayList<?> all, Object o) {
        for (int i = 0; i < all.size(); i++) if (all.get(i) == o) return i;
        return -1;
    }

    private static boolean same(List<?> a, List<?> b) {
        if (a.size() != b.size()) return false;
        for (int i = 0; i < a.size(); i++) if (a.get(i) != b.get(i)) return false;
        return true;
    }

    private int number(long[] words, int width, int cells) {
        if (1 << width > seen) {
            seen = Math.max(1 << width, 4096);
            seenB = Moves.room(seen * 4);
            seenAt = Moves.address(seenB);
        }
        raw.clear();
        raw.put(words);
        return (int) PackNative.number(rawAt, words.length, width, cells, seenAt, seen, orderAt, CELLS, idsAt, CELLS);
    }
}
