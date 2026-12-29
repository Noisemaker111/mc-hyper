// A new chunk's blocks written a section at a time (patch/TerrainPatch, bridge/Terrain): Blood sorts them into the words, palettes and counts the game's
// own writes would leave (blood-dropin/terrain.blood, fill_sections); the first block of each kind still goes through the game's setBlockState.
package net.minecraft.world.level.levelgen;

import it.unimi.dsi.fastutil.shorts.ShortList;
import java.lang.invoke.*;
import java.nio.*;
import java.util.Arrays;
import mchyper.bridge.*;
import net.minecraft.core.BlockPos;
import net.minecraft.util.BitStorage;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;

public final class HyperFill implements Terrain.Fills {
    private static final int MOST = 32, ROW = 46, MARKS = 1 << 14;
    private static final MethodHandle DATA, PUT, GROW, PALETTE, STORAGE, NUMBER, SLOT, TICK;
    /** The section's counts: blocks that are not air, blocks that tick, fluids. */
    private static final MethodHandle[] COUNT = new MethodHandle[3], RECOUNT = new MethodHandle[3];
    private static final MethodHandle C0, C1, C2, R0, R1, R2;
    private static final Class<?> ONE, LINEAR, BITS;
    private static final Heightmap.Types[] MAPS = { Heightmap.Types.OCEAN_FLOOR_WG, Heightmap.Types.WORLD_SURFACE_WG };

    static {
        try {
            String at = "net.minecraft.world.level.chunk.";
            ClassLoader l = HyperFill.class.getClassLoader();
            Class<?> box = PalettedContainer.class, data = Class.forName(at + "PalettedContainer$Data", false, l), section = LevelChunkSection.class;
            ONE = Class.forName(at + "SingleValuePalette", false, l);
            LINEAR = Class.forName(at + "LinearPalette", false, l);
            BITS = Class.forName("net.minecraft.util.SimpleBitStorage", false, l);
            MethodHandles.Lookup in = MethodHandles.privateLookupIn(box, MethodHandles.lookup()), inner = MethodHandles.privateLookupIn(data, MethodHandles.lookup()), counts = MethodHandles.privateLookupIn(section, MethodHandles.lookup());
            DATA = in.findGetter(box, "data", data).asType(MethodType.methodType(Object.class, PalettedContainer.class));
            PUT = in.findSetter(box, "data", data).asType(MethodType.methodType(void.class, PalettedContainer.class, Object.class));
            GROW = in.findVirtual(box, "createOrReuseData", MethodType.methodType(data, data, int.class)).asType(MethodType.methodType(Object.class, PalettedContainer.class, Object.class, int.class));
            PALETTE = inner.findVirtual(data, "palette", MethodType.methodType(Palette.class)).asType(MethodType.methodType(Palette.class, Object.class));
            STORAGE = inner.findVirtual(data, "storage", MethodType.methodType(BitStorage.class)).asType(MethodType.methodType(BitStorage.class, Object.class));
            NUMBER = in.findVirtual(Palette.class, "idFor", MethodType.methodType(int.class, Object.class));
            SLOT = watched(in, "mchyper$slot");
            TICK = watched(in, "mchyper$tick");
            String[] names = { "nonEmptyBlockCount", "tickingBlockCount", "tickingFluidCount" };
            for (int i = 0; i < 3; i++) { COUNT[i] = counts.findGetter(section, names[i], short.class); RECOUNT[i] = counts.findSetter(section, names[i], short.class); }
            C0 = COUNT[0]; C1 = COUNT[1]; C2 = COUNT[2]; R0 = RECOUNT[0]; R1 = RECOUNT[1]; R2 = RECOUNT[2];
        } catch (ReflectiveOperationException e) { throw new IllegalStateException(e); }
    }

    /** Whether another family follows a container's writes; 0 where that family is not in place. */
    private static MethodHandle watched(MethodHandles.Lookup in, String field) throws IllegalAccessException {
        try { return in.findGetter(PalettedContainer.class, field, int.class); }
        catch (NoSuchFieldException e) { return MethodHandles.dropArguments(MethodHandles.constant(int.class, 0), 0, PalettedContainer.class); }
    }

