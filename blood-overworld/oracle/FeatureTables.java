package mchyper.bridge;

import java.nio.file.*;
import java.util.*;
import java.util.function.Predicate;
import java.util.stream.Collectors;
import net.minecraft.SharedConstants;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.tags.TagKey;
import net.minecraft.util.random.WeightedEntry;
import net.minecraft.util.random.WeightedRandomList;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.*;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.levelgen.feature.*;
import net.minecraft.world.level.levelgen.placement.*;
import net.minecraft.world.level.material.*;

/**
 * Writes features_1211.blood: every overworld feature in the order the game gives them their randoms, as one list of numbers that
 * features.blood reads. A feature of a kind that is not ported yet becomes SKIP; the run prints their names.
 */
public final class FeatureTables {
    static final class Unported extends RuntimeException { Unported(String s) { super(s); } }

    static final List<Integer> pool = new ArrayList<>();
    static final Map<List<Integer>, Integer> known = new HashMap<>();
    static final List<Double> reals = new ArrayList<>();
    static final Map<BitSet, Integer> sets = new LinkedHashMap<>();
    static final List<BlockState> states = new ArrayList<>();
    static final Map<String, String> skipped = new TreeMap<>();
    static final Set<String> survivors = new TreeSet<>();
    static final Set<BlockState> plain = new HashSet<>(), mushroom = new HashSet<>(), cane = new HashSet<>(), seagrass = new HashSet<>(), tallSeagrass = new HashSet<>();

    static Object get(Object o, String f) { return TerrainGraph.get(o, f); }
    static int num(Object o, String f) { return (Integer) get(o, f); }
    static int id(BlockState s) { return Block.getId(s); }
    static int real(double v) { int i = reals.indexOf(v); if (i < 0) { i = reals.size(); reals.add(v); } return i; }

    /** Puts a node in the pool, once, and gives its place. */
    static int put(List<Integer> n) {
        Integer at = known.get(n);
        if (at == null) { at = pool.size(); pool.addAll(n); known.put(n, at); }
        return at;
    }
    static int put(Integer... n) { return put(List.of(n)); }

    static int set(Predicate<BlockState> p) {
        BitSet b = new BitSet();
        for (BlockState s : states) if (p.test(s)) b.set(id(s));
        return sets.computeIfAbsent(b, k -> sets.size());
    }
    static Set<Block> tag(TagKey<Block> t) {
        Set<Block> s = new LinkedHashSet<>();
        try { GroundTables.tag(t.location().getPath(), s); } catch (Exception e) { throw new RuntimeException(e); }
        return s;
    }
    static int set(TagKey<Block> t) { Set<Block> b = tag(t); return set(s -> b.contains(s.getBlock())); }
    @SuppressWarnings("unchecked")
    static int set(HolderSet<Block> h) {
        var u = h.unwrap();
        if (u.left().isPresent()) return set(u.left().get());
        Set<Block> b = u.right().get().stream().map(Holder::value).collect(Collectors.toSet());
        return set(s -> b.contains(s.getBlock()));
    }

    static List<? extends WeightedEntry.Wrapper<?>> weighted(Object list) {
        List<WeightedEntry.Wrapper<?>> l = new ArrayList<>();
        for (Object w : ((WeightedRandomList<?>) list).unwrap()) l.add((WeightedEntry.Wrapper<?>) w);
        return l;
    }

    /** An IntProvider or a HeightProvider. */
    static int number(Object p) {
        String n = p.getClass().getSimpleName();
        switch (n) {
            case "ConstantInt": return put(0, num(p, "value"));
            case "ConstantHeight": return put(0, GroundTables.y(get(p, "value")));
            case "UniformInt": return put(1, num(p, "minInclusive"), num(p, "maxInclusive"));
            case "UniformHeight": return put(1, GroundTables.y(get(p, "minInclusive")), GroundTables.y(get(p, "maxInclusive")));
            case "BiasedToBottomInt": return put(2, num(p, "minInclusive"), num(p, "maxInclusive"));
            case "ClampedInt": return put(3, num(p, "minInclusive"), num(p, "maxInclusive"), number(get(p, "source")));
            case "WeightedListInt": {
                List<Integer> l = new ArrayList<>(); int total = 0;
                for (var w : weighted(get(p, "distribution"))) { l.add(w.weight().asInt()); l.add(number(w.data())); total += w.weight().asInt(); }
                l.add(0, l.size() / 2); l.add(0, total); l.add(0, 4);
                return put(l);
            }
            case "ClampedNormalInt": return put(5, num(p, "minInclusive"), num(p, "maxInclusive"), real((Float) get(p, "mean")), real((Float) get(p, "deviation")));
            case "BiasedToBottomHeight": return put(6, GroundTables.y(get(p, "minInclusive")), GroundTables.y(get(p, "maxInclusive")), num(p, "inner"));
            case "VeryBiasedToBottomHeight": return put(7, GroundTables.y(get(p, "minInclusive")), GroundTables.y(get(p, "maxInclusive")), num(p, "inner"));
            case "TrapezoidHeight": return put(8, GroundTables.y(get(p, "minInclusive")), GroundTables.y(get(p, "maxInclusive")), num(p, "plateau"));
            default: throw new Unported("number " + n);
        }
    }

