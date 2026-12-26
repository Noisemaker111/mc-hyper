package mchyper.bridge;

import java.util.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.tags.BlockTags;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.*;
import net.minecraft.world.level.levelgen.structure.Structure;
import net.minecraft.world.level.levelgen.structure.structures.*;
import net.minecraft.world.phys.shapes.*;

/** What the structures made of templates need to know of blocks: how built ones take their shape, hold water and wear down. Part of structures_1211.blood. */
final class ShapeTables {
    static int id(BlockState s) { return Block.getId(s); }
    static Object field(Object o, String f) { return TerrainGraph.get(o, f); }
    static VoxelShape test(String n) { return (VoxelShape) FeatureTables.shared(WallBlock.class, n); }

    /** How a block takes its shape from those beside it: 0 it does not, but holds water. */
    static int kind(Block b) {
        return b instanceof StairBlock ? 1 : b instanceof IronBarsBlock ? 2 : b instanceof WallBlock ? 3 : b instanceof DoorBlock ? 4 : b instanceof BedBlock ? 5 : b instanceof ChestBlock ? 6 : b instanceof LadderBlock ? 7
            : b instanceof WallTorchBlock || b instanceof RedstoneWallTorchBlock ? 8 : b instanceof BaseTorchBlock ? 9 : b instanceof WallSignBlock || b instanceof WallBannerBlock ? 10 : b instanceof MagmaBlock ? 11 : b == Blocks.NETHER_BRICK_FENCE ? 13 : b instanceof FenceBlock ? 12 : b instanceof DirtPathBlock || b instanceof FarmBlock ? 14 : b instanceof CropBlock || b instanceof StemBlock || b instanceof AttachedStemBlock ? 15 : 0;
    }
    static void write(List<String> names, Map<String, Structure> byFile) {
        List<String> rows = new ArrayList<>(), marks = new ArrayList<>(), setups = new ArrayList<>(), at = new ArrayList<>();
        VoxelShape[] over = {test("NORTH_TEST"), test("SOUTH_TEST"), test("WEST_TEST"), test("EAST_TEST"), test("POST_TEST")};
        Direction[] side = {Direction.NORTH, Direction.SOUTH, Direction.WEST, Direction.EAST};
        long was = -1; int run = 0;
        for (int i = 0; i < Block.BLOCK_STATE_REGISTRY.size(); i++) {
            BlockState s = Block.stateById(i); Block b = s.getBlock(); var no = EmptyBlockGetter.INSTANCE; long m = 0;
            VoxelShape hard = s.getCollisionShape(no, BlockPos.ZERO), foot = hard.getFaceShape(Direction.DOWN);
            for (int k = 0; k < 5; k++) if (!Shapes.joinIsNotEmpty(over[k], foot, BooleanOp.ONLY_FIRST)) m |= 1 << k;
            if (s.is(BlockTags.WALL_POST_OVERRIDE) || FeatureTables.tag(BlockTags.WALL_POST_OVERRIDE).contains(b)) m |= 1 << 4;
            for (int k = 0; k < 4; k++) if (Block.isFaceFull(hard, side[k])) m |= 1 << 5 + k;
            if (b instanceof LeavesBlock || b == Blocks.BARRIER || b == Blocks.CARVED_PUMPKIN || b == Blocks.JACK_O_LANTERN || b == Blocks.MELON || b == Blocks.PUMPKIN || FeatureTables.tag(BlockTags.SHULKER_BOXES).contains(b)) m |= 1 << 9;
            if (b instanceof FenceGateBlock) m |= FenceGateBlock.connectsToDirection(s, Direction.NORTH) ? 1 << 10 : 1 << 11;
            if (s.isFaceSturdy(no, BlockPos.ZERO, Direction.UP, SupportType.CENTER)) m |= 1 << 12;
            if (s.hasProperty(SlabBlock.TYPE) && s.getValue(SlabBlock.TYPE) == SlabType.DOUBLE) m |= 1 << 13;
            int age = b == Blocks.STONE_BRICKS || b == Blocks.STONE || b == Blocks.CHISELED_STONE_BRICKS ? 1 : FeatureTables.tag(BlockTags.STAIRS).contains(b) ? 2 : FeatureTables.tag(BlockTags.SLABS).contains(b) ? 3 : FeatureTables.tag(BlockTags.WALLS).contains(b) ? 4 : b == Blocks.OBSIDIAN ? 5 : 0;
            m |= (long) age << 14;
            if (m != was && run > 0) { marks.add("" + run); marks.add("" + was); run = 0; }
            was = m; run++;
        }
        marks.add("" + run); marks.add("" + was);
        ClimateTables.source = "block/Block.updateFromNeighbourShapes";
        ClimateTables.array("MARK_RUNS", "u32", "What built blocks ask of others, the states in order: how many alike, and bits. 0 to 3 a wall under it is tall to the north, south, west, east; 4 it keeps a wall's post up; 5 to 8 its body fills its north, south, west, east side; 9 no fence, wall or bars reach out to it; 10, 11 a gate that ends one to the north and south, or west and east; 12 a torch stands on it; 13 a double slab; from 14 on how it ages: 1 stone, 2 stairs, 3 slabs, 4 walls, 5 obsidian.", marks);
        for (Block b : BuiltInRegistries.BLOCK) {
            boolean wet = b instanceof SimpleWaterloggedBlock; int k = kind(b); if (!wet && k == 0) continue;
            var l = b.getStateDefinition().getPossibleStates(); BlockState d = b.defaultBlockState();
            rows.add("" + id(l.get(0))); rows.add("" + id(l.get(l.size() - 1))); rows.add("" + k);
            rows.add("" + (wet ? id(d.setValue(BlockStateProperties.WATERLOGGED, false)) - id(d.setValue(BlockStateProperties.WATERLOGGED, true)) : 0));
        }
        ClimateTables.array("BUILT", "u16", "Blocks that take a shape or hold water, in order, four numbers each: first and last state, how it takes its shape (`Land.reshape_built`), and how far under a dry state the one with water in it is, 0 for none.", rows);
        for (String n : names) {
            Structure s = byFile.get(n.replace("\"", "") + ".json"); at.add("" + setups.size());
            if (s instanceof ShipwreckStructure w) setups.add(w.isBeached ? "1.0" : "0.0");
            if (s instanceof OceanRuinStructure r) { setups.add(r.biomeTemp == OceanRuinStructure.Type.WARM ? "1.0" : "0.0"); setups.add(ClimateTables.real(r.largeProbability)); setups.add(ClimateTables.real(r.clusterProbability)); }
            if (s instanceof RuinedPortalStructure) for (var u : (List<RuinedPortalStructure.Setup>) field(s, "setups")) {
                if (u.replaceWithBlackstone() != (u.placement() == RuinedPortalPiece.VerticalPlacement.IN_NETHER)) throw new IllegalStateException("blackstone");
                for (double v : new double[]{u.placement().ordinal(), u.airPocketProbability(), u.mossiness(), u.overgrown() ? 1 : 0, u.vines() ? 1 : 0, u.canBeCold() ? 1 : 0, u.weight()}) setups.add(ClimateTables.real(v));
            }
            if (s instanceof NetherFossilStructure f) for (String e : new String[]{"minInclusive", "maxInclusive"}) {
                Object to = field(f.height, e);
                setups.add(ClimateTables.real(to.getClass().getSimpleName().equals("BelowTop") ? 127 - (Integer) field(to, "offset") : (Integer) field(to, "y")));
            }
        }
        at.add("" + setups.size());
        ClimateTables.source = "../../data/worldgen/Structures.bootstrap";
        ClimateTables.array("SETUPS", "f64", "How template structures differ. A shipwreck: is it beached. A ruin: is it warm, how often it is large, how often a large one has others round it. A portal, seven each way it can stand: where, how often in a pocket of air, its moss, overgrown, vines, can be cold, weight; one of the Nether is of blackstone. A fossil: its lowest and highest start.", setups);
        ClimateTables.array("SETUP_AT", "u64", "Where the numbers of each structure begin among them.", at);
        List<String> black = new ArrayList<>();
        for (int i = 0; i < Block.BLOCK_STATE_REGISTRY.size(); i++) {
            var old = new net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplate.StructureBlockInfo(BlockPos.ZERO, Block.stateById(i), null);
            int now = id(net.minecraft.world.level.levelgen.structure.templatesystem.BlackstoneReplaceProcessor.INSTANCE.processBlock(null, BlockPos.ZERO, BlockPos.ZERO, old, old, null).state());
            if (now != i) { black.add("" + i); black.add("" + now); }
        }
        ClimateTables.source = "levelgen/structure/templatesystem/BlackstoneReplaceProcessor.processBlock";
        ClimateTables.array("BLACKENED", "u16", "What the blocks of a portal become in the Nether: a state and the one of blackstone, in order.", black);
        ClimateTables.source = "block/Blocks.<clinit>";
        Object[][] named = {{"STRUCTURE_BLOCK", Blocks.STRUCTURE_BLOCK}, {"JIGSAW", Blocks.JIGSAW}, {"LADDER", Blocks.LADDER}, {"GOLD_BLOCK", Blocks.GOLD_BLOCK}, {"NETHERRACK", Blocks.NETHERRACK}, {"OBSIDIAN", Blocks.OBSIDIAN},
            {"CRYING_OBSIDIAN", Blocks.CRYING_OBSIDIAN}, {"CRACKED_BRICKS", Blocks.CRACKED_STONE_BRICKS}, {"MOSSY_BRICKS", Blocks.MOSSY_STONE_BRICKS}, {"BRICK_STAIRS", Blocks.STONE_BRICK_STAIRS}, {"MOSSY_STAIRS", Blocks.MOSSY_STONE_BRICK_STAIRS},
            {"SUSPICIOUS_GRAVEL", Blocks.SUSPICIOUS_GRAVEL}, {"GRAVEL", Blocks.GRAVEL}, {"FROSTED_ICE", Blocks.FROSTED_ICE}, {"FARMLAND", Blocks.FARMLAND}};
        for (Object[] n : named) FeatureTables.state((String) n[0], "The first state of " + BuiltInRegistries.BLOCK.getKey((Block) n[1]).getPath() + ".", ((Block) n[1]).getStateDefinition().getPossibleStates().get(0));
        FeatureTables.state("STONE_SLAB", "A slab of stone, as put down.", Blocks.STONE_SLAB.defaultBlockState());
        FeatureTables.state("BRICK_SLAB", "One of stone bricks.", Blocks.STONE_BRICK_SLAB.defaultBlockState());
        FeatureTables.state("MOSSY_SLAB", "One of mossy stone bricks.", Blocks.MOSSY_STONE_BRICK_SLAB.defaultBlockState());
        FeatureTables.state("MOSSY_WALL", "A wall of mossy stone bricks, as put down.", Blocks.MOSSY_STONE_BRICK_WALL.defaultBlockState());
        FeatureTables.state("LASTING_LEAVES", "Jungle leaves that do not decay.", Blocks.JUNGLE_LEAVES.defaultBlockState().setValue(LeavesBlock.PERSISTENT, true));
    }
}