    /** What one thread works in. */
    private static final class Room {
        final ByteBuffer rawB = Moves.room(MOST * 2048), kindsB = Moves.room(MOST * ROW * 4), topsB = Moves.room(2048), marksB = Moves.room(MARKS * 4), traitsB = Moves.room(128);
        final LongBuffer raw = rawB.asLongBuffer();
        final IntBuffer kinds = kindsB.asIntBuffer(), tops = topsB.asIntBuffer(), marks = marksB.asIntBuffer();
        final BlockState[] states = new BlockState[128];
        final BlockPos.MutableBlockPos pos = new BlockPos.MutableBlockPos();
    }

    private static final ThreadLocal<Room> ROOMS = ThreadLocal.withInitial(Room::new);

    /** Writes every block of the chunk; false leaves them to the game's loop, with nothing written. */
    @Override public boolean whole(Terrain t, Object noise, Object of) throws Throwable {
        ChunkAccess chunk = (ChunkAccess) of;
        t.untouched = untouched(t, chunk);
        if (!t.live) return false;
        if (!t.untouched) return t.leave("its chunk holds blocks already");
        if (t.hooked && !ask(t, (NoiseChunk) noise, chunk)) return t.leave("a mod put a block in it that is not known here");
        Room r = ROOMS.get();
        int marks = sort(t, r);
        if (marks < 0) return t.leave("a section of it has too many kinds of blocks");
        int base = chunk.getSectionIndex(t.minY);
        for (int s = 0; s < t.rows / 16; s++) if (r.kinds.get(s * ROW) != 0) section(r, s, chunk.getSection(base + s));
        for (int h = 0; h < 2; h++) heights(t, r, h, chunk.getOrCreateHeightmapUnprimed(MAPS[h]));
        BlockPos.MutableBlockPos pos = r.pos;
        for (int i = 0; i < marks; i++) chunk.markPosForPostprocessing(place(t, chunk, r.marks.get(i), pos));
        return true;
    }

    /** Compares what {@link #whole} would leave with a chunk the game's loop filled. */
    @Override public void check(Terrain t, Object noise, Object of) throws Throwable {
        ChunkAccess chunk = (ChunkAccess) of;
        if (t.live || !t.untouched) return;
        byte[] ids = t.ids();
        BlockPos.MutableBlockPos pos = new BlockPos.MutableBlockPos();
        // what mods' hooks made of a block shows in the chunk
        for (int i = 0; i < ids.length; i++) {
            BlockState is = chunk.getBlockState(place(t, chunk, i, pos));
            if (is == t.states[ids[i] & 127] || (ids[i] & 127) == 1 && is == t.block) continue;
            int id = t.id(is);
            if (id < 0) return;
            ids[i] = (byte) (ids[i] & 128 | id);
        }
        t.put(ids);
        Room r = ROOMS.get();
        int marks = sort(t, r), base = chunk.getSectionIndex(t.minY);
        if (marks < 0) return;
        for (int s = 0; s < t.rows / 16; s++) {
            LevelChunkSection game = chunk.getSection(base + s), ours = new LevelChunkSection(new PalettedContainer<>(Block.BLOCK_STATE_REGISTRY, (BlockState) t.states[0], PalettedContainer.Strategy.SECTION_STATES), game.getBiomes());
            if (r.kinds.get(s * ROW) != 0) section(r, s, ours);
            String differs = differs(ours, game);
            if (differs != null) { t.wrong("section " + s + " written whole has other " + differs + " than the game's"); return; }
        }
        for (int h = 0; h < 2; h++) {
            Heightmap ours = new Heightmap(chunk, MAPS[h]);
            heights(t, r, h, ours);
            if (!Arrays.equals(ours.getRawData(), chunk.getOrCreateHeightmapUnprimed(MAPS[h]).getRawData())) { t.wrong("heights " + MAPS[h] + " written whole are not the game's"); return; }
        }
        ShortList[] game = chunk.getPostProcessing(), ours = new ShortList[game.length];
        for (int i = 0; i < marks; i++) {
            place(t, chunk, r.marks.get(i), pos);
            ChunkAccess.getOrCreateOffsetList(ours, chunk.getSectionIndex(pos.getY())).add(ProtoChunk.packOffsetCoordinates(pos));
        }
        if (!Arrays.equals(ours, game)) t.wrong("the fluids to update, written whole, are not the game's");
    }

