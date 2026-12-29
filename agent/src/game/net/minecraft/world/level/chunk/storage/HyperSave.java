// A chunk section's blocks and biomes as tags for a save (what PalettedContainer's codec writes: a "palette" list and, for more than one kind, the packed "data").
// The game's codec is asked once for each block state and biome; what it answered is kept, and each save gets a copy of its own, since a tag can be changed by who holds it.
package net.minecraft.world.level.chunk.storage;

import com.mojang.serialization.*;
import it.unimi.dsi.fastutil.shorts.ShortList;
import java.lang.ref.SoftReference;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import mchyper.bridge.*;
import net.minecraft.core.*;
import net.minecraft.nbt.*;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;

public final class HyperSave {
    private HyperSave() {}

    /** A codec of the game's for containers, and what it was made of. */
    private static final class Made {
        final Object codec, registry;
        final IdMap<Object> ids;
        final Codec<Object> entry;
        final PalettedContainer.Strategy how;
        /** By block state or biome: its tag when nobody can change that, a {@link Kept}, or NOT when only the game can write it. A server may save on several threads. */
        final Map<Object, Object> tags = new ConcurrentHashMap<>();

        @SuppressWarnings("unchecked") Made(Object codec, Object registry, IdMap<?> ids, Codec<?> entry, PalettedContainer.Strategy how) {
            this.codec = codec;
            this.registry = registry;
            this.ids = (IdMap<Object>) ids;
            this.entry = (Codec<Object>) entry;
            this.how = how;
        }
    }

    /** What the game knows a list's tags by. */
    private static final byte SHORT = 2, STRING = 8, LIST = 9, COMPOUND = 10;
    private static final Object NOT = new Object();
    private static final Made STATES = new Made(ChunkSerializer.BLOCK_STATE_CODEC, null, Block.BLOCK_STATE_REGISTRY, BlockState.CODEC, PalettedContainer.Strategy.SECTION_STATES);
    /** Soft: the biomes of a world that was left must not be held on to. */
    private static volatile SoftReference<Made> biomes = new SoftReference<>(null);

    /** The game's own codec for a registry's biomes (makeBiomeCodec), which holds nothing but the registry: made once, not for every chunk. */
    static Codec<?> biomes(Registry<?> of) {
        Made m = biomes.get();
        if (m == null || m.registry != of) biomes = new SoftReference<>(m = new Made(ChunkSerializer.mchyper$biomes(of), of, of.asHolderIdMap(), of.holderByNameCodec(), PalettedContainer.Strategy.SECTION_BIOMES));
        return (Codec<?>) m.codec;
    }

    /** {@code codec.encodeStart(ops, of)}, where the game wants nothing of the answer but its tag. */
    static DataResult<Object> encodeStart(Codec<Object> codec, DynamicOps<Object> ops, Object of) {
        if (!Saves.PART.on() || !Packs.PART.on()) return codec.encodeStart(ops, of);
        Made m = codec == STATES.codec ? STATES : biomes.get();
        Tag got = m == null || m.codec != codec || (Object) ops != NbtOps.INSTANCE || of.getClass() != PalettedContainer.class ? null : write(m, cast(of));
        if (got == null) { Saves.PART.fallback(); return codec.encodeStart(ops, of); }
        Packs.PART.count();
        if (!Saves.PART.sample()) return DataResult.success(got);
        DataResult<Object> want;
        HyperPack.stock(true);
        try { want = codec.encodeStart(ops, of); } finally { HyperPack.stock(false); }
        Saves.PART.verified();
        if (!same(got, want.result().orElse(null))) Saves.PART.mismatch("a section's tags are not what the game's codec writes");
        return want;
    }

    /**
     * The blocks still to be looked at once the chunk's neighbours are there (packOffsets): a list for each section. Lists the size they will have, with no tag checked against the ones before.
     * A chunk asks this once and its blocks and biomes in pairs, so its calls are an odd number and the sample of one in 64 comes to every one of them in turn.
     */
    static ListTag offsets(ShortList[] of) {
        List<Tag> all = new ArrayList<>(of.length);
        for (ShortList s : of) {
            int n = s == null ? 0 : s.size();
            List<Tag> one = new ArrayList<>(n);
            for (int i = 0; i < n; i++) one.add(ShortTag.valueOf(s.getShort(i)));
            all.add(new ListTag(one, n == 0 ? 0 : SHORT));
        }
        ListTag got = new ListTag(all, of.length == 0 ? 0 : LIST);
        if (!Saves.PART.sample()) return got;
        ListTag want = ChunkSerializer.mchyper$offsets(of);
        Saves.PART.verified();
        if (!same(got, want)) Saves.PART.mismatch("a chunk's blocks to look at again are not what the game writes");
        return want;
    }

