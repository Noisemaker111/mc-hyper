package mchyper.bridge;

import java.nio.file.*;
import java.util.*;
import java.util.function.Predicate;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.nbt.*;
import net.minecraft.resources.ResourceKey;
import net.minecraft.tags.TagKey;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.structure.Structure;
import net.minecraft.world.level.levelgen.structure.pools.*;
import net.minecraft.world.level.levelgen.structure.structures.JigsawStructure;

/**
 * Writes jigsaws_1211.blood for `StructureTables`: the structures put together from pools of pieces, the pools, the pieces, and what
 * their blocks go through.
 */
final class JigsawTables {
    static final List<String> pools = new ArrayList<>(), templates = new ArrayList<>(), features = new ArrayList<>();
    static final List<Integer> wear = new ArrayList<>(List.of(0)), parts = new ArrayList<>(), listed = new ArrayList<>(), aliases = new ArrayList<>(List.of(0));
    static final Map<List<Integer>, Integer> worn = new HashMap<>();
    static final Map<String, Integer> tall = new HashMap<>();

    static Object get(Object o, String f) { return TerrainGraph.get(o, f); }
    static String name(ResourceKey<?> k) { return k.location().getPath(); }
    static int index(List<String> of, String s) { int i = of.indexOf(s); if (i < 0) { i = of.size(); of.add(s); } return i; }

    /** The placed features pieces are, by name; `FeatureTables` writes where each is. */
    static List<String> features(HolderLookup.Provider all) {
        TreeSet<String> s = new TreeSet<>();
        all.lookupOrThrow(Registries.TEMPLATE_POOL).listElements().forEach(h -> {
            for (var p : (List<?>) get(h.value(), "rawTemplates")) { Object e = ((com.mojang.datafixers.util.Pair<?, ?>) p).getFirst(); if (e instanceof FeaturePoolElement) s.add(name(((Holder<?>) get(e, "feature")).unwrapKey().get())); }
        });
        return List.copyOf(s);
    }

    /** The runs of states a test holds for: how many, and the first and last of each. */
    static void runs(List<Integer> l, Predicate<BlockState> p) {
        int at = l.size(), n = 0, from = -1; l.add(0);
        for (int i = 0; i <= Block.BLOCK_STATE_REGISTRY.size(); i++) {
            boolean in = i < Block.BLOCK_STATE_REGISTRY.size() && p.test(Block.BLOCK_STATE_REGISTRY.byId(i));
            if (in && from < 0) from = i;
            if (!in && from >= 0) { l.add(from); l.add(i - 1); n++; from = -1; }
        }
        l.set(at, n);
    }
    @SuppressWarnings("unchecked") static Predicate<BlockState> tag(Object key) {
        Set<Block> b = new HashSet<>();
        try { GroundTables.tag(((TagKey<Block>) key).location().getPath(), b); } catch (Exception e) { throw new RuntimeException(e); }
        return s -> b.contains(s.getBlock());
    }
    /** A test's states; its chance goes to `l` first, as the bits of a float, -1 for one that draws nothing. */
    static void test(List<Integer> l, Object t) {
        String n = t.getClass().getSimpleName(); int chance = -1; Predicate<BlockState> p;
        switch (n) {
            case "AlwaysTrueTest" -> p = s -> true;
            case "BlockMatchTest" -> { Block b = (Block) get(t, "block"); p = s -> s.is(b); }
            case "RandomBlockMatchTest" -> { Block b = (Block) get(t, "block"); p = s -> s.is(b); chance = Float.floatToIntBits((Float) get(t, "probability")); }
            case "BlockStateMatchTest" -> { Object b = get(t, "blockState"); p = s -> s == b; }
            case "RandomBlockStateMatchTest" -> { Object b = get(t, "blockState"); p = s -> s == b; chance = Float.floatToIntBits((Float) get(t, "probability")); }
            case "TagMatchTest" -> p = tag(get(t, "tag"));
            default -> throw new IllegalStateException(n);
        }
        l.add(chance); runs(l, p);
    }
    @SuppressWarnings("unchecked") static void step(List<Integer> l, Object p) {
        switch (p.getClass().getSimpleName()) {
            case "BlockRotProcessor" -> {
                l.add(0); l.add(Float.floatToIntBits((Float) get(p, "integrity")));
                var only = (Optional<HolderSet<Block>>) get(p, "rottableBlocks");
                if (only.isEmpty()) { l.add(0); return; }
                var u = only.get().unwrap(); if (u.left().isPresent()) runs(l, tag(u.left().get())); else { Set<Block> b = new HashSet<>(); for (var h : u.right().get()) b.add(h.value()); runs(l, s -> b.contains(s.getBlock())); }
            }
            case "ProtectedBlockProcessor" -> { l.add(2); runs(l, tag(get(p, "cannotReplace"))); }
            case "CappedProcessor" -> {
                Object n = get(p, "limit"); if (!n.getClass().getSimpleName().equals("ConstantInt")) throw new IllegalStateException("limit " + n);
                l.add(3); l.add((Integer) get(n, "value")); step(l, get(p, "delegate"));
            }
            case "RuleProcessor" -> {
                List<?> rules = (List<?>) get(p, "rules"); l.add(1); l.add(rules.size());
                for (Object r : rules) {
                    Object by = get(r, "posPredicate"); boolean anywhere = by.getClass().getSimpleName().equals("PosAlwaysTrueTest");
                    if (!anywhere && (!by.getClass().getSimpleName().equals("AxisAlignedLinearPosTest") || get(by, "axis") != Direction.Axis.Y)) throw new IllegalStateException("rule by " + by);
                    int at = l.size(); l.add(0);
                    test(l, get(r, "inputPredicate")); test(l, get(r, "locPredicate"));
                    l.add(Block.getId((BlockState) get(r, "outputState")));
                    Object m = get(r, "blockEntityModifier");
                    switch (m.getClass().getSimpleName()) {
                        case "Passthrough" -> l.add(-1);
                        case "AppendLoot" -> l.add(PieceSteps.loot((ResourceKey<net.minecraft.world.level.storage.loot.LootTable>) get(m, "lootTable")));
                        default -> throw new IllegalStateException(m.toString());
                    }
                    if (!anywhere) for (String f : new String[]{"minChance", "maxChance", "minDist", "maxDist"}) l.add(get(by, f) instanceof Float x ? Float.floatToIntBits(x) : (Integer) get(by, f));
                    l.set(at, l.size() - at);
                }
            }
            default -> throw new IllegalStateException(p.toString());
        }
    }
    static int wear(Object holder) {
        List<?> of = ((net.minecraft.world.level.levelgen.structure.templatesystem.StructureProcessorList) ((Holder<?>) holder).value()).list();
        List<Integer> l = new ArrayList<>(); l.add(of.size());
        for (Object p : of) { List<Integer> one = new ArrayList<>(); step(one, p); l.add(one.size() + 1); l.addAll(one); }
        Integer at = worn.get(l); if (at == null) { at = wear.size(); wear.addAll(l); worn.put(l, at); }
        return at;
    }
    static String place(Object e) { return ((com.mojang.datafixers.util.Either<net.minecraft.resources.ResourceLocation, ?>) get(e, "template")).left().get().getPath(); }

