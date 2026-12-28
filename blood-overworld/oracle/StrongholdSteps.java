package net.minecraft.world.level.levelgen.structure.structures;

import java.lang.reflect.*;
import java.util.*;
import net.minecraft.core.*;
import net.minecraft.resources.ResourceKey;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.structure.*;
import net.minecraft.world.level.storage.loot.LootTable;

/**
 * What the game's stronghold pieces do, step by step, as `mchyper.bridge.PieceSteps` writes down the other hand-built ones: nine
 * numbers a step, what, from x, y, z, to x, y, z, and two more. What, beside the 0, 4 and 9 of `PieceSteps`: 10 a box of worn
 * stone bricks round cave air, 11 the same but only where there is no air, 12 a box where each block is put by a chance (in
 * thousandths, the last number), 13 a block put by a chance, 14 a door (0 the piece's own, else 1 more than its kind), 15 a block or
 * another, the other by a chance of one in ten, 16 a block put when every 15 of the piece came out the other.
 */
public final class StrongholdSteps {
    /** The pieces in the order of the game's weights, each in all the ways it can be built. */
    static final Class<?>[] KINDS = {StrongholdPieces.Straight.class, StrongholdPieces.PrisonHall.class, StrongholdPieces.LeftTurn.class, StrongholdPieces.RightTurn.class, StrongholdPieces.RoomCrossing.class,
        StrongholdPieces.StraightStairsDown.class, StrongholdPieces.StairsDown.class, StrongholdPieces.FiveCrossing.class, StrongholdPieces.ChestCorridor.class, StrongholdPieces.Library.class, StrongholdPieces.PortalRoom.class};
    static final int[] WAYS = {4, 1, 2, 2, 5, 1, 1, 16, 1, 2, 1};
    static final BoundingBox ROOM = new BoundingBox(0, 0, 0, 18, 18, 18);
    static int id(BlockState s) { return Block.getId(s); }

    /** Where the steps go; every piece below hands its building methods to it. */
    public static final class Pad {
        public final List<int[]> steps = new ArrayList<>(); final java.util.function.ToIntFunction<ResourceKey<LootTable>> loot; final float draw;
        Pad(float draw, java.util.function.ToIntFunction<ResourceKey<LootTable>> loot) { this.draw = draw; this.loot = loot; }
        void add(int... v) { steps.add(v); }
        void block(BlockState s, int x, int y, int z) { add(0, x, y, z, x, y, z, id(s), id(s)); }
        void box(int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { if (on) throw new IllegalStateException("over air"); add(0, x0, y0, z0, x1, y1, z1, id(s), id(t)); }
        void worn(int x0, int y0, int z0, int x1, int y1, int z1, boolean on, StructurePiece.BlockSelector pick) { if (pick != StrongholdPieces.SMOOTH_STONE_SELECTOR) throw new IllegalStateException("bricks"); add(on ? 11 : 10, x0, y0, z0, x1, y1, z1, 0, 0); }
        void maybe(float f, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean a, boolean b) { if (a || b || s != t) throw new IllegalStateException("maybe"); add(12, x0, y0, z0, x1, y1, z1, id(s), Math.round(f * 1000)); }
        void one(float f, int x, int y, int z, BlockState s) { add(13, x, y, z, x, y, z, id(s), Math.round(f * 1000)); }
        RandomSource random() {
            return (RandomSource) Proxy.newProxyInstance(StrongholdSteps.class.getClassLoader(), new Class<?>[]{RandomSource.class}, (me, m, v) -> switch (m.getName()) {
                case "nextFloat" -> draw; case "nextInt" -> 0; case "nextBoolean" -> false;
                default -> throw new IllegalStateException(m.toString());
            });
        }
        WorldGenLevel level() {
            return (WorldGenLevel) Proxy.newProxyInstance(StrongholdSteps.class.getClassLoader(), new Class<?>[]{WorldGenLevel.class}, (me, m, v) -> switch (m.getName()) {
                case "setBlock" -> { BlockPos q = (BlockPos) v[0]; if (((BlockState) v[1]).getBlock() != Blocks.SPAWNER) throw new IllegalStateException("" + v[1]); int z = ROOM.maxZ() - q.getZ(); add(9, q.getX(), q.getY(), z, q.getX(), q.getY(), z, id((BlockState) v[1]), 6); yield true; }
                case "getBlockEntity" -> null;
                default -> throw new IllegalStateException(m.toString());
            });
        }
    }