    @SuppressWarnings("unchecked") private static PalettedContainer<Object> cast(Object of) { return (PalettedContainer<Object>) of; }

    private static final ThreadLocal<ArrayList<Object>> KINDS = ThreadLocal.withInitial(ArrayList::new);

    private static Tag write(Made m, PalettedContainer<Object> of) {
        ArrayList<Object> kinds = KINDS.get();
        kinds.clear();
        long[] words = HyperPack.pack(of, m.ids, m.how, kinds);
        if (words == null) { kinds.clear(); return null; }
        ArrayList<Tag> palette = new ArrayList<>(kinds.size());
        byte type = 0;
        for (int i = 0; i < kinds.size(); i++) {
            Object kind = kinds.get(i), tag = m.tags.get(kind);
            if (tag == null) m.tags.put(kind, tag = keep(m, kind));
            if (tag == NOT) { kinds.clear(); return null; }
            byte is = tag instanceof Kept ? COMPOUND : STRING;
            if (i > 0 && is != type) { kinds.clear(); return null; } // the game wraps the tags of a mixed list
            type = is;
            palette.add(fresh(tag));
        }
        kinds.clear();
        CompoundTag t = new CompoundTag();
        t.put("palette", new ListTag(palette, type));
        if (words.length != 0) t.put("data", new LongArrayTag(words));
        return t;
    }

    private static Object keep(Made m, Object kind) {
        Object tag = m.entry.encodeStart(cast(NbtOps.INSTANCE), kind).result().orElse(null), kept = tag == null ? NOT : keep(tag);
        // a list writes a number, or a compound that is one unnamed tag, in another way
        return tag instanceof CompoundTag && ((CompoundTag) tag).get("") != null || kept != NOT && !same(fresh(kept), tag) ? NOT : kept;
    }

    @SuppressWarnings("unchecked") private static DynamicOps<Object> cast(NbtOps ops) { return (DynamicOps<Object>) (Object) ops; }

    /** A compound tag of strings and such compounds, to be made again. The game's map lists its names by their hashes and, where those meet, by who came first: put back in the order they are listed, they are listed so again. */
    private static final class Kept {
        final String[] names;
        final Object[] tags;
        Kept(int n) { names = new String[n]; tags = new Object[n]; }
    }

    private static Object keep(Object tag) {
        if (tag.getClass() == StringTag.class) return tag; // nobody can change one
        if (tag.getClass() != CompoundTag.class) return NOT;
        CompoundTag c = (CompoundTag) tag;
        Kept k = new Kept(c.size());
        int i = 0;
        for (String name : c.getAllKeys()) {
            k.names[i] = name;
            if ((k.tags[i++] = keep(c.get(name))) == NOT) return NOT;
        }
        return k;
    }

    private static Tag fresh(Object kept) {
        if (!(kept instanceof Kept)) return (Tag) kept;
        Kept k = (Kept) kept;
        CompoundTag t = new CompoundTag();
        for (int i = 0; i < k.names.length; i++) t.put(k.names[i], fresh(k.tags[i]));
        return t;
    }

    /** Whether two tags are written as the same bytes: compounds must list their tags in one order. */
    private static boolean same(Object a, Object b) {
        if (a == null || b == null || a.getClass() != b.getClass()) return false;
        if (a instanceof LongArrayTag) return Arrays.equals(((LongArrayTag) a).getAsLongArray(), ((LongArrayTag) b).getAsLongArray());
        if (a instanceof ListTag) {
            ListTag x = (ListTag) a, y = (ListTag) b;
            if (x.size() != y.size() || x.getElementType() != y.getElementType()) return false;
            for (int i = 0; i < x.size(); i++) if (!same(x.get(i), y.get(i))) return false;
            return true;
        }
        if (!(a instanceof CompoundTag)) return a.equals(b);
        CompoundTag x = (CompoundTag) a, y = (CompoundTag) b;
        if (x.size() != y.size()) return false;
        Iterator<String> other = y.getAllKeys().iterator();
        for (String name : x.getAllKeys()) if (!name.equals(other.next()) || !same(x.get(name), y.get(name))) return false;
        return true;
    }
}