    /** A piece: what it is, 1 if it keeps its shape on a slope, and three numbers. */
    static int part(StructurePoolElement e) {
        int rigid = e.getProjection() == StructureTemplatePool.Projection.RIGID ? 1 : 0; List<Integer> l;
        if (e instanceof EmptyPoolElement) l = List.of(0, 0, 0, 0, 0);
        else if (e instanceof FeaturePoolElement) l = List.of(4, rigid, features.indexOf(name(((Holder<?>) get(e, "feature")).unwrapKey().get())), 0, 0);
        else if (e instanceof ListPoolElement) {
            List<Integer> in = new ArrayList<>(); for (Object c : (List<?>) get(e, "elements")) in.add(part((StructurePoolElement) c));
            l = List.of(3, rigid, listed.size(), in.size(), 0); listed.addAll(in);
        } else {
            var own = (Optional<?>) get(e, "overrideLiquidSettings");
            l = List.of(e instanceof LegacySinglePoolElement ? 2 : 1, rigid, index(templates, place(e)), wear(get(e, "processors")), own.isEmpty() ? -1 : ((Enum<?>) own.get()).ordinal());
        }
        for (int i = 0; i < parts.size(); i += 5) if (parts.subList(i, i + 5).equals(l)) return i / 5;
        parts.addAll(l); return parts.size() / 5 - 1;
    }
    static int tall(StructurePoolElement e) {
        if (e instanceof EmptyPoolElement) return 0;
        if (e instanceof FeaturePoolElement) return 1;
        if (e instanceof ListPoolElement) { int n = 0; for (Object c : (List<?>) get(e, "elements")) n = Math.max(n, tall((StructurePoolElement) c)); return n; }
        return tall.computeIfAbsent(place(e), JigsawTables::read);
    }
    /** Reads a template for its height, and notes the loot it names. */
    static int read(String t) {
        try (var in = Block.class.getResourceAsStream("/data/minecraft/structure/" + t + ".nbt")) {
            if (in == null) { System.out.println("no template " + t); return 0; }
            CompoundTag c = NbtIo.readCompressed(in, NbtAccounter.unlimitedHeap()); loot(c);
            return c.getList("size", 3).getInt(1);
        } catch (Exception e) { throw new RuntimeException(t, e); }
    }
    static void loot(Tag t) {
        if (t instanceof ListTag l) for (Tag x : l) loot(x);
        if (t instanceof CompoundTag c) for (String k : c.getAllKeys()) {
            if (k.equals("LootTable") && !c.getString(k).isEmpty()) PieceSteps.loot(ResourceKey.create(Registries.LOOT_TABLE, net.minecraft.resources.ResourceLocation.parse(c.getString(k)))); else loot(c.get(k));
        }
    }

