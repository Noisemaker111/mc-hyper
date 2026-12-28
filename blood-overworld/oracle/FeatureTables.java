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
 * Writes features_1211.blood: every feature of the overworld, the Nether and the End in the order the game gives them their randoms, as one list of numbers that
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
    static final Set<BlockState> plain = new HashSet<>(), mushroom = new HashSet<>(), cane = new HashSet<>(), seagrass = new HashSet<>(), tallSeagrass = new HashSet<>(), dead = new HashSet<>(), lily = new HashSet<>(), cactus = new HashSet<>(), blossom = new HashSet<>(), propagule = new HashSet<>(), roots = new HashSet<>(), azalea = new HashSet<>(), dripleaf = new HashSet<>();
    static final List<Integer> noises = new ArrayList<>();
    static final Set<BlockState> low = new HashSet<>();

    static Object get(Object o, String f) { return TerrainGraph.get(o, f); }
    static Object shared(Class<?> c, String f) { try { var g = c.getDeclaredField(f); g.setAccessible(true); return g.get(null); } catch (ReflectiveOperationException e) { throw new IllegalStateException(e); } }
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

    /** What a template's blocks go through on their way into the world: a count, and where each step is. */
    @SuppressWarnings("unchecked")
    static int processors(Object holder) {
        List<Integer> l = new ArrayList<>();
        for (var p : ((Holder<net.minecraft.world.level.levelgen.structure.templatesystem.StructureProcessorList>) holder).value().list()) l.add(processor(p));
        l.add(0, l.size());
        return put(l);
    }
    @SuppressWarnings("unchecked")
    static int processor(Object p) {
        switch (p.getClass().getSimpleName()) {
            case "BlockRotProcessor": {
                var only = (Optional<HolderSet<Block>>) get(p, "rottableBlocks");
                return put(0, real((Float) get(p, "integrity")), only.isPresent() ? set(only.get()) : -1);
            }
            case "ProtectedBlockProcessor": return put(2, set((TagKey<Block>) get(p, "cannotReplace")));
            case "RuleProcessor": {
                List<Integer> l = new ArrayList<>(List.of(1, 0));
                for (Object r : (List<?>) get(p, "rules")) {
                    Object in = get(r, "inputPredicate");
                    if (!in.getClass().getSimpleName().equals("BlockMatchTest") || !get(r, "locPredicate").getClass().getSimpleName().equals("AlwaysTrueTest") || !get(r, "posPredicate").getClass().getSimpleName().equals("PosAlwaysTrueTest") || !get(r, "blockEntityModifier").getClass().getSimpleName().equals("Passthrough")) throw new Unported("rule");
                    var of = ((Block) get(in, "block")).getStateDefinition().getPossibleStates();
                    l.addAll(List.of(id(of.get(0)), id(of.get(of.size() - 1)), id((BlockState) get(r, "outputState")))); l.set(1, l.get(1) + 1);
                }
                return put(l);
            }
            default: throw new Unported(p.getClass().getSimpleName());
        }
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
        else if (b instanceof DeadBushBlock) dead.addAll(b.getStateDefinition().getPossibleStates());
        else if (b instanceof WaterlilyBlock) lily.addAll(b.getStateDefinition().getPossibleStates());
        else if (b instanceof CactusBlock) cactus.addAll(b.getStateDefinition().getPossibleStates());
        else if (b instanceof SporeBlossomBlock) blossom.addAll(b.getStateDefinition().getPossibleStates());
        else if (b instanceof MangrovePropaguleBlock) propagule.addAll(b.getStateDefinition().getPossibleStates());
        else if (b instanceof HangingRootsBlock) roots.addAll(b.getStateDefinition().getPossibleStates());
        else if (b instanceof AzaleaBlock) azalea.addAll(b.getStateDefinition().getPossibleStates());
        else if (b instanceof CarpetBlock) { /* SET_CARPET */ }
        else if (b instanceof RootsBlock || b instanceof FungusBlock || b instanceof NetherSproutsBlock) low.addAll(b.getStateDefinition().getPossibleStates());
        else if (b instanceof BaseFireBlock) { /* the features that light it ask for a full block it burns on first */ }
        else if (b instanceof SmallDripleafBlock) {
            if (s.getValue(BlockStateProperties.WATERLOGGED) || s.getValue(DoublePlantBlock.HALF) != DoubleBlockHalf.LOWER || id(s) - 1 != id(s.setValue(BlockStateProperties.WATERLOGGED, true)) || id(s) - 2 != id(s.setValue(DoublePlantBlock.HALF, DoubleBlockHalf.UPPER))) throw new Unported("halves of " + s);
            dripleaf.add(s); return;
        }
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
            case "RandomizedIntStateProvider": {
                // how far apart the states of two values are; the source gives the lowest one
                Object from = get(p, "source"); String q = (String) get(p, "propertyName"); int apart = 0, low = 0;
                List<BlockState> of = new ArrayList<>();
                if (from.getClass().getSimpleName().startsWith("Weighted")) for (var w : weighted(get(from, "weightedList"))) of.add((BlockState) w.data()); else of.add((BlockState) get(from, "state"));
                for (BlockState s : of) {
                    IntegerProperty i = (IntegerProperty) s.getProperties().stream().filter(x -> x.getName().equals(q)).findFirst().get();
                    low = i.getPossibleValues().stream().min(Integer::compare).get(); apart = id(s.setValue(i, low + 1)) - id(s.setValue(i, low));
                    if (s.getValue(i) != low) throw new Unported("first " + q + " of " + s);
                    for (int v : i.getPossibleValues()) { if (id(s.setValue(i, v)) != id(s) + (v - low) * apart) throw new Unported("steps of " + s); if (check) survives(s.setValue(i, v)); }
                }
                return put(3, provider(from, check), number(get(p, "values")), apart, low);
            }
            case "RotatedBlockProvider": { Block b = (Block) get(p, "block"); return put(7, id(b.defaultBlockState().setValue(BlockStateProperties.AXIS, Direction.Axis.X))); }
            case "NoiseProvider": {
                List<Integer> l = new ArrayList<>(List.of(4, noise(p, "parameters"), real((double) (Float) get(p, "scale"))));
                listed(l, (List<?>) get(p, "states"), check);
                return put(l);
            }
            case "DualNoiseProvider": {
                Object v = get(p, "variety");
                List<Integer> l = new ArrayList<>(List.of(5, noise(p, "parameters"), real((double) (Float) get(p, "scale")), noise(p, "slowNoiseParameters"), real((double) (Float) get(p, "slowScale")), num(v, "minInclusive"), num(v, "maxInclusive")));
                listed(l, (List<?>) get(p, "states"), check);
                return put(l);
            }
            case "NoiseThresholdProvider": {
                BlockState s = (BlockState) get(p, "defaultState"); if (check) survives(s);
                List<Integer> l = new ArrayList<>(List.of(6, noise(p, "parameters"), real((double) (Float) get(p, "scale")), real((double) (Float) get(p, "threshold")), real((Float) get(p, "highChance")), id(s)));
                listed(l, (List<?>) get(p, "lowStates"), check); listed(l, (List<?>) get(p, "highStates"), check);
                return put(l);
            }
            default: throw new Unported("provider " + n);
        }
    }

    static void listed(List<Integer> l, List<?> from, boolean check) { l.add(from.size()); for (Object o : from) { if (check) survives((BlockState) o); l.add(id((BlockState) o)); } }
    /** A noise blocks are picked by: which of `PICK_OCTAVES` it is. All have the seed 2345 and one octave. */
    static int noise(Object p, String f) {
        Object q = get(p, f);
        if ((Long) get(p, "seed") != 2345L || ((List<?>) get(q, "amplitudes")).size() != 1 || (Double) ((List<?>) get(q, "amplitudes")).get(0) != 1.0) throw new Unported("noise " + q);
        int o = num(q, "firstOctave");
        if (!noises.contains(o)) noises.add(o);
        return noises.indexOf(o);
    }

    static final List<String> TRUNKS = List.of("StraightTrunkPlacer", "FancyTrunkPlacer", "ForkingTrunkPlacer", "GiantTrunkPlacer", "MegaJungleTrunkPlacer", "DarkOakTrunkPlacer", "BendingTrunkPlacer", "CherryTrunkPlacer", "UpwardsBranchingTrunkPlacer");
    static final List<String> CROWNS = List.of("BlobFoliagePlacer", "FancyFoliagePlacer", "BushFoliagePlacer", "SpruceFoliagePlacer", "PineFoliagePlacer", "AcaciaFoliagePlacer", "DarkOakFoliagePlacer", "MegaJungleFoliagePlacer", "MegaPineFoliagePlacer", "CherryFoliagePlacer", "RandomSpreadFoliagePlacer");
    static int kind(List<String> of, Object p) { int k = of.indexOf(p.getClass().getSimpleName()); if (k < 0) throw new Unported("tree part " + p.getClass().getSimpleName()); return k; }

    /** A trunk: its kind, three numbers of its height, and its own. */
    static int trunk(Object t) {
        int k = kind(TRUNKS, t);
        List<Integer> l = new ArrayList<>(List.of(k, num(t, "baseHeight"), num(t, "heightRandA"), num(t, "heightRandB")));
        if (k == 6) { l.add(num(t, "minHeightForLeaves")); l.add(number(get(t, "bendLength"))); }
        if (k == 7) for (String f : new String[]{"branchCount", "branchHorizontalLength", "branchStartOffsetFromTop", "secondBranchStartOffsetFromTop", "branchEndOffsetFromTop"}) l.add(number(get(t, f)));
        if (k == 8) { l.add(number(get(t, "extraBranchSteps"))); l.add(real((Float) get(t, "placeBranchPerLogProbability"))); l.add(number(get(t, "extraBranchLength"))); l.add(set(held(t, "canGrowThrough"))); }
        return put(l);
    }
    /** A crown: its kind, radius and offset, and its own. */
    static int crown(Object t) {
        int k = kind(CROWNS, t);
        List<Integer> l = new ArrayList<>(List.of(k, number(get(t, "radius")), number(get(t, "offset"))));
        if (k <= 2 || k == 7) l.add(num(t, "height"));
        if (k == 3) l.add(number(get(t, "trunkHeight")));
        if (k == 4 || k == 9) l.add(number(get(t, "height")));
        if (k == 8) l.add(number(get(t, "crownHeight")));
        if (k == 9) for (String f : new String[]{"wideBottomLayerHoleChance", "cornerHoleChance", "hangingLeavesChance", "hangingLeavesExtensionChance"}) l.add(real((Float) get(t, f)));
        if (k == 10) { l.add(number(get(t, "foliageHeight"))); l.add(num(t, "leafPlacementAttempts")); }
        return put(l);
    }
    @SuppressWarnings("unchecked") static HolderSet<Block> held(Object o, String f) { return (HolderSet<Block>) get(o, f); }
    /** What a tree wears. */
    static int worn(Object d) {
        String n = d.getClass().getSimpleName();
        switch (n) {
            case "TrunkVineDecorator": return put(0);
            case "LeaveVineDecorator": return put(1, real((Float) get(d, "probability")));
            case "CocoaDecorator": return put(2, real((Float) get(d, "probability")));
            case "BeehiveDecorator": return put(3, real((Float) get(d, "probability")));
            case "AlterGroundDecorator": return put(4, provider(get(d, "provider"), false));
            case "AttachedToLeavesDecorator": {
                List<Integer> l = new ArrayList<>(List.of(5, real((Float) get(d, "probability")), num(d, "exclusionRadiusXZ"), num(d, "exclusionRadiusY"), provider(get(d, "blockProvider"), false), num(d, "requiredEmptyBlocks")));
                List<?> w = (List<?>) get(d, "directions");
                l.add(w.size()); for (Object x : w) l.add(((Direction) x).get3DDataValue());
                return put(l);
            }
            default: throw new Unported("tree wears " + n);
        }
    }
    static int tree(Object c) {
        Object size = get(c, "minimumSize"); OptionalInt least = (OptionalInt) get(size, "minClippedHeight");
        boolean three = size.getClass().getSimpleName().startsWith("Three");
        int sized = three ? put(1, num(size, "limit"), num(size, "upperLimit"), num(size, "lowerSize"), num(size, "middleSize"), num(size, "upperSize")) : put(0, num(size, "limit"), num(size, "lowerSize"), num(size, "upperSize"));
        int root = 0;
        Optional<?> r = (Optional<?>) get(c, "rootPlacer");
        if (r.isPresent()) {
            Object q = r.get(), m = get(q, "mangroveRootPlacement"); Optional<?> above = (Optional<?>) get(q, "aboveRootPlacement");
            BlockState w = (BlockState) get(get(q, "rootProvider"), "state");
            if (id(w) - 1 != id(w.setValue(BlockStateProperties.WATERLOGGED, true))) throw new Unported("wet roots");
            root = put(number(get(q, "trunkOffsetY")), id(w), real((Float) get(above.get(), "aboveRootPlacementChance")), provider(get(above.get(), "aboveRootProvider"), false), set(held(m, "canGrowThrough")), set(held(m, "muddyRootsIn")),
                provider(get(m, "muddyRootsProvider"), false), num(m, "maxRootWidth"), num(m, "maxRootLength"), real((Float) get(m, "randomSkewChance")));
        }
        List<Integer> l = new ArrayList<>(List.of(16, provider(get(c, "trunkProvider"), false), provider(get(c, "dirtProvider"), false), provider(get(c, "foliageProvider"), false), (Boolean) get(c, "forceDirt") ? 1 : 0, (Boolean) get(c, "ignoreVines") ? 1 : 0,
            trunk(get(c, "trunkPlacer")), crown(get(c, "foliagePlacer")), root, least.orElse(-1), sized));
        List<?> d = (List<?>) get(c, "decorators");
        l.add(d.size()); for (Object x : d) l.add(worn(x));
        return put(l);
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
            case "CountOnEveryLayerPlacement": return new int[]{14, number(get(m, "count")), 0, 0, 0};
            case "FixedPlacement": {
                List<?> p = (List<?>) get(m, "positions"); if (p.size() != 1) throw new Unported("places");
                Vec3i v = (Vec3i) p.get(0); return new int[]{15, v.getX(), v.getY(), v.getZ(), 0};
            }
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

    static com.mojang.serialization.DynamicOps<com.google.gson.JsonElement> files;
    static final Map<ConfiguredFeature<?, ?>, String> fileOf = new IdentityHashMap<>();
    /** A feature as a server has it: from its data file, which does not say all that the code behind it says (a cherry's corner holes). */
    static ConfiguredFeature<?, ?> asServed(ConfiguredFeature<?, ?> f) {
        String name = fileOf.get(f);
        if (name == null) return f;
        try (var in = new java.io.InputStreamReader(Block.class.getResourceAsStream("/data/minecraft/worldgen/configured_feature/" + name + ".json"))) {
            return ConfiguredFeature.DIRECT_CODEC.parse(files, com.google.gson.JsonParser.parseReader(in)).getOrThrow();
        } catch (java.io.IOException e) { throw new java.io.UncheckedIOException(e); }
    }

    @SuppressWarnings("unchecked")
    static int feature(ConfiguredFeature<?, ?> built) {
        ConfiguredFeature<?, ?> f = asServed(built);
        String n = BuiltInRegistries.FEATURE.getKey(f.feature()).getPath();
        Object c = f.config();
        switch (n) {
            case "ore", "scattered_ore": {
                List<Integer> l = new ArrayList<>(List.of(n.equals("ore") ? 1 : 42, num(c, "size"), real((Float) get(c, "discardChanceOnAirExposure"))));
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
            case "tree": return tree(c);
            case "simple_random_selector": {
                List<Integer> l = new ArrayList<>(); HolderSet<PlacedFeature> of = (HolderSet<PlacedFeature>) get(c, "features");
                l.add(17); l.add(of.size()); for (Holder<PlacedFeature> x : of) l.add(placed(x));
                return put(l);
            }
            case "random_boolean_selector": return put(18, placed((Holder<PlacedFeature>) get(c, "featureTrue")), placed((Holder<PlacedFeature>) get(c, "featureFalse")));
            case "huge_brown_mushroom", "huge_red_mushroom": {
                BlockState cap = (BlockState) get(get(c, "capProvider"), "state");
                int first = id(cap.getBlock().getStateDefinition().getPossibleStates().get(0));
                // trees.blood reads the sides from the number: down, east, north, south, up, west, a set bit for a missing one
                for (BlockState s : cap.getBlock().getStateDefinition().getPossibleStates()) {
                    int bits = 0;
                    for (BooleanProperty q : List.of(BlockStateProperties.DOWN, BlockStateProperties.EAST, BlockStateProperties.NORTH, BlockStateProperties.SOUTH, BlockStateProperties.UP, BlockStateProperties.WEST)) bits = bits * 2 + (s.getValue(q) ? 0 : 1);
                    if (id(s) != first + bits) throw new Unported("sides of " + cap);
                }
                return put(n.contains("red") ? 20 : 19, first, id(cap) - first, id((BlockState) get(get(c, "stemProvider"), "state")), num(c, "foliageRadius"));
            }
            case "vines": return put(21);
            case "bamboo": return put(22, real((Float) get(c, "probability")));
            case "root_system": {
                BlockState hang = (BlockState) get(get(c, "hangingRootStateProvider"), "state"); survives(hang);
                return put(23, placed((Holder<PlacedFeature>) get(c, "treeFeature")), num(c, "requiredVerticalSpaceForTree"), num(c, "rootRadius"), set((TagKey<Block>) get(c, "rootReplaceable")), provider(get(c, "rootStateProvider"), false), num(c, "rootPlacementAttempts"),
                    num(c, "rootColumnMaxHeight"), num(c, "hangingRootRadius"), num(c, "hangingRootsVerticalSpan"), id(hang), num(c, "hangingRootPlacementAttempts"), num(c, "allowedVerticalWaterForTree"), predicate(get(c, "allowedTreePosition")));
            }
            case "ice_spike": return put(24);
            case "iceberg": return put(25, id((BlockState) get(c, "state")));
            case "blue_ice": return put(26);
            case "forest_rock": return put(27, id((BlockState) get(c, "state")));
            case "desert_well": return put(28);
            case "sea_pickle": return put(29, number(get(c, "count")));
            case "coral_tree": return put(30);
            case "coral_claw": return put(31);
            case "coral_mushroom": return put(32);
            case "vegetation_patch": return patch(33, c);
            case "waterlogged_vegetation_patch": return patch(34, c);
            case "dripstone_cluster": return put(35, num(c, "floorToCeilingSearchRange"), number(get(c, "height")), number(get(c, "radius")), num(c, "maxStalagmiteStalactiteHeightDiff"), num(c, "heightDeviation"), number(get(c, "dripstoneBlockLayerThickness")),
                fraction(get(c, "density")), fraction(get(c, "wetness")), real((Float) get(c, "chanceOfDripstoneColumnAtMaxDistanceFromCenter")), num(c, "maxDistanceFromEdgeAffectingChanceOfDripstoneColumn"), num(c, "maxDistanceFromCenterAffectingHeightBias"));
            case "large_dripstone": {
                var r = (net.minecraft.util.valueproviders.IntProvider) get(c, "columnRadius");
                return put(36, num(c, "floorToCeilingSearchRange"), r.getMinValue(), r.getMaxValue(), fraction(get(c, "heightScale")), real((Float) get(c, "maxColumnRadiusToCaveHeightRatio")), fraction(get(c, "stalactiteBluntness")), fraction(get(c, "stalagmiteBluntness")),
                    fraction(get(c, "windSpeed")), num(c, "minRadiusForWind"), real((Float) get(c, "minBluntnessForWind")));
            }
            case "sculk_patch": return put(38, num(c, "chargeCount"), num(c, "amountPerCharge"), num(c, "spreadAttempts"), num(c, "growthRounds"), num(c, "spreadRounds"), number(get(c, "extraRareGrowths")), real((Float) get(c, "catalystChance")));
            case "pointed_dripstone": return put(37, real((Float) get(c, "chanceOfTallerDripstone")), real((Float) get(c, "chanceOfDirectionalSpread")), real((Float) get(c, "chanceOfSpreadRadius2")), real((Float) get(c, "chanceOfSpreadRadius3")));
            case "block_pile": return put(40, provider(get(c, "stateProvider"), false));
            case "fossil": return put(39, num(c, "maxEmptyCornersAllowed"), ((List<?>) get(c, "fossilStructures")).size(), processors(get(c, "fossilProcessors")), processors(get(c, "overlayProcessors")));
            case "glowstone_blob": return put(41);
            case "basalt_pillar": return put(43);
            case "weeping_vines": return put(44);
            case "huge_fungus":
                return put(45, id((BlockState) get(c, "validBaseState")), id((BlockState) get(c, "stemState")), id((BlockState) get(c, "hatState")), id((BlockState) get(c, "decorState")), predicate(get(c, "replaceableBlocks")), (Boolean) get(c, "planted") ? 1 : 0);
            case "nether_forest_vegetation": return put(46, provider(get(c, "stateProvider"), true), num(c, "spreadWidth"), num(c, "spreadHeight"));
            case "twisting_vines": return put(47, num(c, "spreadWidth"), num(c, "spreadHeight"), num(c, "maxHeight"));
            case "delta_feature": return put(48, id((BlockState) get(c, "contents")), id((BlockState) get(c, "rim")), number(get(c, "size")), number(get(c, "rimSize")));
            case "basalt_columns": return put(49, number(get(c, "reach")), number(get(c, "height")));
            case "netherrack_replace_blobs": return put(50, id((BlockState) get(c, "targetState")), id((BlockState) get(c, "replaceState")), number(get(c, "radius")));
            case "end_spike":
                if (!((List<?>) get(c, "spikes")).isEmpty() || (Boolean) get(c, "crystalInvulnerable")) throw new Unported("spikes");
                return put(51);
            case "end_platform": return put(52);
            case "bonus_chest": return put(56, id(Blocks.CHEST.defaultBlockState()), id(Blocks.TORCH.defaultBlockState()), set(x -> x.isFaceSturdy(new OneBlock(x), BlockPos.ZERO, Direction.UP, SupportType.CENTER)), set(x -> x.isAir() || x.getCollisionShape(new OneBlock(x), BlockPos.ZERO).isEmpty()));
            case "void_start_platform": return put(57, id(Blocks.STONE.defaultBlockState()), id(Blocks.COBBLESTONE.defaultBlockState()));
            case "end_gateway": {
                Vec3i v = (Vec3i) ((Optional<?>) get(c, "exit")).orElse(null);
                if (v == null) return put(53, 0, 0, 0, 2); // looks for its own way out once someone steps in
                return put(53, v.getX(), v.getY(), v.getZ(), (Boolean) get(c, "exact") ? 1 : 0);
            }
            case "chorus_plant": return put(54);
            case "end_island": return put(55);
            default: throw new Unported(n);
        }
    }

    /** A world of one block and air, for what a block is asked about itself. */
    record OneBlock(BlockState state) implements net.minecraft.world.level.BlockGetter {
        public net.minecraft.world.level.block.entity.BlockEntity getBlockEntity(BlockPos p) { return null; }
        public BlockState getBlockState(BlockPos p) { return p.equals(BlockPos.ZERO) ? state : Blocks.AIR.defaultBlockState(); }
        public FluidState getFluidState(BlockPos p) { return getBlockState(p).getFluidState(); }
        public int getHeight() { return 384; }
        public int getMinBuildHeight() { return -64; }
    }

    /** Every feature of one kind by its name, whatever world has it, as `/place feature` and a data pack ask for them. */
    static <T> void named(HolderLookup.Provider all, String kind, ResourceKey<? extends Registry<T>> of, java.util.function.ToIntFunction<Holder<T>> put) {
        List<String> names = new ArrayList<>(), at = new ArrayList<>();
        all.lookupOrThrow(of).listElements().sorted(Comparator.comparing(h -> h.key().location().getPath())).forEach(h -> {
            String name = h.key().location().getPath(); names.add('"' + name + '"');
            try { at.add("" + put.applyAsInt(h)); } catch (Unported u) { skipped.put(kind.toLowerCase() + " " + name, u.getMessage()); at.add("0"); }
        });
        ClimateTables.array(kind + "_NAMES", "str", "Every " + kind.toLowerCase() + " feature, by name.", names);
        ClimateTables.array(kind + "_AT", "u64", "Where each of `" + kind + "_NAMES` is in `FEATURES`, with heights as the overworld counts them; 0 for one that is not ported.", at);
    }

    /** The features of a world whose biomes are listed by hand in its ground's file, `of` in that order. */
    static void world(HolderLookup.Provider all, String name, BiomeSource source, List<String> of, int words) {
        GroundTables.low = 0; GroundTables.high = 127;
        var steps = FeatureSorter.buildFeaturesPerStep(List.copyOf(source.possibleBiomes()), h -> h.value().getGenerationSettings().features(), true);
        Map<PlacedFeature, Holder<PlacedFeature>> holders = new IdentityHashMap<>(); Map<PlacedFeature, String> names = new IdentityHashMap<>();
        all.lookupOrThrow(Registries.PLACED_FEATURE).listElements().forEach(h -> { holders.put(h.value(), h); names.put(h.value(), h.key().location().getPath()); });
        List<String> starts = new ArrayList<>(), places = new ArrayList<>(), has = new ArrayList<>(); List<PlacedFeature> flat = new ArrayList<>();
        for (var s : steps) { starts.add("" + flat.size()); for (PlacedFeature p : s.features()) { if (flat.contains(p)) throw new IllegalStateException("in two steps"); flat.add(p); places.add("" + placed(holders.get(p))); } }
        while (starts.size() < 12) starts.add("" + flat.size());
        if (flat.size() > words * 64) throw new IllegalStateException("features of " + name);
        for (String b : of) {
            long[] w = new long[words];
            for (var l : all.lookupOrThrow(Registries.BIOME).getOrThrow(ResourceKey.create(Registries.BIOME, net.minecraft.resources.ResourceLocation.parse(b))).value().getGenerationSettings().features())
                for (var h : l) { int i = flat.indexOf(h.value()); w[i >> 6] |= 1L << (i & 63); }
            for (long x : w) has.add(Long.toUnsignedString(x));
        }
        ClimateTables.source = "biome/FeatureSorter.buildFeaturesPerStep";
        ClimateTables.array(name + "_FEATURE_STEPS", "u64", "As `FEATURE_STEPS`, of " + flat.stream().map(names::get).toList() + ".", starts);
        ClimateTables.array(name + "_FEATURE_NAMES", "str", "As `FEATURE_NAMES`.", flat.stream().map(p -> '"' + names.get(p) + '"').toList());
        ClimateTables.array(name + "_FEATURE_AT", "u64", "As `FEATURE_AT`.", places);
        ClimateTables.array(name + "_BIOME_FEATURES", "u64", "As `BIOME_FEATURES`, by `" + name + "_BIOMES`.", has);
    }

    /** A FloatProvider. */
    static int fraction(Object p) {
        String n = p.getClass().getSimpleName();
        switch (n) {
            case "ConstantFloat": return put(0, real((Float) get(p, "value")));
            case "UniformFloat": return put(1, real((Float) get(p, "minInclusive")), real((Float) get(p, "maxExclusive")));
            case "ClampedNormalFloat": return put(2, real((Float) get(p, "min")), real((Float) get(p, "max")), real((Float) get(p, "mean")), real((Float) get(p, "deviation")));
            default: throw new Unported("fraction " + n);
        }
    }
    /** A patch of ground in a cave; what it is laid with must be a block of one state, for the reader compares states. */
    @SuppressWarnings("unchecked")
    static int patch(int kind, Object c) {
        Object g = get(c, "groundState"); List<BlockState> of = new ArrayList<>();
        if (g.getClass().getSimpleName().startsWith("Weighted")) for (var w : weighted(get(g, "weightedList"))) of.add((BlockState) w.data()); else of.add((BlockState) get(g, "state"));
        for (BlockState s : of) if (s.getBlock().getStateDefinition().getPossibleStates().size() != 1) throw new Unported("ground " + s);
        Direction d = (Direction) get(get(c, "surface"), "direction");
        return put(kind, set((TagKey<Block>) get(c, "replaceable")), provider(g, false), placed((Holder<PlacedFeature>) get(c, "vegetationFeature")), d.getStepY(), number(get(c, "depth")), real((Float) get(c, "extraBottomBlockChance")),
            num(c, "verticalRange"), real((Float) get(c, "vegetationChance")), number(get(c, "xzRadius")), real((Float) get(c, "extraEdgeColumnChance")));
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

    @SuppressWarnings("unchecked")
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        for (Block b : BuiltInRegistries.BLOCK) states.addAll(b.getStateDefinition().getPossibleStates());
        var all = VanillaRegistries.createLookup();
        files = net.minecraft.resources.RegistryOps.create(com.mojang.serialization.JsonOps.INSTANCE, all);
        all.lookupOrThrow(Registries.CONFIGURED_FEATURE).listElements().forEach(h -> fileOf.put(h.value(), h.key().location().getPath()));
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
        // the height maps look at these alone, so they are in the first word
        set(BlockState::isAir); set(BlockState::blocksMotion); set(x -> !x.getFluidState().isEmpty()); set(x -> x.getBlock() instanceof LeavesBlock);
        for (var s : steps) {
            starts.add("" + flat.size());
            for (PlacedFeature p : s.features()) {
                if (flat.contains(p)) throw new IllegalStateException("in two steps: " + names.get(p));
                flat.add(p); said.add('"' + names.get(p) + '"');
                try { places.add("" + placed(holders.get(p))); } catch (Unported u) { skipped.put(names.get(p), u.getMessage()); places.add("0"); }
            }
        }
        starts.add("" + flat.size());
        List<String> pieces = new ArrayList<>();
        for (String n : JigsawTables.features(all)) pieces.add("" + placed(all.lookupOrThrow(Registries.PLACED_FEATURE).getOrThrow(ResourceKey.create(Registries.PLACED_FEATURE, net.minecraft.resources.ResourceLocation.withDefaultNamespace(n)))));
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
        set("SET_STORE", "What can be filled from loot.", set(s -> s.getBlock() instanceof EntityBlock e && e.newBlockEntity(BlockPos.ZERO, s) instanceof net.minecraft.world.RandomizableContainer));
        Set<Block> loose = tag(net.minecraft.tags.BlockTags.UNSTABLE_BOTTOM_CENTER);
        set("SET_HANGS", "What a chain can hang from.", set(s -> !loose.contains(s.getBlock()) && !(s.getBlock() instanceof FallingBlock) && s.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, Direction.DOWN, SupportType.CENTER)));
        set("SET_STILL", "Water and lava at rest.", set(s -> s == Blocks.WATER.defaultBlockState() || s == Blocks.LAVA.defaultBlockState()));
        Set<?> round = (Set<?>) shared(net.minecraft.world.level.levelgen.structure.StructurePiece.class, "SHAPE_CHECK_BLOCKS");
        set("SET_LOOKS_ROUND", "What of a hand-built piece takes its shape from its neighbours once its chunk is first used.", set(s -> round.contains(s.getBlock())));
        set("SET_GIVES_WAY", "What the posts of structures pass through.", set(s -> s.isAir() || s.liquid() || s.is(Blocks.GLOW_LICHEN) || s.is(Blocks.SEAGRASS) || s.is(Blocks.TALL_SEAGRASS)));
        Set<Block> room = tag(net.minecraft.tags.BlockTags.REPLACEABLE_BY_TREES), logs = tag(net.minecraft.tags.BlockTags.LOGS), dry = tag(net.minecraft.tags.BlockTags.DEAD_BUSH_MAY_PLACE_ON), shoots = tag(net.minecraft.tags.BlockTags.BAMBOO_PLANTABLE_ON);
        set("SET_TREE_ROOM", "What a tree grows through.", set(s -> s.isAir() || room.contains(s.getBlock())));
        set("SET_TALL", "Plants of two blocks on land, both halves.", set(s -> s.getBlock() instanceof DoublePlantBlock && !(s.getBlock() instanceof TallSeagrassBlock)));
        set("SET_LOG", "Logs.", set(s -> logs.contains(s.getBlock())));
        set("SET_DIRT", "Dirt of any kind.", set(s -> dirt.contains(s.getBlock())));
        set("SET_VINE", "Vines.", set(s -> s.is(Blocks.VINE)));
        set("SET_WET", "Blocks with water in them, still or running.", set(s -> s.getFluidState().is(Fluids.WATER) || s.getFluidState().is(Fluids.FLOWING_WATER)));
        set("SET_LAVA", "Blocks with lava in them.", set(s -> s.getFluidState().is(Fluids.LAVA) || s.getFluidState().is(Fluids.FLOWING_LAVA)));
        set("SET_SOURCE", "Blocks with a source of a fluid.", set(s -> s.getFluidState().isSource()));
        set("SET_FALLS", "Blocks that fall when nothing holds them.", set(s -> s.getBlock() instanceof FallingBlock));
        set("SET_CARPET", "Carpets.", set(s -> s.getBlock() instanceof CarpetBlock));
        set("SET_SNOWS", "What turns the ground under it snowy.", set(s -> s.is(Blocks.SNOW) || s.is(Blocks.SNOW_BLOCK) || s.is(Blocks.POWDER_SNOW)));
        set("SET_WATERED", "Leaves, roots and the like that hold water.", set(s -> s.hasProperty(BlockStateProperties.WATERLOGGED) && s.getValue(BlockStateProperties.WATERLOGGED)));
        set("SET_BAMBOO_SOIL", "What bamboo stands on.", set(s -> shoots.contains(s.getBlock())));
        set("SET_DEAD_BUSH", "Dead bushes.", set(dead::contains));
        set("SET_DEAD_BUSH_SOIL", "What they stand on.", set(s -> dry.contains(s.getBlock())));
        set("SET_LILY", "Lily pads.", set(lily::contains));
        set("SET_LILY_HOLDS", "What they lie on.", set(s -> s.getFluidState().is(Fluids.WATER) || s.getBlock() instanceof IceBlock));
        set("SET_CACTUS", "Cactus.", set(cactus::contains));
        set("SET_CACTUS_SOIL", "What cactus stands on.", set(s -> s.is(Blocks.CACTUS) || sand.contains(s.getBlock())));
        set("SET_BLOSSOM", "Spore blossoms.", set(blossom::contains));
        set("SET_BLOSSOM_HOLDS", "What they hang from.", set(s -> !loose.contains(s.getBlock()) && s.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, Direction.DOWN, SupportType.CENTER)));
        set("SET_PROPAGULE", "Mangrove propagules that stand.", set(s -> propagule.contains(s) && !s.getValue(BlockStateProperties.HANGING)));
        set("SET_PROPAGULE_HUNG", "Mangrove propagules that hang from their leaves.", set(s -> s.is(Blocks.MANGROVE_PROPAGULE) && s.getValue(BlockStateProperties.HANGING)));
        set("SET_PROPAGULE_SOIL", "What they stand on.", set(s -> dirt.contains(s.getBlock()) || s.is(Blocks.FARMLAND) || s.is(Blocks.CLAY)));
        set("SET_ROOTS", "Hanging roots.", set(roots::contains));
        Set<Block> stone = tag(net.minecraft.tags.BlockTags.BASE_STONE_OVERWORLD), drips = tag(net.minecraft.tags.BlockTags.DRIPSTONE_REPLACEABLE), corals = tag(net.minecraft.tags.BlockTags.CORALS), leafs = tag(net.minecraft.tags.BlockTags.SMALL_DRIPLEAF_PLACEABLE);
        set("SET_AZALEA", "Azaleas; they stand on what propagules do.", set(azalea::contains));
        set("SET_DRIPLEAF", "The lower half of a small dripleaf, dry.", set(dripleaf::contains));
        set("SET_DRIPLEAF_SOIL", "What it stands on out of water.", set(s -> leafs.contains(s.getBlock())));
        set("SET_SOAKS", "Dripleaf out of water; the wet one is one before it.", set(s -> (s.getBlock() instanceof BigDripleafBlock || s.getBlock() instanceof BigDripleafStemBlock || s.getBlock() instanceof SmallDripleafBlock) && !s.getValue(BlockStateProperties.WATERLOGGED)));
        for (BlockState s : states) if ((s.getBlock() instanceof BigDripleafBlock || s.getBlock() instanceof BigDripleafStemBlock) && !s.getValue(BlockStateProperties.WATERLOGGED) && id(s) - 1 != id(s.setValue(BlockStateProperties.WATERLOGGED, true))) throw new IllegalStateException("wet " + s);
        set("SET_ICE_ROOM", "What an ice spike takes the place of.", set(s -> s.isAir() || dirt.contains(s.getBlock()) || s.is(Blocks.SNOW_BLOCK) || s.is(Blocks.ICE)));
        set("SET_ROCK_BED", "What a mossy rock lies on.", set(s -> dirt.contains(s.getBlock()) || stone.contains(s.getBlock())));
        set("SET_PICKLE_HOLDS", "What sea pickles stand on.", set(s -> !s.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO).getFaceShape(Direction.UP).isEmpty() || s.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, Direction.UP)));
        set("SET_CORAL", "Coral that is no full block.", set(s -> corals.contains(s.getBlock())));
        set("SET_LAVA_BLOCK", "Lava, still or running.", set(s -> s.is(Blocks.LAVA)));
        set("SET_BASE_STONE", "The stones of the overworld.", set(s -> stone.contains(s.getBlock())));
        set("SET_DRIP_ROOM", "What great dripstone goes through.", set(s -> s.isAir() || s.is(Blocks.WATER) || s.is(Blocks.LAVA)));
        set("SET_DRIP_REPLACES", "What turns to dripstone.", set(s -> drips.contains(s.getBlock())));
        set("SET_DRIP_BASE", "What dripstone grows from.", set(s -> s.is(Blocks.DRIPSTONE_BLOCK) || drips.contains(s.getBlock())));
        set("SET_DRIP_ENDS", "What ends a room for great dripstone.", set(s -> s.is(Blocks.DRIPSTONE_BLOCK) || drips.contains(s.getBlock()) || s.is(Blocks.LAVA)));
        set("SET_NO_POOL", "What no pool among dripstone takes the place of.", set(s -> s.is(Blocks.WATER) || s.is(Blocks.DRIPSTONE_BLOCK) || s.is(Blocks.POINTED_DRIPSTONE)));
        set("SET_POOL_SIDE", "What can be beside such a pool.", set(s -> stone.contains(s.getBlock()) || s.getFluidState().is(Fluids.WATER) || s.getFluidState().is(Fluids.FLOWING_WATER)));
        Set<Block> eats = tag(net.minecraft.tags.BlockTags.SCULK_REPLACEABLE_WORLD_GEN), food = tag(net.minecraft.tags.BlockTags.SCULK_REPLACEABLE), fire = tag(net.minecraft.tags.BlockTags.FIRE);
        set("SET_FULL_SHAPE", "Blocks that fill their whole place to walk on.", set(s -> s.isCollisionShapeFullBlock(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)));
        set("SET_SCULK_EATS", "What sculk takes the place of as the world is made.", set(s -> eats.contains(s.getBlock())));
        set("SET_SCULK_FOOD", "What it takes the place of later.", set(s -> food.contains(s.getBlock())));
        set("SET_SCULK_GROWTH", "Sculk sensors and shriekers.", set(s -> s.is(Blocks.SCULK_SENSOR) || s.is(Blocks.SCULK_SHRIEKER)));
        set("SET_NO_VEIN", "What a sculk vein does not cling to.", set(s -> s.is(Blocks.SCULK) || s.is(Blocks.SCULK_CATALYST) || s.is(Blocks.MOVING_PISTON)));
        set("SET_VEIN_ROOM", "What a sculk vein takes the place of.", set(s -> (s.getFluidState().isEmpty() || s.getFluidState().is(Fluids.WATER)) && !fire.contains(s.getBlock()) && (s.canBeReplaced() || s.isAir() || s.is(Blocks.SCULK_VEIN) || s.is(Blocks.WATER) && s.getFluidState().isSource())));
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
        List<Block> leafy = List.of(Blocks.OAK_LEAVES, Blocks.SPRUCE_LEAVES, Blocks.BIRCH_LEAVES, Blocks.JUNGLE_LEAVES, Blocks.ACACIA_LEAVES, Blocks.CHERRY_LEAVES, Blocks.DARK_OAK_LEAVES, Blocks.MANGROVE_LEAVES, Blocks.AZALEA_LEAVES, Blocks.FLOWERING_AZALEA_LEAVES);
        int leaf = id(Blocks.OAK_LEAVES.getStateDefinition().getPossibleStates().get(0));
        for (Block b : leafy) for (BlockState s : b.getStateDefinition().getPossibleStates())
            if (id(s) != leaf + leafy.indexOf(b) * 28 + (s.getValue(LeavesBlock.DISTANCE) - 1) * 4 + (s.getValue(LeavesBlock.PERSISTENT) ? 0 : 2) + (s.getValue(LeavesBlock.WATERLOGGED) ? 0 : 1)) throw new IllegalStateException("leaves " + s);
        state("LEAVES", "The first of the leaves: 28 of each kind, four a step from the log, and the wet one before the dry.", Blocks.OAK_LEAVES.getStateDefinition().getPossibleStates().get(0));
        for (Block b : BuiltInRegistries.BLOCK) if (logs.contains(b)) for (Direction.Axis x : Direction.Axis.values()) if (id(b.defaultBlockState().setValue(RotatedPillarBlock.AXIS, x)) != id(b.defaultBlockState()) + x.ordinal() - 1) throw new IllegalStateException("log " + b);
        BlockState vine = Blocks.VINE.getStateDefinition().getPossibleStates().get(0);
        for (BlockState s : Blocks.VINE.getStateDefinition().getPossibleStates()) {
            int bits = 0;
            for (BooleanProperty q : List.of(VineBlock.EAST, VineBlock.NORTH, VineBlock.SOUTH, VineBlock.UP, VineBlock.WEST)) bits = bits * 2 + (s.getValue(q) ? 0 : 1);
            if (id(s) != id(vine) + bits) throw new IllegalStateException("vine " + s);
        }
        state("VINE", "A vine on every side; a set bit for a missing one: east, north, south, up, west.", vine);
        BlockState cocoa = Blocks.COCOA.getStateDefinition().getPossibleStates().get(0); int turn = 0;
        for (Direction d : new Direction[]{Direction.NORTH, Direction.SOUTH, Direction.WEST, Direction.EAST}) { for (int g = 0; g < 3; g++) if (id(cocoa.setValue(CocoaBlock.AGE, g).setValue(CocoaBlock.FACING, d)) != id(cocoa) + g * 4 + turn) throw new IllegalStateException("cocoa"); turn++; }
        state("COCOA", "Cocoa of age 0 facing north; south, west and east follow, then the older.", cocoa);
        state("BEE_NEST", "A bee nest facing south.", Blocks.BEE_NEST.defaultBlockState().setValue(BeehiveBlock.FACING, Direction.SOUTH));
        state("PODZOL", "Podzol.", Blocks.PODZOL.defaultBlockState());
        for (Block b : List.of(Blocks.GRASS_BLOCK, Blocks.MYCELIUM)) if (id(b.defaultBlockState()) - 1 != id(b.defaultBlockState().setValue(BlockStateProperties.SNOWY, true))) throw new IllegalStateException("snowy " + b);
        BlockState shoot = Blocks.BAMBOO.defaultBlockState().setValue(BambooStalkBlock.AGE, 1).setValue(BambooStalkBlock.LEAVES, BambooLeaves.NONE).setValue(BambooStalkBlock.STAGE, 0), broad = shoot.setValue(BambooStalkBlock.LEAVES, BambooLeaves.LARGE);
        ClimateTables.array("BAMBOO", "u16", "Bamboo: its stalk, its last piece, the one under it and the one under that.", List.of("" + id(shoot), "" + id(broad.setValue(BambooStalkBlock.STAGE, 1)), "" + id(broad), "" + id(shoot.setValue(BambooStalkBlock.LEAVES, BambooLeaves.SMALL))));
        state("BLUE_ICE", "Blue ice.", Blocks.BLUE_ICE.defaultBlockState());
        for (int i = 0; i < 8; i++) if (id(Blocks.SNOW.defaultBlockState().setValue(SnowLayerBlock.LAYERS, i + 1)) != id(Blocks.SNOW.defaultBlockState()) + i) throw new IllegalStateException("snow");
        ClimateTables.array("WELL", "u16", "A desert well: sandstone, its slab, sand and suspicious sand.", List.of("" + id(Blocks.SANDSTONE.defaultBlockState()), "" + id(Blocks.SANDSTONE_SLAB.defaultBlockState()), "" + id(Blocks.SAND.defaultBlockState()), "" + id(Blocks.SUSPICIOUS_SAND.defaultBlockState())));
        List<String> pickles = new ArrayList<>(), walls = new ArrayList<>(), drip = new ArrayList<>();
        for (int i = 1; i <= 4; i++) pickles.add("" + id(Blocks.SEA_PICKLE.defaultBlockState().setValue(SeaPickleBlock.PICKLES, i)));
        ClimateTables.array("PICKLES", "u16", "One to four sea pickles, in water.", pickles);
        ClimateTables.array("CORAL_BLOCKS", "u16", "Blocks of coral, in their tag's order.", tag(net.minecraft.tags.BlockTags.CORAL_BLOCKS).stream().map(b -> "" + id(b.defaultBlockState())).toList());
        ClimateTables.array("CORALS", "u16", "Coral on top of others, in their tag's order.", corals.stream().map(b -> "" + id(b.defaultBlockState())).toList());
        for (Block b : tag(net.minecraft.tags.BlockTags.WALL_CORALS)) for (Direction d : new Direction[]{Direction.NORTH, Direction.EAST, Direction.SOUTH, Direction.WEST}) walls.add("" + id(b.defaultBlockState().setValue(BaseCoralWallFanBlock.FACING, d)));
        ClimateTables.array("WALL_CORALS", "u16", "Coral on the sides of others, in their tag's order, each facing north, east, south, west.", walls);
        state("DRIPSTONE", "A block of dripstone.", Blocks.DRIPSTONE_BLOCK.defaultBlockState());
        for (Direction d : new Direction[]{Direction.DOWN, Direction.UP}) for (DripstoneThickness t : DripstoneThickness.values()) for (boolean w : new boolean[]{false, true}) drip.add("" + id(Blocks.POINTED_DRIPSTONE.defaultBlockState().setValue(PointedDripstoneBlock.TIP_DIRECTION, d).setValue(PointedDripstoneBlock.THICKNESS, t).setValue(PointedDripstoneBlock.WATERLOGGED, w)));
        if (!Arrays.toString(DripstoneThickness.values()).equals("[tip_merge, tip, frustum, middle, base]")) throw new IllegalStateException("points " + Arrays.toString(DripstoneThickness.values()));
        ClimateTables.array("DRIPS", "u16", "Pointed dripstone, down then up: where two meet, a tip, under it, the middle and the base, each dry then in water.", drip);
        for (Block b : BuiltInRegistries.BLOCK) if (b instanceof SculkBehaviour && b != Blocks.SCULK && b != Blocks.SCULK_VEIN) throw new IllegalStateException("sculk " + b);
        BlockState thread = Blocks.SCULK_VEIN.getStateDefinition().getPossibleStates().get(0);
        for (BlockState s : Blocks.SCULK_VEIN.getStateDefinition().getPossibleStates()) {
            int bits = 0;
            for (BooleanProperty q : List.of(BlockStateProperties.DOWN, BlockStateProperties.EAST, BlockStateProperties.NORTH, BlockStateProperties.SOUTH, BlockStateProperties.UP, BlockStateProperties.WATERLOGGED, BlockStateProperties.WEST)) bits = bits * 2 + (s.getValue(q) ? 0 : 1);
            if (id(s) != id(thread) + bits) throw new IllegalStateException("sculk vein " + s);
        }
        state("SCULK", "Sculk.", Blocks.SCULK.defaultBlockState());
        state("SCULK_VEIN", "The first sculk vein; its faces are as glow lichen's.", thread);
        state("SCULK_CATALYST", "A sculk catalyst.", Blocks.SCULK_CATALYST.defaultBlockState());
        BlockState hears = Blocks.SCULK_SENSOR.defaultBlockState(), cries = Blocks.SCULK_SHRIEKER.defaultBlockState().setValue(SculkShriekerBlock.CAN_SUMMON, true);
        ClimateTables.array("SCULK_GROWTHS", "u16", "A sculk sensor and a shrieker that summons, each dry then in water.", List.of("" + id(hears), "" + id(hears.setValue(BlockStateProperties.WATERLOGGED, true)), "" + id(cries), "" + id(cries.setValue(BlockStateProperties.WATERLOGGED, true))));
        List<String> chests = new ArrayList<>();
        for (Direction d : new Direction[]{Direction.NORTH, Direction.EAST, Direction.SOUTH, Direction.WEST}) chests.add("" + id(Blocks.CHEST.defaultBlockState().setValue(ChestBlock.FACING, d)));
        ClimateTables.array("CHESTS", "u16", "A chest facing north, east, south, west.", chests);

        // the other worlds come last, so that nothing before them moves
        var nether = all.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST).getOrThrow(MultiNoiseBiomeSourceParameterLists.NETHER);
        world(all, "NETHER", MultiNoiseBiomeSource.createFromPreset(nether), nether.value().parameters().values().stream().map(v -> v.getSecond().unwrapKey().get().location().toString()).toList(), words);
        world(all, "END", TheEndBiomeSource.create(all.lookupOrThrow(Registries.BIOME)), List.of("minecraft:the_end", "minecraft:end_highlands", "minecraft:end_midlands", "minecraft:small_end_islands", "minecraft:end_barrens"), words);
        ClimateTables.source = "block/state/BlockBehaviour$BlockStateBase";
        Set<Block> nylium = tag(net.minecraft.tags.BlockTags.NYLIUM);
        if (!dirt.contains(Blocks.MYCELIUM)) throw new IllegalStateException("fungus and roots stand on different soil");
        set("SET_LOW_PLANT", "Roots, fungus and sprouts of the Nether.", set(low::contains));
        set("SET_LOW_SOIL", "What they stand on.", set(s -> nylium.contains(s.getBlock()) || s.is(Blocks.SOUL_SOIL) || dirt.contains(s.getBlock()) || s.is(Blocks.FARMLAND)));
        set("SET_NYLIUM", "Nylium.", set(s -> nylium.contains(s.getBlock())));
        set("SET_REPLACEABLE", "Blocks others can be built over.", set(BlockState::canBeReplaced));
        List<Block> kept = (List<Block>) shared(DeltaFeature.class, "CANNOT_REPLACE"), bare = (List<Block>) shared(BasaltColumnsFeature.class, "CANNOT_PLACE_ON");
        set("SET_NO_DELTA", "What a delta of lava does not take the place of.", set(s -> s.is(Blocks.LAVA) || kept.contains(s.getBlock())));
        set("SET_NO_COLUMN", "What no column of basalt stands on.", set(s -> bare.contains(s.getBlock())));
        set("SET_BASALT", "Basalt.", set(s -> s.is(Blocks.BASALT)));
        set("SET_GLOWS_UNDER", "What glowstone hangs from.", set(s -> s.is(Blocks.NETHERRACK) || s.is(Blocks.BASALT) || s.is(Blocks.BLACKSTONE)));
        set("SET_OPEN", "Air, water and lava.", set(s -> s.isAir() || s.is(Blocks.WATER) || s.is(Blocks.LAVA)));
        set("SET_CHORUS", "Chorus plants and flowers.", set(s -> s.is(Blocks.CHORUS_PLANT) || s.is(Blocks.CHORUS_FLOWER)));
        ClimateTables.source = "block/Blocks.<clinit>";
        state("GLOWSTONE", "Glowstone.", Blocks.GLOWSTONE.defaultBlockState());
        for (Block b : List.of(Blocks.WEEPING_VINES, Blocks.TWISTING_VINES)) for (int i = 0; i < 26; i++) if (id(b.defaultBlockState().setValue(GrowingPlantHeadBlock.AGE, i)) != id(b.defaultBlockState()) + i) throw new IllegalStateException("ages of " + b);
        ClimateTables.array("WEEPING_VINES", "u16", "The end of weeping vines at age 0, older ones after it, and what is over it.", List.of("" + id(Blocks.WEEPING_VINES.defaultBlockState()), "" + id(Blocks.WEEPING_VINES_PLANT.defaultBlockState())));
        ClimateTables.array("TWISTING_VINES", "u16", "The same of twisting vines, which grow up.", List.of("" + id(Blocks.TWISTING_VINES.defaultBlockState()), "" + id(Blocks.TWISTING_VINES_PLANT.defaultBlockState())));
        state("FIRE", "Fire on top of a block.", Blocks.FIRE.defaultBlockState());
        state("END_GATEWAY", "A gateway of the End.", Blocks.END_GATEWAY.defaultBlockState());
        BlockState bars = Blocks.IRON_BARS.getStateDefinition().getPossibleStates().get(0), pipe = Blocks.CHORUS_PLANT.getStateDefinition().getPossibleStates().get(0);
        for (BlockState s : Blocks.IRON_BARS.getStateDefinition().getPossibleStates()) {
            int bits = 0;
            for (BooleanProperty q : List.of(IronBarsBlock.EAST, IronBarsBlock.NORTH, IronBarsBlock.SOUTH, IronBarsBlock.WATERLOGGED, IronBarsBlock.WEST)) bits = bits * 2 + (s.getValue(q) ? 0 : 1);
            if (id(s) != id(bars) + bits) throw new IllegalStateException("bars " + s);
        }
        for (BlockState s : Blocks.CHORUS_PLANT.getStateDefinition().getPossibleStates()) {
            int bits = 0;
            for (BooleanProperty q : List.of(PipeBlock.DOWN, PipeBlock.EAST, PipeBlock.NORTH, PipeBlock.SOUTH, PipeBlock.UP, PipeBlock.WEST)) bits = bits * 2 + (s.getValue(q) ? 0 : 1);
            if (id(s) != id(pipe) + bits) throw new IllegalStateException("chorus " + s);
        }
        state("IRON_BARS", "Iron bars joined all round, in water; a set bit for what is missing: east, north, south, the water, west.", bars);
        state("CHORUS_PLANT", "A chorus plant joined every way; a set bit for a missing one: down, east, north, south, up, west.", pipe);
        state("CHORUS_FLOWER", "A chorus flower of age 5.", Blocks.CHORUS_FLOWER.defaultBlockState().setValue(ChorusFlowerBlock.AGE, 5));
        ClimateTables.source = "biome/FeatureSorter.buildFeaturesPerStep";
        ClimateTables.array("FEATURE_STEPS", "u64", "Where each step's features begin among them all.", starts);
        ClimateTables.array("FEATURE_NAMES", "str", "Every overworld feature, in the game's order.", said);
        ClimateTables.array("FEATURE_AT", "u64", "Where each is in `FEATURES`; 0 for one that is not ported.", places);
        ClimateTables.array("PIECE_FEATURES", "u64", "Where the features are that structures have for pieces, by name.", pieces);
        GroundTables.one("FEATURE_WORDS", "u64", "How many words a biome's features take.", words);
        ClimateTables.array("BIOME_FEATURES", "u64", "The features of each biome, as `BIOME_NAMES`, a bit each.", has);
        // last, so that no feature before it moves
        List<String> grown = new ArrayList<>();
        for (var g : List.of(net.minecraft.world.level.block.grower.TreeGrower.OAK, net.minecraft.world.level.block.grower.TreeGrower.SPRUCE, net.minecraft.world.level.block.grower.TreeGrower.BIRCH, net.minecraft.world.level.block.grower.TreeGrower.JUNGLE, net.minecraft.world.level.block.grower.TreeGrower.ACACIA, net.minecraft.world.level.block.grower.TreeGrower.CHERRY, net.minecraft.world.level.block.grower.TreeGrower.DARK_OAK, net.minecraft.world.level.block.grower.TreeGrower.MANGROVE, net.minecraft.world.level.block.grower.TreeGrower.AZALEA)) {
            grown.add("" + real((Float) get(g, "secondaryChance")));
            for (String which : List.of("megaTree", "secondaryMegaTree", "tree", "secondaryTree", "flowers", "secondaryFlowers")) {
                @SuppressWarnings("unchecked") var key = (Optional<ResourceKey<ConfiguredFeature<?, ?>>>) get(g, which);
                grown.add("" + (key.isEmpty() ? 0 : feature(all.lookupOrThrow(Registries.CONFIGURED_FEATURE).getOrThrow(key.get()).value())));
            }
        }
        ClimateTables.source = "block/grower/TreeGrower";
        ClimateTables.array("SAPLING_TREES", "u64", "What oak, spruce, birch, jungle, acacia, cherry, dark oak, mangrove and azalea saplings grow into: the place of a chance in `FEATURE_REALS`, then four saplings' tree and its rarer one, one's tree and its rarer one, and both by flowers; 0 for none.", grown);
        List<String> fed = new ArrayList<>(), flowers = new ArrayList<>();
        fed.add("" + placed(all.lookupOrThrow(Registries.PLACED_FEATURE).getOrThrow(net.minecraft.data.worldgen.placement.VegetationPlacements.GRASS_BONEMEAL)));
        for (var key : List.of(net.minecraft.data.worldgen.features.CaveFeatures.MOSS_PATCH_BONEMEAL, net.minecraft.data.worldgen.features.NetherFeatures.CRIMSON_FOREST_VEGETATION_BONEMEAL, net.minecraft.data.worldgen.features.NetherFeatures.WARPED_FOREST_VEGETATION_BONEMEAL, net.minecraft.data.worldgen.features.NetherFeatures.NETHER_SPROUTS_BONEMEAL, net.minecraft.data.worldgen.features.NetherFeatures.TWISTING_VINES_BONEMEAL,
            net.minecraft.data.worldgen.features.TreeFeatures.CRIMSON_FUNGUS_PLANTED, net.minecraft.data.worldgen.features.TreeFeatures.WARPED_FUNGUS_PLANTED, net.minecraft.data.worldgen.features.TreeFeatures.HUGE_BROWN_MUSHROOM, net.minecraft.data.worldgen.features.TreeFeatures.HUGE_RED_MUSHROOM))
            fed.add("" + feature(all.lookupOrThrow(Registries.CONFIGURED_FEATURE).getOrThrow(key).value()));
        for (String b : biomes) {
            Biome v = all.lookupOrThrow(Registries.BIOME).getOrThrow(ResourceKey.create(Registries.BIOME, net.minecraft.resources.ResourceLocation.parse(b))).value();
            var kinds = v.getGenerationSettings().getFlowerFeatures();
            flowers.add("" + (kinds.isEmpty() ? 0 : placed(((net.minecraft.world.level.levelgen.feature.configurations.RandomPatchConfiguration) kinds.get(0).config()).feature())));
        }
        ClimateTables.source = "block/BonemealableBlock";
        ClimateTables.array("BONE_MEAL_FEATURES", "u64", "What bone meal grows: grass on a grass block, then the features of moss, crimson nylium, warped nylium and its sprouts and twisting vines, crimson and warped fungus, and brown and red mushrooms.", fed);
        ClimateTables.array("BIOME_FLOWERS", "u64", "The flower bone meal grows in each biome, as `BIOME_NAMES`; 0 for none.", flowers);
        ClimateTables.source = "core/registries/Registries";
        // Biomes no world's map has, which a flat world can still be given.
        var mapped = new HashSet<Holder<Biome>>(order);
        mapped.addAll(MultiNoiseBiomeSource.createFromPreset(all.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST).getOrThrow(MultiNoiseBiomeSourceParameterLists.NETHER)).possibleBiomes());
        mapped.addAll(TheEndBiomeSource.create(all.lookupOrThrow(Registries.BIOME)).possibleBiomes());
        List<String> unmapped = new ArrayList<>();
        all.lookupOrThrow(Registries.BIOME).listElements().filter(h -> !mapped.contains(h)).forEach(h -> {
            var in = h.value().getGenerationSettings().features();
            for (int n = 0; n < in.size(); n++) for (var f : in.get(n)) for (String w : List.of(h.key().location().getPath(), GenerationStep.Decoration.values()[n].getName(), names.get(f.value()))) unmapped.add('"' + w + '"');
        });
        ClimateTables.array("UNMAPPED_FEATURES", "str", "What grows in the biomes no world's map has: of each its biome, its step and its name.", unmapped);
        GroundTables.low = -64; GroundTables.high = 319;
        named(all, "CONFIGURED", Registries.CONFIGURED_FEATURE, h -> feature(h.value()));
        named(all, "PLACED", Registries.PLACED_FEATURE, FeatureTables::placed);
        ClimateTables.source = "levelgen/placement/PlacedFeature.placeWithContext";
        ClimateTables.array("FEATURES", "i32", "Features, their rules of placement, numbers, tests and blocks (layout: `features.blood`).", pool.stream().map(String::valueOf).toList());
        ClimateTables.array("FEATURE_REALS", "f64", "Their fractions.", reals.stream().map(ClimateTables::real).toList());
        ClimateTables.source = "levelgen/feature/stateproviders/NoiseBasedStateProvider.<init>";
        ClimateTables.array("PICK_OCTAVES", "i32", "The octaves of the noises flowers are picked by.", noises.stream().map(String::valueOf).toList());
        ClimateTables.source = "block/state/BlockBehaviour$BlockStateBase.is";
        if (sets.size() > 192) throw new IllegalStateException("more sets than bits");
        java.math.BigInteger[] mask = new java.math.BigInteger[states.size()]; Arrays.fill(mask, java.math.BigInteger.ZERO);
        int bit = 0;
        for (BitSet b : sets.keySet()) { for (int i = b.nextSetBit(0); i >= 0; i = b.nextSetBit(i + 1)) mask[i] = mask[i].setBit(bit); bit++; }
        List<java.math.BigInteger> kinds = new ArrayList<>();
        var word = java.math.BigInteger.ONE.shiftLeft(64).subtract(java.math.BigInteger.ONE);
        List<String> runs = new ArrayList<>();
        for (int i = 0; i < mask.length; ) {
            int e = i;
            while (e < mask.length && mask[e].equals(mask[i])) e++;
            if (!kinds.contains(mask[i])) kinds.add(mask[i]);
            runs.add("" + (e - i)); runs.add("" + kinds.indexOf(mask[i]));
            i = e;
        }
        GroundTables.one("STATES", "u64", "How many block states there are.", states.size());
        ClimateTables.array("STATE_KINDS", "u64", "The sets of blocks a state can be in, a bit each, three words a kind.", kinds.stream().flatMap(k -> java.util.stream.Stream.of(k.and(word), k.shiftRight(64).and(word), k.shiftRight(128))).map(String::valueOf).toList());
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