    /** Remembers by which rule a block says whether it can stand somewhere. */
    static void survives(BlockState s) {
        Block b = s.getBlock();
        Class<?> may = declarer(b.getClass(), "mayPlaceOn"), can = declarer(b.getClass(), "canSurvive");
        survivors.add(BuiltInRegistries.BLOCK.getKey(b).getPath() + ":" + (may == null ? "-" : may.getSimpleName()) + "/" + can.getSimpleName());
        if (b instanceof TallSeagrassBlock) tallSeagrass.addAll(b.getStateDefinition().getPossibleStates());
        else if (b instanceof SeagrassBlock) seagrass.addAll(b.getStateDefinition().getPossibleStates());
        else if (b instanceof MushroomBlock) mushroom.addAll(b.getStateDefinition().getPossibleStates());
        else if (b instanceof SugarCaneBlock) cane.addAll(b.getStateDefinition().getPossibleStates());
        else if (may == BushBlock.class && (can == BushBlock.class || can == DoublePlantBlock.class)) plain.addAll(b.getStateDefinition().getPossibleStates());
        else if (may == null && can.getSimpleName().equals("BlockBehaviour")) { /* stands anywhere */ }
        else throw new Unported("survival " + BuiltInRegistries.BLOCK.getKey(b).getPath());
        if (b instanceof DoublePlantBlock) {
            BlockState low = s.setValue(DoublePlantBlock.HALF, DoubleBlockHalf.LOWER);
            if (id(low) - 1 != id(low.setValue(DoublePlantBlock.HALF, DoubleBlockHalf.UPPER))) throw new Unported("halves " + b);
        }
    }
    static Class<?> declarer(Class<?> c, String m) {
        for (; c != null; c = c.getSuperclass()) for (var d : c.getDeclaredMethods()) if (d.getName().equals(m) && !d.isBridge()) return c;
        return null;
    }

    static int predicate(Object p) {
        String n = p.getClass().getSimpleName();
        Vec3i o = Vec3i.ZERO;
        try { o = (Vec3i) get(p, "offset"); } catch (RuntimeException e) { /* it has none */ }
        switch (n) {
            case "TrueBlockPredicate": return put(0);
            case "MatchingBlocksPredicate": return put(1, o.getX(), o.getY(), o.getZ(), set(TerrainFeatures.blocks(p)));
            case "MatchingBlockTagPredicate": return put(1, o.getX(), o.getY(), o.getZ(), set(TerrainFeatures.tag(p)));
            case "MatchingFluidsPredicate": {
                Set<Fluid> f = new HashSet<>(TerrainFeatures.fluids(p));
                return put(1, o.getX(), o.getY(), o.getZ(), set(s -> f.contains(s.getFluidState().getType())));
            }
            case "SolidPredicate": return put(1, o.getX(), o.getY(), o.getZ(), set(BlockState::isSolid));
            case "ReplaceablePredicate": return put(1, o.getX(), o.getY(), o.getZ(), set(BlockState::canBeReplaced));
            case "HasSturdyFacePredicate": return put(1, o.getX(), o.getY(), o.getZ(), sturdy((Direction) get(p, "direction")));
            case "AnyOfPredicate", "AllOfPredicate": {
                List<Integer> l = new ArrayList<>();
                for (Object q : (List<?>) get(p, "predicates")) l.add(predicate(q));
                l.add(0, l.size()); l.add(0, n.startsWith("Any") ? 2 : 3);
                return put(l);
            }
            case "NotPredicate": return put(4, predicate(get(p, "predicate")));
            case "InsideWorldBoundsPredicate": return put(5, o.getX(), o.getY(), o.getZ());
            case "WouldSurvivePredicate": { BlockState s = (BlockState) get(p, "state"); survives(s); return put(6, o.getX(), o.getY(), o.getZ(), id(s)); }
            default: throw new Unported("predicate " + n);
        }
    }

