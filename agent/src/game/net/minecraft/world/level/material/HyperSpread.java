// What a block of water does when it is ticked: nothing at all (FlowingFluid.spread), what it becomes (getNewLiquid), where it flows to (getSpread). New land ticks
// thousands of blocks of water that lie still, each looking at some forty blocks around it; here a few looks at the sections settle it. The nearest way down is
// looked for in Blood (blood-dropin/spread.blood) where movement and path searches keep maps of the sections, here where they do not: making a map costs more than
// a few searches. Where a shape is neither empty nor a whole cube, or a block holds water its own way, the game looks itself.
package net.minecraft.world.level.material;

import java.lang.invoke.*;
import java.nio.ByteBuffer;
import java.util.*;
import mchyper.bridge.*;
import net.minecraft.core.*;
import net.minecraft.world.entity.HyperAround;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.phys.shapes.*;

public final class HyperSpread implements Spreads.Water {
    // as in spread.blood
    private static final int EMPTY = 1, WHOLE = 2, HOLDS = 4, OWN = 8, SOURCE = 16, WATER = 32, TURNS = 64, NEVER = 2047;
    // more of it, for the looks made here: water of the game's own two kinds that its tag names, a block sources form on, and how much water it holds
    private static final int PLAIN = 128, SOLID = 256, AMOUNT = 12, FAR = 1000;
    private static final ByteBuffer AT = Moves.room(44);
    private static final long ATA = Moves.address(AT);
    /** The game's own order (Direction.Plane.HORIZONTAL). */
    private static final Direction[] SIDES = { Direction.NORTH, Direction.EAST, Direction.SOUTH, Direction.WEST };

    /** Air, but for one block under the middle; notes when anything further off is looked at. */
    private static final class Over implements BlockGetter {
        final BlockState under;
        boolean elsewhere;
        Over(BlockState under) { this.under = under; }
        @Override public BlockState getBlockState(BlockPos p) {
            if (p.getX() == 0 && p.getY() == -1 && p.getZ() == 0) return under;
            elsewhere |= p.getY() != 0 || Math.abs(p.getX()) + Math.abs(p.getZ()) > 1;
            return Blocks.AIR.defaultBlockState();
        }
        @Override public FluidState getFluidState(BlockPos p) { return getBlockState(p).getFluidState(); }
        @Override public net.minecraft.world.level.block.entity.BlockEntity getBlockEntity(BlockPos p) { elsewhere = true; return null; }
        @Override public int getHeight() { return 384; }
        @Override public int getMinBuildHeight() { return -64; }
    }

    /** Whether water over this block may flow another way than over any other: the game never does that, a mod's hook in it can. */
    private static boolean turns(BlockState s) {
        Over l = new Over(s);
        BlockState air = Blocks.AIR.defaultBlockState();
        for (Direction d : SIDES) if (!Fluids.FLOWING_WATER.mchyper$open$canPassThrough(l, Fluids.FLOWING_WATER, BlockPos.ZERO, air, d, BlockPos.ZERO.relative(d), air, air.getFluidState())) return true;
        return l.elsewhere;
    }

