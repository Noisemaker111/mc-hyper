package mchyper.bridge;

import java.lang.reflect.*;
import java.util.*;
import net.minecraft.core.*;
import net.minecraft.resources.ResourceKey;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.structure.*;
import net.minecraft.world.level.levelgen.structure.structures.*;
import net.minecraft.world.level.storage.loot.LootTable;

/**
 * What the game's hand-built pieces do, step by step: each piece builds itself here with its building methods replaced by ones that
 * write down what they are asked. Nine numbers a step: what, from x, y, z, to x, y, z, and two more. What: 0 a box of its shell and its
 * inside, 1 the same but only where there is no air, 2 a column down to the ground, 3 a box of either block at random, 4 a chest of a
 * loot, 5 a dispenser and its loot, 6 a coin is tossed, 7 a block or another by that coin, 8 a block or another by a draw of its own,
 * 9 a spawner of blazes.
 */
public final class PieceSteps {
    static final List<String> loot = new ArrayList<>(List.of("chests/simple_dungeon", "archaeology/desert_well"));
    static int loot(ResourceKey<LootTable> k) { String s = k.location().getPath(); if (!loot.contains(s)) loot.add(s); return loot.indexOf(s); }
    static int id(BlockState s) { return Block.getId(s); }

    static final class Pad {
        final List<int[]> steps = new ArrayList<>(); final boolean other; int drawn;
        Pad(boolean other) { this.other = other; }
        void add(int... v) { steps.add(v); }
        void block(BlockState s, int x, int y, int z) { add(drawn != 0 ? drawn : 0, x, y, z, x, y, z, id(s), id(s)); drawn = 0; }
        void mixed(int x0, int y0, int z0, int x1, int y1, int z1, boolean on, StructurePiece.BlockSelector pick) {
            if (on) throw new IllegalStateException("mixed over air");
            pick.next(random(0f, false), 0, 0, 0, false); int a = id(pick.getNext()); pick.next(random(0.3999f, false), 0, 0, 0, false); if (id(pick.getNext()) != a) throw new IllegalStateException("odds");
            pick.next(random(0.4f, false), 0, 0, 0, false); add(3, x0, y0, z0, x1, y1, z1, a, id(pick.getNext()));
        }
        RandomSource random(float f, boolean loose) {
            return (RandomSource) Proxy.newProxyInstance(PieceSteps.class.getClassLoader(), new Class<?>[]{RandomSource.class}, (me, m, v) -> switch (m.getName()) {
                case "nextFloat" -> { if (loose) drawn = 8; yield f; }
                case "nextBoolean" -> { add(6, 0, 0, 0, 0, 0, 0, 0, 0); yield other; }
                case "nextInt" -> 0;
                case "forkPositional", "at", "nextLong" -> throw new IllegalStateException(m.toString());
                default -> InvocationHandler.invokeDefault(me, m, v);
            });
        }
        WorldGenLevel level() {
            RandomSource r = random(other ? 0.3299f : 0.33f, true);
            return (WorldGenLevel) Proxy.newProxyInstance(PieceSteps.class.getClassLoader(), new Class<?>[]{WorldGenLevel.class}, (me, m, v) -> switch (m.getName()) {
                case "getRandom" -> r;
                case "getSeed" -> 0L;
                case "getHeightmapPos" -> v[1];
                case "getMaxBuildHeight" -> 320;
                case "setBlock" -> { BlockPos q = (BlockPos) v[0]; if (((BlockState) v[1]).getBlock() != Blocks.SPAWNER) throw new IllegalStateException("" + v[1]); int z = ROOM.maxZ() - q.getZ(); add(9, q.getX(), q.getY(), z, q.getX(), q.getY(), z, id((BlockState) v[1]), 0); yield true; }
                case "getBlockEntity", "scheduleTick" -> null;
                default -> throw new IllegalStateException(m.toString());
            });
        }
    }
    static final class Hut extends SwampHutPiece {
        final Pad p; Hut(Pad p) { super(p.random(0, false), 0, 0); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.add(on ? 1 : 0, x0, y0, z0, x1, y1, z1, id(s), id(t)); }
        @Override protected void fillColumnDown(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.add(2, x, y, z, x, y, z, id(s), id(s)); }
    }
    static final class Pyramid extends DesertPyramidPiece {
        final Pad p; Pyramid(Pad p) { super(p.random(0, false), 0, 0); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.add(on ? 1 : 0, x0, y0, z0, x1, y1, z1, id(s), id(t)); }
        @Override protected void fillColumnDown(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.add(2, x, y, z, x, y, z, id(s), id(s)); }
        @Override protected boolean createChest(WorldGenLevel l, BoundingBox b, RandomSource r, int x, int y, int z, ResourceKey<LootTable> k) { p.add(4, x, y, z, x, y, z, 0, loot(k)); return true; }
    }
    static final class Temple extends JungleTemplePiece {
        final Pad p; Temple(Pad p) { super(p.random(0, false), 0, 0); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.add(on ? 1 : 0, x0, y0, z0, x1, y1, z1, id(s), id(t)); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, boolean on, RandomSource r, StructurePiece.BlockSelector pick) { p.mixed(x0, y0, z0, x1, y1, z1, on, pick); }
        @Override protected void fillColumnDown(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.add(2, x, y, z, x, y, z, id(s), id(s)); }
        @Override protected boolean createChest(WorldGenLevel l, BoundingBox b, RandomSource r, int x, int y, int z, ResourceKey<LootTable> k) { p.add(4, x, y, z, x, y, z, 0, loot(k)); return true; }
        @Override protected boolean createDispenser(WorldGenLevel l, BoundingBox b, RandomSource r, int x, int y, int z, Direction d, ResourceKey<LootTable> k) { p.add(5, x, y, z, x, y, z, id(Blocks.DISPENSER.defaultBlockState().setValue(DispenserBlock.FACING, d)), loot(k)); return true; }
    }
    /** The box a fortress's pieces are built in here. */
    static final BoundingBox ROOM = new BoundingBox(0, 0, 0, 18, 18, 18);
    static final class Fort0 extends NetherFortressPieces.BridgeStraight {
        final Pad p; Fort0(Pad p) { super(0, p.random(0, false), ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.add(on ? 1 : 0, x0, y0, z0, x1, y1, z1, id(s), id(t)); }
        @Override protected void fillColumnDown(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.add(2, x, y, z, x, y, z, id(s), id(s)); }
    }
    static final class Fort1 extends NetherFortressPieces.BridgeCrossing {
        final Pad p; Fort1(Pad p) { super(0, ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.add(on ? 1 : 0, x0, y0, z0, x1, y1, z1, id(s), id(t)); }
        @Override protected void fillColumnDown(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.add(2, x, y, z, x, y, z, id(s), id(s)); }
    }
    static final class Fort2 extends NetherFortressPieces.RoomCrossing {
        final Pad p; Fort2(Pad p) { super(0, ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.add(on ? 1 : 0, x0, y0, z0, x1, y1, z1, id(s), id(t)); }
        @Override protected void fillColumnDown(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.add(2, x, y, z, x, y, z, id(s), id(s)); }
    }
    static final class Fort3 extends NetherFortressPieces.StairsRoom {
        final Pad p; Fort3(Pad p) { super(0, ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.add(on ? 1 : 0, x0, y0, z0, x1, y1, z1, id(s), id(t)); }
        @Override protected void fillColumnDown(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.add(2, x, y, z, x, y, z, id(s), id(s)); }
    }
    static final class Fort4 extends NetherFortressPieces.MonsterThrone {
        final Pad p; Fort4(Pad p) { super(0, ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.add(on ? 1 : 0, x0, y0, z0, x1, y1, z1, id(s), id(t)); }
        @Override protected void fillColumnDown(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.add(2, x, y, z, x, y, z, id(s), id(s)); }
    }
    static final class Fort5 extends NetherFortressPieces.CastleEntrance {
        final Pad p; Fort5(Pad p) { super(0, p.random(0, false), ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.add(on ? 1 : 0, x0, y0, z0, x1, y1, z1, id(s), id(t)); }
        @Override protected void fillColumnDown(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.add(2, x, y, z, x, y, z, id(s), id(s)); }
    }
    static final class Fort6 extends NetherFortressPieces.CastleSmallCorridorPiece {
        final Pad p; Fort6(Pad p) { super(0, ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.add(on ? 1 : 0, x0, y0, z0, x1, y1, z1, id(s), id(t)); }
        @Override protected void fillColumnDown(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.add(2, x, y, z, x, y, z, id(s), id(s)); }
    }
    static final class Fort7 extends NetherFortressPieces.CastleSmallCorridorCrossingPiece {
        final Pad p; Fort7(Pad p) { super(0, ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.add(on ? 1 : 0, x0, y0, z0, x1, y1, z1, id(s), id(t)); }
        @Override protected void fillColumnDown(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.add(2, x, y, z, x, y, z, id(s), id(s)); }
    }
    static final class Fort8 extends NetherFortressPieces.CastleSmallCorridorRightTurnPiece {
        final Pad p; Fort8(Pad p) { super(0, p.random(0, false), ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.add(on ? 1 : 0, x0, y0, z0, x1, y1, z1, id(s), id(t)); }
        @Override protected void fillColumnDown(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.add(2, x, y, z, x, y, z, id(s), id(s)); }
        @Override protected boolean createChest(WorldGenLevel l, BoundingBox b, RandomSource r, int x, int y, int z, ResourceKey<LootTable> k) { p.add(4, x, y, z, x, y, z, 0, loot(k)); return true; }
    }
    static final class Fort9 extends NetherFortressPieces.CastleSmallCorridorLeftTurnPiece {
        final Pad p; Fort9(Pad p) { super(0, p.random(0, false), ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.add(on ? 1 : 0, x0, y0, z0, x1, y1, z1, id(s), id(t)); }
        @Override protected void fillColumnDown(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.add(2, x, y, z, x, y, z, id(s), id(s)); }
        @Override protected boolean createChest(WorldGenLevel l, BoundingBox b, RandomSource r, int x, int y, int z, ResourceKey<LootTable> k) { p.add(4, x, y, z, x, y, z, 0, loot(k)); return true; }
    }
    static final class Fort10 extends NetherFortressPieces.CastleCorridorStairsPiece {
        final Pad p; Fort10(Pad p) { super(0, ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.add(on ? 1 : 0, x0, y0, z0, x1, y1, z1, id(s), id(t)); }
        @Override protected void fillColumnDown(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.add(2, x, y, z, x, y, z, id(s), id(s)); }
    }
    static final class Fort11 extends NetherFortressPieces.CastleCorridorTBalconyPiece {
        final Pad p; Fort11(Pad p) { super(0, ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.add(on ? 1 : 0, x0, y0, z0, x1, y1, z1, id(s), id(t)); }
        @Override protected void fillColumnDown(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.add(2, x, y, z, x, y, z, id(s), id(s)); }
    }
    static final class Fort12 extends NetherFortressPieces.CastleStalkRoom {
        final Pad p; Fort12(Pad p) { super(0, ROOM, Direction.NORTH); this.p = p; }
        @Override protected void placeBlock(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.block(s, x, y, z); }
        @Override protected void generateBox(WorldGenLevel l, BoundingBox b, int x0, int y0, int z0, int x1, int y1, int z1, BlockState s, BlockState t, boolean on) { p.add(on ? 1 : 0, x0, y0, z0, x1, y1, z1, id(s), id(t)); }
        @Override protected void fillColumnDown(WorldGenLevel l, BlockState s, int x, int y, int z, BoundingBox b) { p.add(2, x, y, z, x, y, z, id(s), id(s)); }
    }