    static int sturdy(Direction d) { return set(s -> s.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, d)); }
    /** The faces something can grow on. */
    static int holds(Direction d) {
        return set(s -> Block.isFaceFull(s.getBlockSupportShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO), d) || Block.isFaceFull(s.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO), d));
    }

    /** What gives a block. `check` when the feature asks whether the block can stand there. */
    static int provider(Object p, boolean check) {
        String n = p.getClass().getSimpleName();
        switch (n) {
            case "SimpleStateProvider": { BlockState s = (BlockState) get(p, "state"); if (check) survives(s); return put(0, id(s)); }
            case "WeightedStateProvider": {
                List<Integer> l = new ArrayList<>(); int total = 0;
                for (var w : weighted(get(p, "weightedList"))) { BlockState s = (BlockState) w.data(); if (check) survives(s); l.add(w.weight().asInt()); l.add(id(s)); total += w.weight().asInt(); }
                l.add(0, l.size() / 2); l.add(0, total); l.add(0, 1);
                return put(l);
            }
            case "RuleBasedBlockStateProvider": {
                List<Integer> l = new ArrayList<>();
                for (Object r : (List<?>) get(p, "rules")) { l.add(predicate(get(r, "ifTrue"))); l.add(provider(get(r, "then"), check)); }
                l.add(0, l.size() / 2); l.add(0, provider(get(p, "fallback"), check)); l.add(0, 2);
                return put(l);
            }
            default: throw new Unported("provider " + n);
        }
    }

    static int map(Object type) { return List.of("OCEAN_FLOOR", "WORLD_SURFACE", "MOTION_BLOCKING", "MOTION_BLOCKING_NO_LEAVES", "OCEAN_FLOOR_WG", "WORLD_SURFACE_WG").indexOf(type.toString()); }

    /** One placement rule: what it is and up to four operands. */
    static int[] placement(PlacementModifier m) {
        String n = m.getClass().getSimpleName();
        switch (n) {
            case "CountPlacement": return new int[]{0, number(get(m, "count")), 0, 0, 0};
            case "RarityFilter": return new int[]{1, num(m, "chance"), 0, 0, 0};
            case "InSquarePlacement": return new int[]{2, 0, 0, 0, 0};
            case "HeightRangePlacement": return new int[]{3, number(get(m, "height")), 0, 0, 0};
            case "HeightmapPlacement": return new int[]{4, map(get(m, "heightmap")), 0, 0, 0};
            case "BiomeFilter": return new int[]{5, 0, 0, 0, 0};
            case "BlockPredicateFilter": return new int[]{6, predicate(get(m, "predicate")), 0, 0, 0};
            case "NoiseBasedCountPlacement": return new int[]{7, num(m, "noiseToCountRatio"), real((Double) get(m, "noiseFactor")), real((Double) get(m, "noiseOffset")), 0};
            case "NoiseThresholdCountPlacement": return new int[]{8, real((Double) get(m, "noiseLevel")), num(m, "belowNoise"), num(m, "aboveNoise"), 0};
            case "SurfaceRelativeThresholdFilter": return new int[]{9, map(get(m, "heightmap")), num(m, "minInclusive"), num(m, "maxInclusive"), 0};
            case "SurfaceWaterDepthFilter": return new int[]{10, num(m, "maxWaterDepth"), 0, 0, 0};
            case "EnvironmentScanPlacement": return new int[]{11, ((Direction) get(m, "directionOfSearch")).getStepY(), predicate(get(m, "targetCondition")), predicate(get(m, "allowedSearchCondition")), num(m, "maxSteps")};
            case "RandomOffsetPlacement": return new int[]{12, number(get(m, "xzSpread")), number(get(m, "ySpread")), 0, 0};
            case "CarvingMaskPlacement": {
                if (!get(m, "step").toString().equals("LIQUID")) throw new Unported("mask");
                return new int[]{13, 0, 0, 0, 0};
            }
            default: throw new Unported("placement " + n);
        }
    }

    /** A placed feature: its feature's place, how many rules, and the rules. */
    static int placed(Holder<PlacedFeature> h) {
        PlacedFeature p = h.value();
        List<Integer> l = new ArrayList<>();
        l.add(feature(p.feature().value()));
        l.add(p.placement().size());
        for (PlacementModifier m : p.placement()) for (int i : placement(m)) l.add(i);
        return put(l);
    }

    @SuppressWarnings("unchecked")
    static int feature(ConfiguredFeature<?, ?> f) {
        String n = BuiltInRegistries.FEATURE.getKey(f.feature()).getPath();
        Object c = f.config();
        switch (n) {
            case "ore": {
                List<Integer> l = new ArrayList<>(List.of(1, num(c, "size"), real((Float) get(c, "discardChanceOnAirExposure"))));
                List<?> t = (List<?>) get(c, "targetStates");
                l.add(t.size());
                for (Object o : t) {
                    Object test = get(o, "target");
                    switch (test.getClass().getSimpleName()) {
                        case "TagMatchTest" -> l.add(set((TagKey<Block>) get(test, "tag")));
                        case "BlockMatchTest" -> { Block b = (Block) get(test, "block"); l.add(set(s -> s.is(b))); }
                        default -> throw new Unported("ore test " + test.getClass().getSimpleName());
                    }
                    l.add(id((BlockState) get(o, "state")));
                }
                return put(l);
            }
            case "disk": return put(2, number(get(c, "radius")), num(c, "halfHeight"), predicate(get(c, "target")), provider(get(c, "stateProvider"), false));
            case "kelp": return put(3);
            case "seagrass": return put(4, real((Float) get(c, "probability")));
            case "simple_block": return put(5, provider(get(c, "toPlace"), true));
            case "random_patch", "flower", "no_bonemeal_flower": return put(6, num(c, "tries"), num(c, "xzSpread"), num(c, "ySpread"), placed((Holder<PlacedFeature>) get(c, "feature")));
            case "block_column": {
                List<Integer> l = new ArrayList<>(List.of(7, ((Direction) get(c, "direction")).getStepY(), predicate(get(c, "allowedPlacement")), (Boolean) get(c, "prioritizeTip") ? 1 : 0));
                List<?> t = (List<?>) get(c, "layers");
                l.add(t.size());
                for (Object o : t) { l.add(number(get(o, "height"))); l.add(provider(get(o, "state"), false)); }
                return put(l);
            }
            case "spring_feature": {
                FluidState s = (FluidState) get(c, "state");
                return put(8, id(s.createLegacyBlock()), set((HolderSet<Block>) get(c, "validBlocks")), (Boolean) get(c, "requiresBlockBelow") ? 1 : 0, num(c, "rockCount"), num(c, "holeCount"));
            }
            case "underwater_magma": return put(9, num(c, "floorSearchRange"), num(c, "placementRadiusAroundFloor"), real((Float) get(c, "placementProbabilityPerValidPosition")));
            case "multiface_growth": {
                Block b = (Block) get(c, "placeBlock");
                int first = id(b.getStateDefinition().getPossibleStates().get(0));
                // features.blood reads the faces from the number: down, east, north, south, up, water, west, a set bit for a missing one
                for (BlockState s : b.getStateDefinition().getPossibleStates()) {
                    int bits = 0;
                    for (BooleanProperty q : List.of(BlockStateProperties.DOWN, BlockStateProperties.EAST, BlockStateProperties.NORTH, BlockStateProperties.SOUTH, BlockStateProperties.UP, BlockStateProperties.WATERLOGGED, BlockStateProperties.WEST)) bits = bits * 2 + (s.getValue(q) ? 0 : 1);
                    if (id(s) != first + bits) throw new Unported("faces of " + b);
                }
                List<Integer> l = new ArrayList<>(List.of(10, first, real((Float) get(c, "chanceOfSpreading")), set((HolderSet<Block>) get(c, "canBePlacedOn"))));
                List<Direction> d = (List<Direction>) get(c, "validDirections");
                l.add(d.size());
                for (Direction x : d) l.add(x.get3DDataValue());
                return put(l);
            }
            case "freeze_top_layer": return put(11);
            case "geode": return geode(c);
            case "lake": {
                BlockState s = (BlockState) get(get(c, "fluid"), "state");
                if (s.getFluidState().is(Fluids.WATER)) throw new Unported("water lake");
                return put(13, id(s), id((BlockState) get(get(c, "barrier"), "state")));
            }
            case "monster_room": return put(14);
            case "random_selector": {
                List<Integer> l = new ArrayList<>();
                for (Object o : (List<?>) get(c, "features")) { l.add(real((Float) get(o, "chance"))); l.add(placed((Holder<PlacedFeature>) get(o, "feature"))); }
                l.add(0, l.size() / 2); l.add(0, placed((Holder<PlacedFeature>) get(c, "defaultFeature"))); l.add(0, 15);
                return put(l);
            }
            default: throw new Unported(n);
        }
    }

    static int geode(Object c) {
        Object b = get(c, "geodeBlockSettings"), y = get(c, "geodeLayerSettings"), k = get(c, "geodeCrackSettings");
        if ((Boolean) get(c, "placementsRequireLayer0Alternate") != true) throw new Unported("geode placements");
        List<Integer> l = new ArrayList<>(List.of(12, num(c, "minGenOffset"), num(c, "maxGenOffset"), number(get(c, "distributionPoints")), number(get(c, "outerWallDistance")), number(get(c, "pointOffset")),
            ((net.minecraft.util.valueproviders.IntProvider) get(c, "outerWallDistance")).getMaxValue()));
        for (String f : new String[]{"filling", "innerLayer", "middleLayer", "outerLayer"}) l.add(real((Double) get(y, f)));
        l.add(real((Double) get(k, "baseCrackSize"))); l.add(real((Double) get(k, "generateCrackChance"))); l.add(num(k, "crackPointOffset"));
        l.add(num(c, "invalidBlocksThreshold")); l.add(real((Double) get(c, "noiseMultiplier"))); l.add(real((Double) get(c, "useAlternateLayer0Chance"))); l.add(real((Double) get(c, "usePotentialPlacementsChance")));
        for (String f : new String[]{"fillingProvider", "innerLayerProvider", "alternateInnerLayerProvider", "middleLayerProvider", "outerLayerProvider"}) l.add(id((BlockState) get(get(b, f), "state")));
        l.add(set(TerrainFeatures.tag(b, "cannotReplace"))); l.add(set(TerrainFeatures.tag(b, "invalidBlocks")));
        // each bud for each way it can face, dry then in water
        List<?> buds = (List<?>) get(b, "innerPlacements");
        l.add(buds.size());
        for (Object o : buds) for (Direction d : Direction.values()) for (boolean w : new boolean[]{false, true}) l.add(id(((BlockState) o).setValue(BlockStateProperties.FACING, d).setValue(BlockStateProperties.WATERLOGGED, w)));
        return put(l);
    }

    static void state(String name, String why, BlockState s) { GroundTables.one(name, "u16", why, id(s)); }
    static void set(String name, String why, int s) { GroundTables.one(name, "u64", why, s); }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        for (Block b : BuiltInRegistries.BLOCK) states.addAll(b.getStateDefinition().getPossibleStates());
        var all = VanillaRegistries.createLookup();
        var param = all.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST).getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        BiomeSource source = MultiNoiseBiomeSource.createFromPreset(param);
        List<Holder<Biome>> order = List.copyOf(source.possibleBiomes());
        List<FeatureSorter.StepFeatureData> steps = FeatureSorter.buildFeaturesPerStep(order, h -> h.value().getGenerationSettings().features(), true);
        Map<PlacedFeature, String> names = new IdentityHashMap<>();
        Map<PlacedFeature, Holder<PlacedFeature>> holders = new IdentityHashMap<>();
        all.lookupOrThrow(Registries.PLACED_FEATURE).listElements().forEach(h -> { names.put(h.value(), h.key().location().getPath()); holders.put(h.value(), h); });
        List<String> starts = new ArrayList<>(), places = new ArrayList<>(), said = new ArrayList<>();
        List<PlacedFeature> flat = new ArrayList<>();
        put(-1, 0);
        for (var s : steps) {
            starts.add("" + flat.size());
            for (PlacedFeature p : s.features()) {
                if (flat.contains(p)) throw new IllegalStateException("in two steps: " + names.get(p));
                flat.add(p); said.add('"' + names.get(p) + '"');
                try { places.add("" + placed(holders.get(p))); } catch (Unported u) { skipped.put(names.get(p), u.getMessage()); places.add("0"); }
            }
        }
        starts.add("" + flat.size());
        List<String> biomes = new ArrayList<>(), has = new ArrayList<>();
        ClimateTables.walk(get(get(param.value().parameters(), "index"), "root"), biomes, new ArrayList<>(), new ArrayList<>(), new ArrayList<>());
        int words = (flat.size() + 63) / 64;
        for (String b : biomes) {
            Biome v = all.lookupOrThrow(Registries.BIOME).getOrThrow(ResourceKey.create(Registries.BIOME, net.minecraft.resources.ResourceLocation.parse(b))).value();
            long[] w = new long[words];
            for (var l : v.getGenerationSettings().features()) for (var h : l) { int i = flat.indexOf(h.value()); w[i >> 6] |= 1L << (i & 63); }
            for (long x : w) has.add(Long.toUnsignedString(x));
        }

        StringBuilder out = ClimateTables.out;
        out.append("/// @generated by oracle/FeatureTables.java from the 1.21.1 bytecode. Do not edit.\n///\n/// @derived net/minecraft/data/worldgen/placement/VegetationPlacements.bootstrap\n/// @derived net/minecraft/data/worldgen/placement/OrePlacements.bootstrap\nnamespace overworld\n\n");
        ClimateTables.source = "block/state/BlockBehaviour$BlockStateBase";
        set("SET_AIR", "Blocks that are air.", set(BlockState::isAir));
        set("SET_MOTION", "Blocks that block motion.", set(BlockState::blocksMotion));
        set("SET_FLUID", "Blocks that hold a fluid.", set(s -> !s.getFluidState().isEmpty()));
        set("SET_LEAVES", "Leaves.", set(s -> s.getBlock() instanceof LeavesBlock));
        set("SET_SOLID", "Solid blocks.", set(BlockState::isSolid));
        set("SET_LIQUID", "Water and lava.", set(BlockState::liquid));
        set("SET_FULL", "Blocks that fill their whole place to look at.", set(s -> s.isSolidRender(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)));
        set("SET_WATER", "Water, still or running.", set(s -> s.is(Blocks.WATER)));
        set("SET_WATER_FULL", "Blocks with water of its whole height.", set(s -> s.getFluidState().is(Fluids.WATER) || s.getFluidState().is(Fluids.FLOWING_WATER) && s.getFluidState().getAmount() == 8));
        set("SET_WATER_SOURCE", "Blocks with a source of water.", set(s -> s.getFluidState().isSourceOfType(Fluids.WATER)));
        set("SET_SETTLES", "Blocks that are looked at again when their chunk is first used.", set(s -> s.hasPostProcess(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)));
        set("SET_BUD", "Where an amethyst bud can grow.", set(BuddingAmethystBlock::canClusterGrowAtState));
        set("SET_KEPT", "What features do not replace.", set(net.minecraft.tags.BlockTags.FEATURES_CANNOT_REPLACE));
        set("SET_POOL_KEPT", "What a lava pool's stone does not replace.", set(net.minecraft.tags.BlockTags.LAVA_POOL_STONE_CANNOT_REPLACE));
        Set<Block> dirt = tag(net.minecraft.tags.BlockTags.DIRT), sand = tag(net.minecraft.tags.BlockTags.SAND), under = tag(net.minecraft.tags.BlockTags.MUSHROOM_GROW_BLOCK);
        set("SET_SOIL", "What plants stand on.", set(s -> dirt.contains(s.getBlock()) || s.is(Blocks.FARMLAND)));
        set("SET_CANE_SOIL", "What sugar cane stands on.", set(s -> dirt.contains(s.getBlock()) || sand.contains(s.getBlock())));
        set("SET_CANE_DRINK", "What sugar cane drinks from.", set(s -> s.getFluidState().is(Fluids.WATER) || s.getFluidState().is(Fluids.FLOWING_WATER) || s.is(Blocks.FROSTED_ICE)));
        set("SET_MUSHROOM_SOIL", "What mushrooms stand on in any light.", set(s -> under.contains(s.getBlock())));
        Set<Block> no = tag(net.minecraft.tags.BlockTags.SNOW_LAYER_CANNOT_SURVIVE_ON), yes = tag(net.minecraft.tags.BlockTags.SNOW_LAYER_CAN_SURVIVE_ON);
        set("SET_SNOW_HOLDS", "What snow lies on.", set(s -> !no.contains(s.getBlock()) && (yes.contains(s.getBlock()) || Block.isFaceFull(s.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO), Direction.UP) || s.is(Blocks.SNOW) && s.getValue(SnowLayerBlock.LAYERS) == 8)));
        set("SET_BARE", "Ground that turns snowy; its snowy form is one before it.", set(s -> s.hasProperty(BlockStateProperties.SNOWY) && !s.getValue(BlockStateProperties.SNOWY)));
        for (BlockState s : states) if (s.hasProperty(BlockStateProperties.SNOWY) && !s.getValue(BlockStateProperties.SNOWY) && id(s) - 1 != id(s.setValue(BlockStateProperties.SNOWY, true))) throw new IllegalStateException("snowy " + s);
        set("SET_PLANT", "Plants that stand on soil.", set(plain::contains));
        set("SET_MUSHROOM", "Small mushrooms.", set(mushroom::contains));
        set("SET_CANE", "Sugar cane.", set(cane::contains));
        set("SET_SEAGRASS", "Seagrass.", set(seagrass::contains));
        set("SET_TWO_HIGH", "Plants of two blocks; the upper one is one before the lower.", set(s -> s.getBlock() instanceof DoublePlantBlock && s.getValue(DoublePlantBlock.HALF) == DoubleBlockHalf.LOWER));
        set("SET_KELP", "Kelp and its stem.", set(s -> s.is(Blocks.KELP) || s.is(Blocks.KELP_PLANT)));
        set("SET_KELP_TOP", "Kelp's growing end.", set(s -> s.is(Blocks.KELP)));
        set("SET_CHEST", "Chests.", set(s -> s.is(Blocks.CHEST)));
        Set<Block> loose = tag(net.minecraft.tags.BlockTags.UNSTABLE_BOTTOM_CENTER);
        set("SET_HANGS", "What a chain can hang from.", set(s -> !loose.contains(s.getBlock()) && !(s.getBlock() instanceof FallingBlock) && s.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, Direction.DOWN, SupportType.CENTER)));
        set("SET_GIVES_WAY", "What the posts of structures pass through.", set(s -> s.isAir() || s.liquid() || s.is(Blocks.GLOW_LICHEN) || s.is(Blocks.SEAGRASS) || s.is(Blocks.TALL_SEAGRASS)));
        List<String> hold = new ArrayList<>(), firm = new ArrayList<>();
        for (Direction d : Direction.values()) { hold.add("" + holds(d)); firm.add("" + sturdy(d)); }
        ClimateTables.array("SET_HOLDS", "u64", "Blocks something can cling to, for each of their faces: down, up, north, south, west, east.", hold);
        ClimateTables.array("SET_STURDY", "u64", "Blocks something can stand on, for each of their faces.", firm);
        ClimateTables.source = "block/Blocks.<clinit>";
        state("VOID_AIR", "What is over and under the world.", Blocks.VOID_AIR.defaultBlockState());
        state("CAVE_AIR", "The air of dungeons and lakes.", Blocks.CAVE_AIR.defaultBlockState());
        BlockState kelp = Blocks.KELP.defaultBlockState();
        if (id(kelp.setValue(KelpBlock.AGE, 25)) != id(kelp) + 25) throw new IllegalStateException("kelp");
        state("KELP", "Kelp of age 0; the older ones follow.", kelp);
        state("KELP_STEM", "Kelp under its top.", Blocks.KELP_PLANT.defaultBlockState());
        state("SEAGRASS", "Seagrass.", Blocks.SEAGRASS.defaultBlockState());
        state("TALL_SEAGRASS", "The lower half of tall seagrass; the upper is one before it.", Blocks.TALL_SEAGRASS.defaultBlockState());
        survives(Blocks.TALL_SEAGRASS.defaultBlockState());
        state("MAGMA", "Magma.", Blocks.MAGMA_BLOCK.defaultBlockState());
        state("ICE", "Ice.", Blocks.ICE.defaultBlockState());
        state("SNOW", "One layer of snow.", Blocks.SNOW.defaultBlockState());
        state("COBBLE", "Cobblestone.", Blocks.COBBLESTONE.defaultBlockState());
        state("MOSSY_COBBLE", "Mossy cobblestone.", Blocks.MOSSY_COBBLESTONE.defaultBlockState());
        state("SPAWNER", "A spawner.", Blocks.SPAWNER.defaultBlockState());
        List<String> chests = new ArrayList<>();
        for (Direction d : new Direction[]{Direction.NORTH, Direction.EAST, Direction.SOUTH, Direction.WEST}) chests.add("" + id(Blocks.CHEST.defaultBlockState().setValue(ChestBlock.FACING, d)));
        ClimateTables.array("CHESTS", "u16", "A chest facing north, east, south, west.", chests);

        ClimateTables.source = "biome/FeatureSorter.buildFeaturesPerStep";
        ClimateTables.array("FEATURE_STEPS", "u64", "Where each step's features begin among them all.", starts);
        ClimateTables.array("FEATURE_NAMES", "str", "Every overworld feature, in the game's order.", said);
        ClimateTables.array("FEATURE_AT", "u64", "Where each is in `FEATURES`; 0 for one that is not ported.", places);
        GroundTables.one("FEATURE_WORDS", "u64", "How many words a biome's features take.", words);
        ClimateTables.array("BIOME_FEATURES", "u64", "The features of each biome, as `BIOME_NAMES`, a bit each.", has);
        ClimateTables.source = "levelgen/placement/PlacedFeature.placeWithContext";
        ClimateTables.array("FEATURES", "i32", "Features, their rules of placement, numbers, tests and blocks (layout: `features.blood`).", pool.stream().map(String::valueOf).toList());
        ClimateTables.array("FEATURE_REALS", "f64", "Their fractions.", reals.stream().map(ClimateTables::real).toList());
        ClimateTables.source = "block/state/BlockBehaviour$BlockStateBase.is";
        if (sets.size() > 64) throw new IllegalStateException("more sets than bits");
        long[] mask = new long[states.size()];
        int bit = 0;
        for (BitSet b : sets.keySet()) { for (int i = b.nextSetBit(0); i >= 0; i = b.nextSetBit(i + 1)) mask[i] |= 1L << bit; bit++; }
        List<Long> kinds = new ArrayList<>();
        List<String> runs = new ArrayList<>();
        for (int i = 0; i < mask.length; ) {
            int e = i;
            while (e < mask.length && mask[e] == mask[i]) e++;
            if (!kinds.contains(mask[i])) kinds.add(mask[i]);
            runs.add("" + (e - i)); runs.add("" + kinds.indexOf(mask[i]));
            i = e;
        }
        GroundTables.one("STATES", "u64", "How many block states there are.", states.size());
        ClimateTables.array("STATE_KINDS", "u64", "The sets of blocks a state can be in, a bit each.", kinds.stream().map(Long::toUnsignedString).toList());
        ClimateTables.array("STATE_RUNS", "u16", "The states in order: how many alike, and which of `STATE_KINDS`.", runs);
        Files.writeString(Path.of(a[0]), out.toString().stripTrailing() + "\n");
        System.out.println(flat.size() + " features, " + pool.size() + " numbers, " + sets.size() + " sets, " + states.size() + " states, " + skipped.size() + " skipped");
        Map<String, List<String>> why = new TreeMap<>();
        skipped.forEach((k, v) -> why.computeIfAbsent(v, x -> new ArrayList<>()).add(k));
        why.forEach((k, v) -> System.out.println("  " + k + ": " + v));
        System.out.println(survivors);
        System.exit(0);
    }

    /** Fields the predicates keep in their parents. */
    static final class TerrainFeatures {
        @SuppressWarnings("unchecked") static HolderSet<Block> blocks(Object p) { return (HolderSet<Block>) get(p, "blocks"); }
        @SuppressWarnings("unchecked") static TagKey<Block> tag(Object p) { return (TagKey<Block>) get(p, "tag"); }
        @SuppressWarnings("unchecked") static TagKey<Block> tag(Object p, String f) { return (TagKey<Block>) get(p, f); }
        @SuppressWarnings("unchecked") static List<Fluid> fluids(Object p) { return ((HolderSet<Fluid>) get(p, "fluids")).stream().map(Holder::value).toList(); }
    }
}