    @Override public int of(Object o) {
        BlockState s = (BlockState) o;
        Block b = s.getBlock();
        FluidState f = s.getFluidState();
        int is = f.getType().isSame(Fluids.WATER) ? f.isSource() ? WATER | SOURCE : WATER : 0;
        if (turns(s)) is |= TURNS;
        if (!b.hasDynamicShape()) {
            VoxelShape shape = s.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO);
            if (shape == Shapes.block()) is |= WHOLE;
            else if (shape.isEmpty()) is |= EMPTY;
        }
        return is | (b instanceof LiquidBlockContainer ? OWN : Fluids.FLOWING_WATER.mchyper$open$canHoldFluid(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, s, Fluids.FLOWING_WATER) ? HOLDS : 0);
    }

    // ---- what each block is, kept by the block ----

    private static final BlockState[] KNOWN = new BlockState[4096];
    private static final int[] IS = new int[4096];
    private static final HyperSpread ASKED = new HyperSpread();
    /** Of which tags {@link #KNOWN} tells, and what air is. */
    private static int tags = -1, air;

    private static int is(BlockState s) {
        int i = System.identityHashCode(s) & 4095;
        return KNOWN[i] == s ? IS[i] : learn(s, i);
    }

    private static int learn(BlockState s, int i) {
        FluidState f = s.getFluidState();
        int is = ASKED.of(s) | (s.isSolid() ? SOLID : 0);
        if ((is & WATER) != 0) {
            is |= f.getAmount() << AMOUNT;
            if ((f.getType() == Fluids.WATER || f.getType() == Fluids.FLOWING_WATER) && Fluids.WATER.is(net.minecraft.tags.FluidTags.WATER) && Fluids.FLOWING_WATER.is(net.minecraft.tags.FluidTags.WATER)) is |= PLAIN;
        }
        KNOWN[i] = s;
        return IS[i] = is;
    }

    /** Whether these looks may be made for this level on this thread. */
    private static boolean may(FlowingFluid f, Level l) {
        if (f != Fluids.FLOWING_WATER && f != Fluids.WATER || l.isClientSide || l.isDebug() || !Moves.on(BlockCollisions.class)) return false;
        if (tags != Recipes.tags) {
            tags = Recipes.tags;
            Arrays.fill(KNOWN, null);
            air = is(Blocks.AIR.defaultBlockState());
        }
        return true;
    }

    /** A block of one column of sections; {@code low}: which section is the first. */
    private static int at(LevelChunkSection[] all, int low, int x, int y, int z) {
        int i = (y >> 4) - low;
        if (i < 0 || i >= all.length || all[i].hasOnlyAir()) return air;
        return is(all[i].getBlockState(x & 15, y & 15, z & 15));
    }

    /** The sections of a block's chunk, asked of the level as the game asks: that loads it, and marks it as used. */
    private static LevelChunkSection[] column(Level l, LevelChunkSection[] own, int cx, int cz, int x, int z) {
        return x >> 4 == cx && z >> 4 == cz ? own : l.getChunk(x >> 4, z >> 4).getSections();
    }

    // ---- who listens ----

    /** NeoForge posts an event for every source of water looked at. With nobody listening its answer is the game rule. */
    private static final class Heard {
        static final MethodHandle LISTENERS;
        static {
            MethodHandle h = null;
            try {
                ClassLoader in = HyperSpread.class.getClassLoader();
                Object bus = Class.forName("net.neoforged.neoforge.common.NeoForge", true, in).getField("EVENT_BUS").get(null);
                java.lang.reflect.Method list = bus.getClass().getDeclaredMethod("getListenerList", Class.class);
                list.setAccessible(true);
                Object of = list.invoke(bus, Class.forName("net.neoforged.neoforge.event.level.block.CreateFluidSourceEvent", true, in));
                h = MethodHandles.lookup().unreflect(of.getClass().getMethod("getListeners")).bindTo(of).asType(MethodType.methodType(Object[].class));
            } catch (Throwable t) { Spreads.NEXT.refuse("who listens for new sources of water: " + t); }
            LISTENERS = h;
        }
    }

    /** Whether what water becomes may be found here: the game's code for it is its own, and no mod waits to hear of each source. */
    private static boolean alone() {
        if (!Spreads.NEXT.on() || Heard.LISTENERS == null) return false;
        try { return ((Object[]) Heard.LISTENERS.invokeExact()).length == 0; } catch (Throwable t) { return false; }
    }

    // ---- water that lies still ----

    /** Whether {@code spread} would do nothing for this block of water. Every chunk the game would have looked at is looked at. */
    static boolean still(FlowingFluid f, Level l, BlockPos p, FluidState s) {
        if (!Spreads.STILL.on() || !Spreads.PART.on() || !may(f, l) || !alone()) return false;
        int x = p.getX(), y = p.getY(), z = p.getZ(), cx = x >> 4, cz = z >> 4;
        LevelChunk c = l.getChunk(cx, cz);
        LevelChunkSection[] own = c.getSections();
        int low = c.getMinBuildHeight() >> 4;
        if (y >> 4 < low || y >> 4 >= low + own.length || (at(own, low, x, y, z) & (EMPTY | WATER)) != (EMPTY | WATER)) return false;
        int under = at(own, low, x, y - 1, z);
        boolean sides = true;
        if ((under & WHOLE) == 0) { // it would fall, but into water, or where only the game can say
            if ((under & (EMPTY | PLAIN)) != (EMPTY | PLAIN)) return false;
            sides = s.isSource();
        }
        if (sides) {
            if ((under & TURNS) != 0) return false;
            for (int i = 0; i < 4; i++) {
                int qx = x + (i & 1) * (2 - i), qz = z + (i - 1) * (1 - (i & 1));
                int q = at(column(l, own, cx, cz, qx, qz), low, qx, y, qz);
                if ((q & (SOURCE | WHOLE)) == 0 && ((q & EMPTY) == 0 || (q & (OWN | HOLDS)) != 0)) return false;
            }
        }
        near(l, x, y, z, sides ? 2 : 1);
        if (Spreads.STILL.sample()) {
            Spreads.STILL.verified();
            BlockPos q = p.relative(Direction.DOWN);
            BlockState here = l.getBlockState(p), there = l.getBlockState(q);
            FluidState down = f.mchyper$next(l, q, there);
            boolean flows = f.mchyper$open$canSpreadTo(l, p, here, Direction.DOWN, q, there, l.getFluidState(q), down.getType()) || sides && !f.mchyper$spread(l, p, here).isEmpty();
            if (flows) { Spreads.STILL.mismatch("water at " + x + " " + y + " " + z + " flows in the game"); return false; }
        }
        return true;
    }

    /** Asks for the chunk of every block up to this many steps away on the level, as the game does when it looks at them. */
    private static void near(Level l, int x, int y, int z, int far) {
        int ax = x - far >> 4, az = z - far >> 4, bx = x + far >> 4, bz = z + far >> 4;
        if (ax == bx && az == bz) return;
        for (int k = az; k <= bz; k++) for (int i = ax; i <= bx; i++) if (i != x >> 4 || k != z >> 4) {
            int dx = i < x >> 4 ? (x & 15) + 1 : i > x >> 4 ? 16 - (x & 15) : 0, dz = k < z >> 4 ? (z & 15) + 1 : k > z >> 4 ? 16 - (z & 15) : 0;
            if (dx + dz <= far) l.getChunk(i, k);
        }
    }

    // ---- what water becomes ----

    /** The kinds of water there are: none, 1 to 8 of it flowing, falling, a source. */
    private static final FluidState[] KINDS = new FluidState[11];
    private static final int FALLS = 9, SPRING = 10;

    private static FluidState kind(int i) {
        FluidState k = KINDS[i];
        return k != null ? k : (KINDS[i] = i == 0 ? Fluids.EMPTY.defaultFluidState() : i == FALLS ? Fluids.FLOWING_WATER.getFlowing(8, true) : i == SPRING ? Fluids.FLOWING_WATER.getSource(false) : Fluids.FLOWING_WATER.getFlowing(i, false));
    }

    /** What {@code getNewLiquid} answers, or null when the game must look. */
    static FluidState next(FlowingFluid f, Level l, BlockPos p, BlockState s) {
        if (!Spreads.NEXT.on() || !may(f, l) || !alone()) return null;
        int x = p.getX(), y = p.getY(), z = p.getZ(), cx = x >> 4, cz = z >> 4, here = is(s);
        if ((here & (EMPTY | WHOLE)) == 0) return null;
        LevelChunk c = l.getChunk(cx, cz);
        LevelChunkSection[] own = c.getSections();
        int low = c.getMinBuildHeight() >> 4, most = 0, sources = 0;
        if (y >> 4 < low || y >> 4 >= low + own.length) return null;
        for (int i = 0; i < 4; i++) { // north, east, south, west
            int qx = x + (i & 1) * (2 - i), qz = z + (i - 1) * (1 - (i & 1));
            int q = at(column(l, own, cx, cz, qx, qz), low, qx, y, qz);
            if ((q & WATER) == 0 || ((here | q) & WHOLE) != 0) continue;
            if ((q & EMPTY) == 0) return null;
            if ((q & SOURCE) != 0) {
                if ((q & PLAIN) == 0) return null;
                sources++;
            }
            most = Math.max(most, q >> AMOUNT);
        }
        int is = -1;
        if (sources >= 2 && l.getGameRules().getBoolean(GameRules.RULE_WATER_SOURCE_CONVERSION) && (at(own, low, x, y - 1, z) & (SOLID | SOURCE)) != 0) is = SPRING;
        if (is < 0) {
            int over = at(own, low, x, y + 1, z);
            if ((over & WATER) != 0 && ((here | over) & WHOLE) == 0) {
                if ((over & EMPTY) == 0) return null;
                is = FALLS;
            } else is = Math.max(0, most - 1);
        }
        FluidState got = kind(is);
        if (!Spreads.NEXT.sample()) return got;
        FluidState want = f.mchyper$next(l, p, s);
        Spreads.NEXT.verified();
        if (got != want) Spreads.NEXT.mismatch("water at " + x + " " + y + " " + z + " becomes " + got + " here, " + want + " in the game");
        return want;
    }

    // ---- where water flows ----

    /** The sections of the four chunks the blocks within five may be in, and which chunk and section is the first. */
    private static final LevelChunkSection[][] AROUND = new LevelChunkSection[4][];
    private static int firstX, firstZ, lowest;

    /** What {@code getSpread} answers, or null when the game must look. */
    static EnumMap<Direction, FluidState> spread(FlowingFluid f, Level l, BlockPos p, BlockState from) {
        if (!Spreads.PART.on() || !may(f, l)) return null;
        int x = p.getX(), y = p.getY(), z = p.getZ();
        if (!around(l, x, z)) { Spreads.PART.fallback(); return null; }
        int open = 0;
        boolean ask = (look(x, y, z) & EMPTY) == 0 || (look(x, y - 1, z) & TURNS) != 0;
        for (int i = 0; i < 4 && !ask; i++) {
            int q = look(x + (i & 1) * (2 - i), y, z + (i - 1) * (1 - (i & 1)));
            if ((q & (SOURCE | WHOLE)) != 0) continue;
            if ((q & EMPTY) == 0 || (q & OWN) != 0) ask = true;
            else if ((q & HOLDS) != 0) open |= 1 << i;
        }
        if (ask) { Spreads.PART.fallback(); return null; }
        boolean alone = alone(), within = firstX == x + 5 >> 4 && firstZ == z + 5 >> 4;
        int best = open;
        if (open != 0 && (!within || (open & open - 1) != 0)) { // one way out is the way, however far down is
            long r = search(x, y, z);
            if (r == 1) { Spreads.PART.fallback(); return null; }
            if (r == 0) { Spreads.PART.mismatch("a water search stopped in Blood"); return null; }
            int least = NEVER;
            for (int i = 0; i < 4; i++) {
                int far = (int) (r >> i * 11) & 2047;
                if (far < least) { least = far; best = 0; }
                if (far == least && far != NEVER) best |= 1 << i;
            }
            if (!within) for (int i = 0; i < 4; i++) if ((r >> 44 + i & 1) != 0) l.getChunk(firstX + (i & 1), firstZ + (i >> 1)); // the game marks each chunk it reads as used
        }
        EnumMap<Direction, FluidState> got = new EnumMap<>(Direction.class);
        if (alone) near(l, x, y, z, 2);
        for (int i = 0; i < 4; i++) {
            boolean way = (best >> i & 1) != 0;
            if (!way && alone) continue; // the game asks here too, and drops the answer
            BlockPos q = p.relative(SIDES[i]);
            FluidState there = f.getNewLiquid(l, q, l.getBlockState(q));
            if (way) got.put(SIDES[i], there);
        }
        if (!Spreads.PART.sample()) return got;
        Map<Direction, FluidState> want = f.mchyper$spread(l, p, from);
        Spreads.PART.verified();
        if (!got.equals(want)) Spreads.PART.mismatch("water at " + x + " " + y + " " + z + " flows " + got.keySet() + " in Blood, " + want.keySet() + " in the game");
        return want instanceof EnumMap ? (EnumMap<Direction, FluidState>) want : new EnumMap<>(want);
    }

    private static boolean around(Level l, int x, int z) {
        firstX = x - 5 >> 4;
        firstZ = z - 5 >> 4;
        int nx = (x + 5 >> 4) - firstX, nz = (z + 5 >> 4) - firstZ;
        for (int k = 0; k <= nz; k++) for (int i = 0; i <= nx; i++) {
            Object c = l.getChunkForCollisions(firstX + i, firstZ + k);
            if (c == null || c.getClass() != LevelChunk.class) return false; // the game would load it
            AROUND[k * 2 + i] = ((LevelChunk) c).getSections();
            if ((i | k) == 0) lowest = ((LevelChunk) c).getMinBuildHeight() >> 4;
        }
        return true;
    }

    private static int look(int x, int y, int z) { return at(AROUND[((z >> 4) - firstZ) * 2 + (x >> 4) - firstX], lowest, x, y, z); }

    /** Searches in a section before it gets a map. */
    private static final int OFTEN = 24;
    private static final byte[] SEARCHED = new byte[1024];

    /** How far down is on each side, as spread.blood answers it. */
    private static long search(int x, int y, int z) {
        int sx = firstX, sy = y - 1 >> 4, sz = firstZ, nx = (x + 5 >> 4) - sx, ny = (y >> 4) - sy, nz = (z + 5 >> 4) - sz;
        AT.putInt(0, sx).putInt(4, sy).putInt(8, sz);
        boolean mapped = true;
        for (int k = 0; k <= nz; k++) for (int i = 0; i <= nx; i++) for (int j = 0; j <= ny; j++) {
            LevelChunkSection[] all = AROUND[k * 2 + i];
            int slot = 0, s = sy + j - lowest;
            if (s >= 0 && s < all.length && !all[s].hasOnlyAir()) {
                PalettedContainer<?> p = all[s].getStates();
                slot = p.mchyper$slot;
                if (slot == 0) {
                    int h = System.identityHashCode(p) & 1023;
                    if (++SEARCHED[h] >= OFTEN) { SEARCHED[h] = 0; slot = Moves.build(p); }
                    mapped &= slot != 0;
                }
            }
            AT.putInt((3 + j * 4 + k * 2 + i) * 4, slot);
        }
        if (!mapped) return walk(x, y, z);
        if (Spreads.water == null) { Spreads.water = ASKED; HyperAround.learnWater(); }
        return SpreadNative.slopes(Moves.maps(), Moves.mapWords(), ATA, 11, HyperAround.WATERSA, 256, x, y, z);
    }

    // The search of spread.blood, over the sections themselves.

    private static final int FLOWS = 1, FALL = 2, ASKS = 4, PASSED = 8;
    private static final int[] STEP = { -11, 1, 11, -1 };
    private static final byte[] CELLS = new byte[121];
    private static int[] edge = new int[48], then = new int[48];

    private static int cell(int x, int y, int z) {
        int c = look(x, y, z);
        if ((c & (SOURCE | WHOLE)) != 0) return 0;
        if ((c & EMPTY) == 0 || (c & OWN) != 0) return ASKS;
        if ((c & HOLDS) == 0) return 0;
        int b = look(x, y - 1, z);
        if ((b & TURNS) != 0) return ASKS;
        if ((b & WHOLE) != 0) return FLOWS;
        if ((b & EMPTY) == 0) return ASKS;
        if ((b & WATER) != 0) return FLOWS | FALL;
        if ((b & OWN) != 0) return ASKS;
        return (b & HOLDS) != 0 ? FLOWS | FALL : FLOWS;
    }

    private static long walk(int x, int y, int z) {
        byte[] cells = CELLS;
        Arrays.fill(cells, (byte) -1);
        long out = 1L << 60;
        for (int side = 0; side < 4; side++) {
            if (side > 0) for (int i = 0; i < 121; i++) if (cells[i] > 0) cells[i] &= ~PASSED;
            int far = NEVER, n = 1;
            edge[0] = 60;
            search:
            for (int depth = 0; n > 0 && depth <= 4; depth++) {
                int m = 0;
                for (int i = 0; i < n; i++) for (int d = 0; d < 4; d++) {
                    if (depth == 0 && d != side || depth == 1 && d == (side + 2) % 4) continue;
                    int to = edge[i] + STEP[d], c = cells[to];
                    if (c < 0) {
                        int cx = x + to % 11 - 5, cz = z + to / 11 - 5;
                        cells[to] = (byte) (c = cell(cx, y, cz));
                        out |= 1L << 44 + ((cz >> 4) - firstZ) * 2 + (cx >> 4) - firstX;
                    }
                    if ((c & ASKS) != 0) return 1;
                    if ((c & FLOWS) == 0 || (c & PASSED) != 0) continue;
                    if ((c & FALL) != 0) { far = depth; break search; }
                    cells[to] = (byte) (c | PASSED);
                    then[m++] = to;
                }
                if (depth == 0 && m > 0) far = FAR;
                int[] was = edge;
                edge = then;
                then = was;
                n = m;
            }
            out |= (long) far << side * 11;
        }
        return out;
    }
}