    static final List<String> sand = new ArrayList<>();
    static StructurePiece make(int kind, Pad p) { return kind == 0 ? new Hut(p) : kind == 1 ? new Pyramid(p) : kind == 2 ? new Temple(p) : switch (kind - 3) { case 0 -> new Fort0(p); case 1 -> new Fort1(p); case 2 -> new Fort2(p); case 3 -> new Fort3(p); case 4 -> new Fort4(p); case 5 -> new Fort5(p); case 6 -> new Fort6(p); case 7 -> new Fort7(p); case 8 -> new Fort8(p); case 9 -> new Fort9(p); case 10 -> new Fort10(p); case 11 -> new Fort11(p); default -> new Fort12(p); }; }
    /** A piece's steps. Built twice, with the draws the one way and the other, it shows which blocks hang on them. */
    static List<String> of(int kind) {
        Pad a = new Pad(true), b = new Pad(false);
        for (Pad p : new Pad[]{a, b}) {
            StructurePiece s = make(kind, p);
            // as big as the game makes it, facing north, so that its places count from the box's corner
            if (s.getOrientation() != Direction.NORTH) throw new IllegalStateException("way " + s.getOrientation());
            if (s instanceof SwampHutPiece) for (String f : new String[]{"spawnedWitch", "spawnedCat"}) try { Field g = SwampHutPiece.class.getDeclaredField(f); g.setAccessible(true); g.set(s, true); } catch (Exception e) { throw new RuntimeException(e); }
            var box = new BoundingBox(-99, -64, -99, 99, 320, 99);
            s.postProcess(p.level(), null, null, p.random(0, false), box, new ChunkPos(0, 0), BlockPos.ZERO);
            if (p == a && s instanceof DesertPyramidPiece d) for (BlockPos q : d.getPotentialSuspiciousSandWorldPositions()) for (int v : new int[]{q.getX(), q.getY() - d.getBoundingBox().minY(), d.getBoundingBox().maxZ() - q.getZ()}) sand.add("" + v);
        }
        List<String> out = new ArrayList<>();
        if (a.steps.size() != b.steps.size()) throw new IllegalStateException("steps " + a.steps.size() + " " + b.steps.size());
        for (int i = 0; i < a.steps.size(); i++) {
            int[] v = a.steps.get(i).clone(), w = b.steps.get(i);
            if (v[7] != w[7]) { if (v[0] == 0) v[0] = 7; v[8] = w[7]; } else if (v[0] == 8) throw new IllegalStateException("a draw for nothing");
            for (int x : v) out.add("" + x);
        }
        return out;
    }
}