    private static String differs(LevelChunkSection a, LevelChunkSection b) throws Throwable {
        Object x = (Object) DATA.invokeExact(a.getStates()), y = (Object) DATA.invokeExact(b.getStates());
        Palette<?> p = (Palette<?>) PALETTE.invokeExact(x), q = (Palette<?>) PALETTE.invokeExact(y);
        if (p.getClass() != q.getClass() || p.getSize() != q.getSize()) return "palettes";
        for (int i = 0; i < p.getSize(); i++) if (p.valueFor(i) != q.valueFor(i)) return "palettes";
        if (!Arrays.equals(((BitStorage) STORAGE.invokeExact(x)).getRaw(), ((BitStorage) STORAGE.invokeExact(y)).getRaw())) return "blocks";
        for (MethodHandle c : COUNT) if ((short) c.invokeExact(a) != (short) c.invokeExact(b)) return "counts";
        return null;
    }

    /** Whether the chunk is one being made whose sections are the single block air, and nothing is known of its heights. */
    private static boolean untouched(Terrain t, ChunkAccess chunk) throws Throwable {
        if (chunk.getClass() != ProtoChunk.class || (t.minY & 15) != 0 || (t.rows & 15) != 0 || t.rows / 16 > MOST || t.block == null || t.block == t.states[0]) return false;
        int base = chunk.getSectionIndex(t.minY);
        LevelChunkSection[] all = chunk.getSections();
        if (base < 0 || base + t.rows / 16 > all.length) return false;
        for (int s = base; s < base + t.rows / 16; s++) {
            PalettedContainer<BlockState> b = all[s].getStates();
            Palette<?> p = (Palette<?>) PALETTE.invokeExact((Object) DATA.invokeExact(b));
            if (p.getClass() != ONE || p.valueFor(0) != t.states[0] || (int) SLOT.invokeExact((PalettedContainer) b) != 0 || (int) TICK.invokeExact((PalettedContainer) b) != 0) return false;
        }
        for (Heightmap.Types m : MAPS) for (long w : chunk.getOrCreateHeightmapUnprimed(m).getRawData()) if (w != 0) return false;
        return true;
    }

    /** Mods hook the game's block rule: it is asked for every block, as the game's loop does, and what it says is what is written. */
    private static boolean ask(Terrain t, NoiseChunk noise, ChunkAccess chunk) {
        byte[] ids = t.ids();
        TerrainChunk at = (TerrainChunk) noise;
        int w = t.cellW, h = t.cellH, cells = 16 / w, x0 = chunk.getPos().getMinBlockX(), z0 = chunk.getPos().getMinBlockZ(), i = 0;
        boolean changed = false;
        for (int cx = 0; cx < cells; cx++) {
            at.mchyper$cellX(cx);
            for (int cz = 0; cz < cells; cz++) for (int cy = t.rows / h - 1; cy >= 0; cy--) {
                at.mchyper$cellYZ(cy, cz);
                for (int y = h - 1; y >= 0; y--) {
                    at.mchyper$y(t.minY + cy * h + y);
                    for (int x = 0; x < w; x++) {
                        at.mchyper$x(x0 + cx * w + x);
                        for (int z = 0; z < w; z++, i++) {
                            at.mchyper$z(z0 + cz * w + z);
                            BlockState is = noise.getInterpolatedState();
                            if (is == t.states[ids[i] & 127]) continue;
                            int id = t.id(is);
                            if (id < 0) { t.again(); return false; }
                            ids[i] = (byte) (ids[i] & 128 | id);
                            changed = true;
                        }
                    }
                }
            }
        }
        if (changed) t.put(ids);
        return true;
    }

    /** Has Blood sort the chunk's blocks; how many ask for a fluid update, or -1. */
    private static int sort(Terrain t, Room r) {
        for (int i = 1; i < 128; i++) {
            BlockState s = (BlockState) (i == 1 ? t.block : t.states[i]);
            r.states[i] = s;
            int is = 0;
            if (s != null) {
                for (int h = 0; h < 2; h++) if (MAPS[h].isOpaque().test(s)) is |= 1 << h;
                if (!s.getFluidState().isEmpty()) is |= 4;
                if (i > 1 && s == t.block) return -1;
            }
            r.traitsB.put(i, (byte) is);
        }
        return t.sections(r.traitsB, r.rawB, t.rows / 16 * 256, r.kindsB, t.rows / 16 * ROW, r.topsB, r.marksB, MARKS);
    }