    /** Other names of pools, drawn anew for each structure: 0 one pool, 1 one of some by weight, 2 one group of such by weight. */
    static void alias(List<Integer> l, Object a) {
        switch (a.getClass().getSimpleName()) {
            case "Direct" -> { l.add(0); l.add(pool(get(a, "alias"))); l.add(pool(get(a, "target"))); }
            case "Random" -> {
                List<?> w = ((net.minecraft.util.random.WeightedRandomList<?>) get(a, "targets")).unwrap(); l.add(1); l.add(pool(get(a, "alias"))); l.add(w.size());
                for (Object o : w) { var e = (net.minecraft.util.random.WeightedEntry.Wrapper<?>) o; l.add(e.weight().asInt()); l.add(pool(e.data())); }
            }
            case "RandomGroup" -> {
                List<?> w = ((net.minecraft.util.random.WeightedRandomList<?>) get(a, "groups")).unwrap(); l.add(2); l.add(w.size());
                for (Object o : w) {
                    var e = (net.minecraft.util.random.WeightedEntry.Wrapper<?>) o; List<Integer> in = new ArrayList<>(); List<?> of = (List<?>) e.data();
                    for (Object b : of) alias(in, b);
                    l.add(e.weight().asInt()); l.add(of.size()); l.add(in.size()); l.addAll(in);
                }
            }
            default -> throw new IllegalStateException(a.toString());
        }
    }
    static int pool(Object key) { return index(pools, name((ResourceKey<?>) key)); }

    static List<String> said(List<Integer> l) { return l.stream().map(String::valueOf).toList(); }
    static List<String> quoted(List<String> l) { return l.stream().map(s -> '"' + s + '"').toList(); }