    static final class P0 extends StrongholdPieces.Straight {
        final Pad p; P0(Pad p) { super(0, p.random(), ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.box(x0, y0, z0, x1, y1, z1, s, t, on); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, boolean on, RandomSource r, StructurePiece.BlockSelector pick) { p.worn(x0, y0, z0, x1, y1, z1, on, pick); }
        @Override protected void generateMaybeBox(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean a, boolean c) { p.maybe(f, x0, y0, z0, x1, y1, z1, s, t, a, c); }
        @Override protected void maybeGenerateBlock(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x, int y, int z, BlockState s) { p.one(f, x, y, z, s); }
        @Override protected boolean createChest(WorldGenLevel l, BoundingBox b, RandomSource r, int x, int y, int z, ResourceKey<LootTable> k) { p.add(4, x, y, z, x, y, z, 0, p.loot.applyAsInt(k)); return true; }
        @Override protected void generateSmallDoor(WorldGenLevel l, RandomSource r, BoundingBox b, SmallDoorType d, int x, int y, int z) { p.add(14, x, y, z, x, y, z, d == SmallDoorType.WOOD_DOOR ? 0 : d.ordinal() + 1, 0); }
    }
    static final class P1 extends StrongholdPieces.PrisonHall {
        final Pad p; P1(Pad p) { super(0, p.random(), ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.box(x0, y0, z0, x1, y1, z1, s, t, on); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, boolean on, RandomSource r, StructurePiece.BlockSelector pick) { p.worn(x0, y0, z0, x1, y1, z1, on, pick); }
        @Override protected void generateMaybeBox(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean a, boolean c) { p.maybe(f, x0, y0, z0, x1, y1, z1, s, t, a, c); }
        @Override protected void maybeGenerateBlock(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x, int y, int z, BlockState s) { p.one(f, x, y, z, s); }
        @Override protected boolean createChest(WorldGenLevel l, BoundingBox b, RandomSource r, int x, int y, int z, ResourceKey<LootTable> k) { p.add(4, x, y, z, x, y, z, 0, p.loot.applyAsInt(k)); return true; }
        @Override protected void generateSmallDoor(WorldGenLevel l, RandomSource r, BoundingBox b, SmallDoorType d, int x, int y, int z) { p.add(14, x, y, z, x, y, z, d == SmallDoorType.WOOD_DOOR ? 0 : d.ordinal() + 1, 0); }
        void door(int d) { super.generateSmallDoor(null, null, null, SmallDoorType.values()[d], 0, 0, 0); }
        static Object own() { return SmallDoorType.WOOD_DOOR; }
    }
    static final class P2 extends StrongholdPieces.LeftTurn {
        final Pad p; P2(Pad p) { super(0, p.random(), ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.box(x0, y0, z0, x1, y1, z1, s, t, on); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, boolean on, RandomSource r, StructurePiece.BlockSelector pick) { p.worn(x0, y0, z0, x1, y1, z1, on, pick); }
        @Override protected void generateMaybeBox(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean a, boolean c) { p.maybe(f, x0, y0, z0, x1, y1, z1, s, t, a, c); }
        @Override protected void maybeGenerateBlock(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x, int y, int z, BlockState s) { p.one(f, x, y, z, s); }
        @Override protected boolean createChest(WorldGenLevel l, BoundingBox b, RandomSource r, int x, int y, int z, ResourceKey<LootTable> k) { p.add(4, x, y, z, x, y, z, 0, p.loot.applyAsInt(k)); return true; }
        @Override protected void generateSmallDoor(WorldGenLevel l, RandomSource r, BoundingBox b, SmallDoorType d, int x, int y, int z) { p.add(14, x, y, z, x, y, z, d == SmallDoorType.WOOD_DOOR ? 0 : d.ordinal() + 1, 0); }
    }
    static final class P3 extends StrongholdPieces.RightTurn {
        final Pad p; P3(Pad p) { super(0, p.random(), ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.box(x0, y0, z0, x1, y1, z1, s, t, on); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, boolean on, RandomSource r, StructurePiece.BlockSelector pick) { p.worn(x0, y0, z0, x1, y1, z1, on, pick); }
        @Override protected void generateMaybeBox(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean a, boolean c) { p.maybe(f, x0, y0, z0, x1, y1, z1, s, t, a, c); }
        @Override protected void maybeGenerateBlock(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x, int y, int z, BlockState s) { p.one(f, x, y, z, s); }
        @Override protected boolean createChest(WorldGenLevel l, BoundingBox b, RandomSource r, int x, int y, int z, ResourceKey<LootTable> k) { p.add(4, x, y, z, x, y, z, 0, p.loot.applyAsInt(k)); return true; }
        @Override protected void generateSmallDoor(WorldGenLevel l, RandomSource r, BoundingBox b, SmallDoorType d, int x, int y, int z) { p.add(14, x, y, z, x, y, z, d == SmallDoorType.WOOD_DOOR ? 0 : d.ordinal() + 1, 0); }
    }
    static final class P4 extends StrongholdPieces.RoomCrossing {
        final Pad p; P4(Pad p) { super(0, p.random(), ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.box(x0, y0, z0, x1, y1, z1, s, t, on); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, boolean on, RandomSource r, StructurePiece.BlockSelector pick) { p.worn(x0, y0, z0, x1, y1, z1, on, pick); }
        @Override protected void generateMaybeBox(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean a, boolean c) { p.maybe(f, x0, y0, z0, x1, y1, z1, s, t, a, c); }
        @Override protected void maybeGenerateBlock(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x, int y, int z, BlockState s) { p.one(f, x, y, z, s); }
        @Override protected boolean createChest(WorldGenLevel l, BoundingBox b, RandomSource r, int x, int y, int z, ResourceKey<LootTable> k) { p.add(4, x, y, z, x, y, z, 0, p.loot.applyAsInt(k)); return true; }
        @Override protected void generateSmallDoor(WorldGenLevel l, RandomSource r, BoundingBox b, SmallDoorType d, int x, int y, int z) { p.add(14, x, y, z, x, y, z, d == SmallDoorType.WOOD_DOOR ? 0 : d.ordinal() + 1, 0); }
    }
    static final class P5 extends StrongholdPieces.StraightStairsDown {
        final Pad p; P5(Pad p) { super(0, p.random(), ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.box(x0, y0, z0, x1, y1, z1, s, t, on); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, boolean on, RandomSource r, StructurePiece.BlockSelector pick) { p.worn(x0, y0, z0, x1, y1, z1, on, pick); }
        @Override protected void generateMaybeBox(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean a, boolean c) { p.maybe(f, x0, y0, z0, x1, y1, z1, s, t, a, c); }
        @Override protected void maybeGenerateBlock(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x, int y, int z, BlockState s) { p.one(f, x, y, z, s); }
        @Override protected boolean createChest(WorldGenLevel l, BoundingBox b, RandomSource r, int x, int y, int z, ResourceKey<LootTable> k) { p.add(4, x, y, z, x, y, z, 0, p.loot.applyAsInt(k)); return true; }
        @Override protected void generateSmallDoor(WorldGenLevel l, RandomSource r, BoundingBox b, SmallDoorType d, int x, int y, int z) { p.add(14, x, y, z, x, y, z, d == SmallDoorType.WOOD_DOOR ? 0 : d.ordinal() + 1, 0); }
    }
    static final class P6 extends StrongholdPieces.StairsDown {
        final Pad p; P6(Pad p) { super(0, p.random(), ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.box(x0, y0, z0, x1, y1, z1, s, t, on); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, boolean on, RandomSource r, StructurePiece.BlockSelector pick) { p.worn(x0, y0, z0, x1, y1, z1, on, pick); }
        @Override protected void generateMaybeBox(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean a, boolean c) { p.maybe(f, x0, y0, z0, x1, y1, z1, s, t, a, c); }
        @Override protected void maybeGenerateBlock(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x, int y, int z, BlockState s) { p.one(f, x, y, z, s); }
        @Override protected boolean createChest(WorldGenLevel l, BoundingBox b, RandomSource r, int x, int y, int z, ResourceKey<LootTable> k) { p.add(4, x, y, z, x, y, z, 0, p.loot.applyAsInt(k)); return true; }
        @Override protected void generateSmallDoor(WorldGenLevel l, RandomSource r, BoundingBox b, SmallDoorType d, int x, int y, int z) { p.add(14, x, y, z, x, y, z, d == SmallDoorType.WOOD_DOOR ? 0 : d.ordinal() + 1, 0); }
    }
    static final class P7 extends StrongholdPieces.FiveCrossing {
        final Pad p; P7(Pad p) { super(0, p.random(), ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.box(x0, y0, z0, x1, y1, z1, s, t, on); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, boolean on, RandomSource r, StructurePiece.BlockSelector pick) { p.worn(x0, y0, z0, x1, y1, z1, on, pick); }
        @Override protected void generateMaybeBox(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean a, boolean c) { p.maybe(f, x0, y0, z0, x1, y1, z1, s, t, a, c); }
        @Override protected void maybeGenerateBlock(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x, int y, int z, BlockState s) { p.one(f, x, y, z, s); }
        @Override protected boolean createChest(WorldGenLevel l, BoundingBox b, RandomSource r, int x, int y, int z, ResourceKey<LootTable> k) { p.add(4, x, y, z, x, y, z, 0, p.loot.applyAsInt(k)); return true; }
        @Override protected void generateSmallDoor(WorldGenLevel l, RandomSource r, BoundingBox b, SmallDoorType d, int x, int y, int z) { p.add(14, x, y, z, x, y, z, d == SmallDoorType.WOOD_DOOR ? 0 : d.ordinal() + 1, 0); }
    }
    static final class P8 extends StrongholdPieces.ChestCorridor {
        final Pad p; P8(Pad p) { super(0, p.random(), ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.box(x0, y0, z0, x1, y1, z1, s, t, on); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, boolean on, RandomSource r, StructurePiece.BlockSelector pick) { p.worn(x0, y0, z0, x1, y1, z1, on, pick); }
        @Override protected void generateMaybeBox(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean a, boolean c) { p.maybe(f, x0, y0, z0, x1, y1, z1, s, t, a, c); }
        @Override protected void maybeGenerateBlock(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x, int y, int z, BlockState s) { p.one(f, x, y, z, s); }
        @Override protected boolean createChest(WorldGenLevel l, BoundingBox b, RandomSource r, int x, int y, int z, ResourceKey<LootTable> k) { p.add(4, x, y, z, x, y, z, 0, p.loot.applyAsInt(k)); return true; }
        @Override protected void generateSmallDoor(WorldGenLevel l, RandomSource r, BoundingBox b, SmallDoorType d, int x, int y, int z) { p.add(14, x, y, z, x, y, z, d == SmallDoorType.WOOD_DOOR ? 0 : d.ordinal() + 1, 0); }
    }
    static final class P9 extends StrongholdPieces.Library {
        final Pad p; P9(Pad p) { super(0, p.random(), ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.box(x0, y0, z0, x1, y1, z1, s, t, on); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, boolean on, RandomSource r, StructurePiece.BlockSelector pick) { p.worn(x0, y0, z0, x1, y1, z1, on, pick); }
        @Override protected void generateMaybeBox(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean a, boolean c) { p.maybe(f, x0, y0, z0, x1, y1, z1, s, t, a, c); }
        @Override protected void maybeGenerateBlock(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x, int y, int z, BlockState s) { p.one(f, x, y, z, s); }
        @Override protected boolean createChest(WorldGenLevel l, BoundingBox b, RandomSource r, int x, int y, int z, ResourceKey<LootTable> k) { p.add(4, x, y, z, x, y, z, 0, p.loot.applyAsInt(k)); return true; }
        @Override protected void generateSmallDoor(WorldGenLevel l, RandomSource r, BoundingBox b, SmallDoorType d, int x, int y, int z) { p.add(14, x, y, z, x, y, z, d == SmallDoorType.WOOD_DOOR ? 0 : d.ordinal() + 1, 0); }
    }
    static final class P10 extends StrongholdPieces.PortalRoom {
        final Pad p; P10(Pad p) { super(0, ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.box(x0, y0, z0, x1, y1, z1, s, t, on); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, boolean on, RandomSource r, StructurePiece.BlockSelector pick) { p.worn(x0, y0, z0, x1, y1, z1, on, pick); }
        @Override protected void generateMaybeBox(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean a, boolean c) { p.maybe(f, x0, y0, z0, x1, y1, z1, s, t, a, c); }
        @Override protected void maybeGenerateBlock(WorldGenLevel l, BoundingBox b, RandomSource r, float f, int x, int y, int z, BlockState s) { p.one(f, x, y, z, s); }
        @Override protected boolean createChest(WorldGenLevel l, BoundingBox b, RandomSource r, int x, int y, int z, ResourceKey<LootTable> k) { p.add(4, x, y, z, x, y, z, 0, p.loot.applyAsInt(k)); return true; }
        @Override protected void generateSmallDoor(WorldGenLevel l, RandomSource r, BoundingBox b, SmallDoorType d, int x, int y, int z) { p.add(14, x, y, z, x, y, z, d == SmallDoorType.WOOD_DOOR ? 0 : d.ordinal() + 1, 0); }
    }
    static StructurePiece make(int kind, Pad p) {
        return switch (kind) { case 0 -> new P0(p); case 1 -> new P1(p); case 2 -> new P2(p); case 3 -> new P3(p); case 4 -> new P4(p); case 5 -> new P5(p); case 6 -> new P6(p); case 7 -> new P7(p); case 8 -> new P8(p); case 9 -> new P9(p); case 10 -> new P10(p); default -> throw new IllegalStateException(); };
    }
    static void set(Object o, String field, Object v) {
        for (Class<?> c = o.getClass(); c != null; c = c.getSuperclass()) try { Field f = c.getDeclaredField(field); f.setAccessible(true); f.set(o, v); return; } catch (NoSuchFieldException e) { } catch (IllegalAccessException e) { throw new RuntimeException(e); }
        throw new IllegalStateException(field);
    }
    static List<int[]> run(int kind, int way, float draw, java.util.function.ToIntFunction<ResourceKey<LootTable>> loot) {
        Pad p = new Pad(draw, loot);
        StructurePiece s = make(kind, p);
        set(s, "entryDoor", P1.own());
        switch (kind) {
            case 0 -> { set(s, "leftChild", (way & 1) != 0); set(s, "rightChild", (way & 2) != 0); }
            case 2, 3 -> s.setOrientation(way == 0 ? Direction.NORTH : Direction.SOUTH);
            case 4 -> set(s, "type", way);
            case 7 -> { set(s, "leftLow", (way & 1) != 0); set(s, "leftHigh", (way & 2) != 0); set(s, "rightLow", (way & 4) != 0); set(s, "rightHigh", (way & 8) != 0); }
            case 9 -> set(s, "isTall", way == 1);
            default -> { }
        }
        s.postProcess(p.level(), null, null, p.random(), new BoundingBox(-99, -99, -99, 99, 99, 99), new ChunkPos(0, 0), BlockPos.ZERO);
        return p.steps;
    }
    /** Every way of every piece, one list each: with the draws the one way and the other, it shows the portal's eyes. */
    public static List<List<int[]>> all(java.util.function.ToIntFunction<ResourceKey<LootTable>> loot) {
        List<List<int[]>> out = new ArrayList<>();
        for (int kind = 0; kind < KINDS.length; kind++) for (int way = 0; way < WAYS[kind]; way++) {
            List<int[]> a = run(kind, way, 0f, loot), b = run(kind, way, 1f, loot), both = new ArrayList<>();
            int i = 0;
            for (int[] w : b) {
                int[] v = i < a.size() ? a.get(i) : null;
                if (v != null && Arrays.equals(v, w)) { both.add(w); i++; continue; }
                w = w.clone();
                if (v != null && Arrays.equals(Arrays.copyOf(v, 7), Arrays.copyOf(w, 7))) { w[0] = 15; w[8] = w[7]; w[7] = v[7]; i++; } else w[0] = 16;
                both.add(w);
            }
            if (i != a.size()) throw new IllegalStateException("draws of " + KINDS[kind]);
            out.add(both);
        }
        return out;
    }
    /** The kinds of door, each at the corner it is put at. */
    public static List<List<int[]>> doors() {
        List<List<int[]>> out = new ArrayList<>();
        for (int d = 0; d < 4; d++) { Pad p = new Pad(0f, k -> 0); new P1(p).door(d); out.add(p.steps); }
        return out;
    }
}