    private static void section(Room r, int s, LevelChunkSection to) throws Throwable {
        PalettedContainer<BlockState> b = to.getStates();
        Object old = (Object) DATA.invokeExact((PalettedContainer) b), wide = (Object) GROW.invokeExact((PalettedContainer) b, old, 1);
        // the game grows the palette on the first block that is not air, and copies air into zeroes
        if (simple(wide)) {
            int air = (int) NUMBER.invokeExact((Palette) PALETTE.invokeExact(wide), (Object) ((Palette) PALETTE.invokeExact(old)).valueFor(0));
            if (air == 0) PUT.invokeExact((PalettedContainer) b, wide);
        }
        int kinds = r.kinds.get(s * ROW), c0 = (short) C0.invokeExact(to), c1 = (short) C1.invokeExact(to), c2 = (short) C2.invokeExact(to), a0 = c0, a1 = c1, a2 = c2;
        for (int k = 1; k <= kinds; k++) {
            int at = s * ROW + k * 3 - 2, first = r.kinds.get(at + 1), n = r.kinds.get(at + 2);
            to.setBlockState(first & 15, first >> 8, first >> 4 & 15, r.states[r.kinds.get(at)], false);
            int b0 = (short) C0.invokeExact(to), b1 = (short) C1.invokeExact(to), b2 = (short) C2.invokeExact(to);
            a0 += (b0 - c0) * n; a1 += (b1 - c1) * n; a2 += (b2 - c2) * n;
            c0 = b0; c1 = b1; c2 = b2;
        }
        Object data = (Object) DATA.invokeExact((PalettedContainer) b);
        Palette<?> palette = (Palette<?>) PALETTE.invokeExact(data);
        boolean known = simple(data);
        for (int k = 1; known && k <= kinds; k++) known = palette.valueFor(k) == r.states[r.kinds.get(s * ROW + k * 3 - 2)];
        if (known) {
            r.raw.clear();
            r.raw.position(s * 256);
            r.raw.get(((BitStorage) STORAGE.invokeExact(data)).getRaw());
            R0.invokeExact(to, (short) a0); R1.invokeExact(to, (short) a1); R2.invokeExact(to, (short) a2);
            return;
        }
        for (int i = 0; i < 4096; i++) {
            int k = (int) (r.raw.get(s * 256 + (i >> 4)) >>> (i & 15) * 4) & 15;
            if (k != 0) to.setBlockState(i & 15, i >> 8, i >> 4 & 15, r.states[r.kinds.get(s * ROW + k * 3 - 2)], false);
        }
    }

    private static boolean simple(Object data) throws Throwable {
        BitStorage s = (BitStorage) STORAGE.invokeExact(data);
        return s.getClass() == BITS && s.getBits() == 4 && s.getRaw().length == 256 && ((Palette) PALETTE.invokeExact(data)).getClass() == LINEAR;
    }

    private static void heights(Terrain t, Room r, int map, Heightmap to) {
        int area = t.cellW * t.cellW;
        for (int c = 0; c < 256; c++) {
            int at = r.tops.get(map * 256 + c);
            if (at >= 0) to.update(c >> 4, t.minY + t.rows - 1 - at / area % t.rows, c & 15, r.states[t.at(at) & 127]);
        }
    }

    /** The position of the loop's block {@code i}. */
    private static BlockPos.MutableBlockPos place(Terrain t, ChunkAccess chunk, int i, BlockPos.MutableBlockPos to) {
        int w = t.cellW, in = i % (w * w), row = i / (w * w), column = row / t.rows, cells = 16 / w;
        to.set(chunk.getPos().getMinBlockX() + column / cells * w + in / w, t.minY + t.rows - 1 - row % t.rows, chunk.getPos().getMinBlockZ() + column % cells * w + in % w);
        return to;
    }
}