    static void write(Path to, HolderLookup.Provider all, List<String> names, Map<String, Structure> byFile) throws Exception {
        int mark = ClimateTables.out.length(); features.addAll(features(all));
        TreeMap<String, StructureTemplatePool> known = new TreeMap<>();
        all.lookupOrThrow(Registries.TEMPLATE_POOL).listElements().forEach(h -> known.put(name(h.key()), h.value()));
        pools.addAll(known.keySet());
        List<Integer> rows = new ArrayList<>(), entries = new ArrayList<>(), built = new ArrayList<>(); List<String> anchors = new ArrayList<>();
        for (int i = 0; i < names.size(); i++) {
            String n = names.get(i).replace("\"", "");
            if (!(byFile.get(n + ".json") instanceof JigsawStructure s)) continue;
            Object h = get(s, "startHeight"); int lo, hi;
            switch (h.getClass().getSimpleName()) {
                case "ConstantHeight" -> lo = hi = GroundTables.y(get(h, "value"));
                case "UniformHeight" -> { lo = GroundTables.y(get(h, "minInclusive")); hi = GroundTables.y(get(h, "maxInclusive")); }
                default -> throw new IllegalStateException(h.toString());
            }
            var map = (Optional<?>) get(s, "projectStartToHeightmap"); if (map.isPresent() && !map.get().toString().equals("WORLD_SURFACE_WG")) throw new IllegalStateException(n + map);
            List<?> other = (List<?>) get(s, "poolAliases"); int at = 0;
            if (!other.isEmpty()) { List<Integer> l = new ArrayList<>(); for (Object a : other) alias(l, a); at = aliases.size(); aliases.add(other.size()); aliases.addAll(l); }
            var pad = (DimensionPadding) get(s, "dimensionPadding"); var anchor = (Optional<?>) get(s, "startJigsawName");
            anchors.add(anchor.isEmpty() ? "" : anchor.get().toString());
            built.addAll(List.of(i, pool(((Holder<?>) get(s, "startPool")).unwrapKey().get()), (Integer) get(s, "maxDepth"), lo, hi, (Boolean) get(s, "useExpansionHack") ? 1 : 0, map.isPresent() ? 1 : 0,
                (Integer) get(s, "maxDistanceFromCenter"), pad.bottom(), pad.top(), ((Enum<?>) get(s, "liquidSettings")).ordinal(), at));
        }
        for (String n : pools) {
            StructureTemplatePool p = known.get(n);
            if (p == null) { rows.addAll(List.of(-1, entries.size() / 2, 0, 0)); continue; }
            int from = entries.size() / 2, count = 0, most = 0;
            for (Object o : (List<?>) get(p, "rawTemplates")) { var e = (com.mojang.datafixers.util.Pair<?, ?>) o; StructurePoolElement q = (StructurePoolElement) e.getFirst(); entries.add(part(q)); entries.add((Integer) e.getSecond()); count++; most = Math.max(most, tall(q)); }
            rows.addAll(List.of(pools.indexOf(name(p.getFallback().unwrapKey().get())), from, count, most));
        }
        // Every list of steps by its name, those of pools first in `wear`.
        TreeMap<String, Integer> lists = new TreeMap<>();
        all.lookupOrThrow(Registries.PROCESSOR_LIST).listElements().forEach(h -> lists.put(name(h.key()), wear(h)));
        List<String> faces = new ArrayList<>();
        for (BlockState s : Blocks.JIGSAW.getStateDefinition().getPossibleStates()) { faces.add("" + JigsawBlock.getFrontFacing(s).get3DDataValue()); faces.add("" + JigsawBlock.getTopFacing(s).get3DDataValue()); }

        ClimateTables.out.append("/// @generated by oracle/StructureTables.java from the 1.21.1 bytecode. Do not edit.\n///\n/// @derived net/minecraft/data/worldgen/Pools.bootstrap\nnamespace overworld\n\n");
        ClimateTables.source = "levelgen/structure/structures/JigsawStructure";
        ClimateTables.array("JIGSAWS", "i32", "The structures put together from pools, twelve numbers each: which it is, its first pool, how many pieces deep, its lowest and highest start, 1 if pieces keep room for what goes in them, 1 if it starts from the surface, how far it reaches, what it keeps clear of the bottom and top of the world, 1 if its blocks take in water, and its other names of pools in `ALIASES`.", said(built));
        ClimateTables.array("JIGSAW_ANCHORS", "str", "The jigsaw block each starts at, if it has one.", quoted(anchors));
        ClimateTables.source = "levelgen/structure/pools/alias/PoolAliasBinding";
        ClimateTables.array("ALIASES", "i32", "Other names of pools: how many, then of each its kind (0 one pool, 1 one of some, 2 one group), and its own.", said(aliases));
        ClimateTables.source = "levelgen/structure/pools/StructureTemplatePool";
        ClimateTables.array("POOL_NAMES", "str", "The pools, and names that only stand for one.", quoted(pools));
        ClimateTables.array("POOLS", "i32", "Of each pool: the one to fall back on or -1 for a name alone, its first entry, how many, and its tallest piece.", said(rows));
        ClimateTables.array("POOL_ENTRIES", "i32", "The pieces of the pools, each with its weight.", said(entries));
        ClimateTables.source = "levelgen/structure/pools/StructurePoolElement";
        ClimateTables.array("PARTS", "i32", "Pieces, five numbers each: 0 nothing, 1 a template, 2 one whose air is left out, 3 several at one place, 4 a feature; 1 if it does not follow the ground; then a template's place in `PART_TEMPLATES`, its wear in `WEAR`, and 1 if it takes in water, 0 if not, -1 as its structure says; or the first and count of several in `PART_LISTS`; or a feature.", said(parts));
        ClimateTables.array("PART_LISTS", "i32", "The pieces that go at one place.", said(listed));
        ClimateTables.array("PART_FEATURES", "str", "The placed features that are pieces.", quoted(features));
        ClimateTables.array("PART_TEMPLATES", "str", "The templates of the pieces.", quoted(templates));
        ClimateTables.source = "levelgen/structure/templatesystem/StructureProcessorList";
        ClimateTables.array("WEAR", "i32", "What the blocks of pieces go through: how many steps, and each after its length. 0 rots: what stays, as the bits of a float, and the states it is for. 1 changes by rules: how many, and each after its length: a chance and the states it is for, a chance and those it is put on, what it becomes, its loot or -1, and for one that hangs on the height over the structure's foot its least and most chance and the heights of those. 2 keeps states that are there. 3 does the step after it for so many blocks. States are a count of runs and the ends of each; a chance is the bits of a float, -1 for none drawn.", said(wear));
        ClimateTables.array("WEAR_NAMES", "str", "What those lists of steps are called.", quoted(List.copyOf(lists.keySet())));
        ClimateTables.array("WEAR_AT", "u64", "Where each of `WEAR_NAMES` is in `WEAR`.", said(List.copyOf(lists.values())));
        ClimateTables.source = "block/JigsawBlock";
        ClimateTables.array("JIGSAW_FACES", "u8", "The way each state of a jigsaw block faces, and the way its top is.", faces);
        Files.writeString(to, ClimateTables.out.substring(mark).stripTrailing() + "\n");
        ClimateTables.out.setLength(mark);
        System.out.println(pools.size() + " pools, " + parts.size() / 5 + " pieces, " + templates.size() + " templates, " + wear.size() + " of wear, " + features);
    }
}
