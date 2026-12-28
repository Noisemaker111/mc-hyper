// The surface of new land (SurfaceSystem.buildSurface): grass, sand, deepslate, bedrock. The game walks its rule tree for every block of stone. Here the tree is made flat once a
// biome, and Blood walks a whole chunk with it (blood-dropin/surface.blood), answering for runs of blocks at a time. A rule or question that is not the game's own is asked of the mod
// for each block it asks for, in the same order; pillars of the badlands, icebergs and whatever mods put beside a column's start stay the game's code.
package net.minecraft.world.level.levelgen;

import java.lang.invoke.*;
import java.nio.*;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import mchyper.bridge.*;
import net.minecraft.core.*;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.level.WorldGenRegion;
import net.minecraft.util.BitStorage;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.placement.CaveSurface;

public final class HyperSurface implements BlockColumn {
    private static final int ABOVE = 0, BELOW = 1, WATER = 2, HEIGHT = 3, GRADIENT = 4, NOISE = 5, HOLE = 6, STEEP = 7, PRELIM = 8, ASK = 9, ASK_RULE = 10, BAND = 11, NODE = 8, NOTHING = -1, DEPTH = 0, SECONDARY = 1;
    private static final int DONE = 1, HEAD = 2, TAIL = 3, ASKED = 4, PLACE = 5, CELLS = 4096;
    private static final String IN = "net/minecraft/world/level/levelgen/SurfaceRules$";

    /** Leaves the chunk to the game. */
    private static final class Unlike extends RuntimeException { Unlike(String why) { super(why, null, false, false); } }

    // ------------------------------------------------------------------ a world's rules

    /** A world's questions as Blood reads them; never changed once made. */
    private static final class Tables { ByteBuffer code, k, seeds, noise, tab, perm, bands; int noises; }

    private static final class World {
        final SurfaceSystem system;
        final SurfaceRules.RuleSource source;
        final RandomState random;
        final int minGen, depth;
        final Registry<Biome> all;
        final ConcurrentHashMap<Holder<Biome>, Integer> roots = new ConcurrentHashMap<>();
        volatile Tables tables;
        volatile BlockState[] states = new BlockState[0];
        /** What a block adds to its section's three counts, three a state. */
        volatile int[] counts = new int[0];
        /** Rules and questions only the game or a mod can answer. */
        volatile Object[] asks = new Object[0];
        int depthRandom;
        /** Whether anything asks how high the land was before caves and rivers. */
        volatile boolean low;
        /** Why every chunk of it is the game's. */
        String no;

        private final Map<List<Integer>, Integer> nodes = new HashMap<>();
        private final IdentityHashMap<BlockState, Integer> ids = new IdentityHashMap<>();
        private final IdentityHashMap<Object, Integer> noiseOf = new IdentityHashMap<>(), randomOf = new IdentityHashMap<>(), askOf = new IdentityHashMap<>();
        private final List<Integer> code = new ArrayList<>(), noise = new ArrayList<>();
        private final List<Double> k = new ArrayList<>(), tab = new ArrayList<>();
        private final List<Long> seeds = new ArrayList<>();
        private final java.io.ByteArrayOutputStream perm = new java.io.ByteArrayOutputStream();
        private int[] bands;
        private final WorldGenerationContext at;
        private Holder<Biome> biome;
        private final LevelChunkSection scales;

        World(SurfaceSystem system, SurfaceRules.RuleSource source, RandomState random, WorldGenerationContext at, Registry<Biome> all) {
            this.system = system; this.source = source; this.random = random; this.at = at; this.all = all;
            minGen = at.getMinGenY();
            depth = at.getGenDepth();
            scales = new LevelChunkSection(all);
            state(system.defaultBlock);
            noise(system.surfaceNoise);
            noise(system.surfaceSecondaryNoise);
            depthRandom = random(system.noiseRandom);
            if (special(system.defaultBlock)) no = "its stone is no plain block";
            else if (depthRandom < 0) no = "its random is of another kind";
            if (no != null) mchyper.agent.Log.info(Surfaces.PART.id() + ": a world is left to the game: " + no);
        }

        static boolean special(BlockState s) { return s.isAir() || !s.getFluidState().isEmpty() || !s.blocksMotion(); }

        private int state(BlockState s) {
            Integer had = ids.get(s);
            if (had != null) return had;
            int n = ids.size();
            if (n > 65000) throw new Unlike("too many blocks");
            // counted by the game itself, in a section with nothing else in it
            int a = scales.nonEmptyBlockCount, b = scales.tickingBlockCount, c = scales.tickingFluidCount;
            BlockState was = scales.setBlockState(0, 0, 0, s);
            int[] of = Arrays.copyOf(counts, n * 3 + 3);
            of[n * 3] = scales.nonEmptyBlockCount - a;
            of[n * 3 + 1] = scales.tickingBlockCount - b;
            of[n * 3 + 2] = scales.tickingFluidCount - c;
            scales.setBlockState(0, 0, 0, was);
            BlockState[] more = Arrays.copyOf(states, n + 1);
            more[n] = s;
            counts = of;
            states = more;
            ids.put(s, n);
            return n;
        }

        /** Where the walk ends with this block. */
        int end(BlockState s) { return -2 - (state(s) << 1 | (special(s) ? 1 : 0)); }

        synchronized int answered(BlockState s) { return s == null ? NOTHING : end(s); }

        private int noise(Object n) {
            Integer had = noiseOf.get(n);
            if (had != null) return had;
            for (int v : Surfaces.noise(n, tab, perm, k)) noise.add(v);
            noiseOf.put(n, noiseOf.size());
            return noiseOf.size() - 1;
        }

        /** -1 for a kind Blood does not draw. */
        private int random(Object f) {
            Integer had = randomOf.get(f);
            if (had != null) return had;
            long[] s = Surfaces.random(f);
            if (s == null) return -1;
            for (long v : s) seeds.add(v);
            randomOf.put(f, seeds.size() / 3 - 1);
            return seeds.size() / 3 - 1;
        }

        private int ask(Object o) {
            Integer had = askOf.get(o);
            if (had != null) return had;
            Object[] more = Arrays.copyOf(asks, asks.length + 1);
            more[asks.length] = o;
            asks = more;
            askOf.put(o, more.length - 1);
            return more.length - 1;
        }

        private int node(int what, int yes, int no, int... n) {
            Integer[] all = new Integer[NODE];
            all[0] = what; all[1] = yes; all[2] = no;
            for (int i = 3; i < NODE; i++) all[i] = i - 3 < n.length ? n[i - 3] : 0;
            List<Integer> key = Arrays.asList(all);
            Integer had = nodes.get(key);
            if (had != null) return had;
            nodes.put(key, nodes.size());
            code.addAll(key);
            return nodes.size() - 1;
        }

        private static boolean own(String... names) { for (String n : names) if (!Surfaces.own(HyperSurface.class.getClassLoader(), IN, n)) return false; return true; }

        /** Where to start asking for this rule, going on at `next` when it has no answer. */
        @SuppressWarnings("unchecked") private int rule(Object r, int next) {
            if (r instanceof SurfaceRules.SequenceRuleSource && own("SequenceRuleSource SequenceRule")) return rules(((SurfaceRules.SequenceRuleSource) r).sequence(), next);
            if (r instanceof SurfaceRules.TestRuleSource && own("TestRuleSource TestRule")) {
                SurfaceRules.TestRuleSource t = (SurfaceRules.TestRuleSource) r;
                return question(t.ifTrue(), rule(t.thenRun(), next), next);
            }
            if (r instanceof SurfaceRules.BlockRuleSource && own("BlockRuleSource StateRule")) return end(((SurfaceRules.BlockRuleSource) r).resultState());
            if (r == SurfaceRules.Bandlands.INSTANCE && own("Bandlands")) {
                if (bands == null) {
                    bands = new int[system.clayBands.length];
                    for (int i = 0; i < bands.length; i++) bands[i] = end(system.clayBands[i]);
                }
                return node(BAND, next, next, noise(system.clayBandsOffsetNoise));
            }
            String shape = Surfaces.shape(r.getClass());
            if (shape.equals("hands on to its one rule")) return rule(Surfaces.part(r, SurfaceRules.RuleSource.class), next);
            if (shape.equals("tries its rules in order")) return rules((List<SurfaceRules.RuleSource>) Surfaces.part(r, List.class), next);
            if (shape.equals("picks a rule by the biome's namespace, then its base")) {
                ResourceKey<Biome> k = biome.unwrapKey().orElse(null);
                Object mine = k == null ? null : ((Map<String, Object>) Surfaces.part(r, Map.class)).get(k.location().getNamespace());
                int base = rule(Surfaces.part(r, SurfaceRules.RuleSource.class), next);
                return mine == null ? base : rule(mine, base);
            }
            return node(ASK_RULE, next, next, ask(r));
        }

        private int rules(List<SurfaceRules.RuleSource> all, int next) {
            for (int i = all.size() - 1; i >= 0; i--) next = rule(all.get(i), next);
            return next;
        }

        private int question(Object c, int yes, int no) {
            if (c instanceof SurfaceRules.NotConditionSource && own("NotConditionSource NotCondition")) return question(((SurfaceRules.NotConditionSource) c).target(), no, yes);
            if (c instanceof SurfaceRules.BiomeConditionSource && own("BiomeConditionSource BiomeConditionSource$1BiomeCondition LazyCondition LazyYCondition")) {
                ResourceKey<Biome> k = biome.unwrapKey().orElse(null);
                return k != null && ((SurfaceRules.BiomeConditionSource) c).biomeNameTest.test(k) ? yes : no;
            }
            if (c instanceof SurfaceRules.StoneDepthCheck && own("StoneDepthCheck StoneDepthCheck$1StoneDepthCondition LazyCondition LazyYCondition")) {
                SurfaceRules.StoneDepthCheck s = (SurfaceRules.StoneDepthCheck) c;
                return test(s.surfaceType() == CaveSurface.CEILING ? BELOW : ABOVE, yes, no, 1 + s.offset(), s.addSurfaceDepth() ? 1 : 0, s.secondaryDepthRange());
            }
            if (c instanceof SurfaceRules.WaterConditionSource && own("WaterConditionSource WaterConditionSource$1WaterCondition LazyCondition LazyYCondition")) {
                SurfaceRules.WaterConditionSource w = (SurfaceRules.WaterConditionSource) c;
                return test(WATER, yes, no, w.offset(), w.surfaceDepthMultiplier(), w.addStoneDepth() ? 1 : 0);
            }
            if (c instanceof SurfaceRules.YConditionSource && own("YConditionSource YConditionSource$1YCondition LazyCondition LazyYCondition")) {
                SurfaceRules.YConditionSource y = (SurfaceRules.YConditionSource) c;
                return test(HEIGHT, yes, no, y.anchor().resolveY(at), y.surfaceDepthMultiplier(), y.addStoneDepth() ? 1 : 0);
            }
            if (c instanceof SurfaceRules.VerticalGradientConditionSource && own("VerticalGradientConditionSource VerticalGradientConditionSource$1VerticalGradientCondition LazyCondition LazyYCondition")) {
                SurfaceRules.VerticalGradientConditionSource g = (SurfaceRules.VerticalGradientConditionSource) c;
                int r = random(random.getOrCreateRandomFactory(g.randomName()));
                if (r >= 0) return test(GRADIENT, yes, no, g.trueAtAndBelow().resolveY(at), g.falseAtAndAbove().resolveY(at), r);
            }
            if (c instanceof SurfaceRules.NoiseThresholdConditionSource && own("NoiseThresholdConditionSource NoiseThresholdConditionSource$1NoiseThresholdCondition LazyCondition LazyXZCondition")) {
                SurfaceRules.NoiseThresholdConditionSource n = (SurfaceRules.NoiseThresholdConditionSource) c;
                if (yes == no) return yes;
                int least = 0;
                while (least + 1 < k.size() && !(k.get(least) == n.minThreshold() && k.get(least + 1) == n.maxThreshold())) least++;
                if (least + 1 >= k.size()) { least = k.size(); k.add(n.minThreshold()); k.add(n.maxThreshold()); }
                return node(NOISE, yes, no, noise(random.getOrCreateNoise(n.noise())), least);
            }
            if (c == SurfaceRules.Hole.INSTANCE && own("Hole Context$HoleCondition LazyCondition LazyXZCondition")) return test(HOLE, yes, no);
            if (c == SurfaceRules.Steep.INSTANCE && own("Steep Context$SteepMaterialCondition LazyCondition LazyXZCondition")) return test(STEEP, yes, no);
            if (c == SurfaceRules.AbovePreliminarySurface.INSTANCE && own("AbovePreliminarySurface Context$AbovePreliminarySurfaceCondition")) { low = true; return test(PRELIM, yes, no); }
            return node(ASK, yes, no, ask(c)); // the temperature too, which the game keeps by place
        }

        private int test(int what, int yes, int no, int... n) { return yes == no ? yes : node(what, yes, no, n); }

        int root(Holder<Biome> b) {
            Integer had = roots.get(b);
            return had != null ? had : learn(b);
        }

        private synchronized int learn(Holder<Biome> b) {
            Integer had = roots.get(b);
            if (had != null) return had;
            biome = b;
            int r = rule(source, NOTHING);
            Tables t = new Tables();
            t.code = ints(code, NODE);
            t.noise = ints(noise, 1);
            t.k = Moves.room(k.size() * 8);
            for (int i = 0; i < k.size(); i++) t.k.putDouble(i * 8, k.get(i));
            t.tab = Moves.room(tab.size() * 8);
            for (int i = 0; i < tab.size(); i++) t.tab.putDouble(i * 8, tab.get(i));
            t.seeds = Moves.room(seeds.size() * 8);
            for (int i = 0; i < seeds.size(); i++) t.seeds.putLong(i * 8, seeds.get(i));
            t.perm = Moves.room(perm.size());
            t.perm.put(perm.toByteArray());
            t.bands = Moves.room(Math.max(1, bands == null ? 0 : bands.length) * 4);
            if (bands != null) t.bands.asIntBuffer().put(bands);
            t.noises = noise.size() / 5;
            tables = t;
            roots.put(b, r);
            return r;
        }

        private static ByteBuffer ints(List<Integer> l, int least) {
            ByteBuffer b = Moves.room(Math.max(least, l.size()) * 4);
            for (int i = 0; i < l.size(); i++) b.putInt(i * 4, l.get(i));
            return b;
        }
    }

    private static final Map<SurfaceSystem, List<World>> WORLDS = Collections.synchronizedMap(new WeakHashMap<>());

    private static World world(SurfaceSystem system, SurfaceRules.RuleSource source, RandomState random, WorldGenerationContext at, Registry<Biome> all) {
        List<World> l = WORLDS.computeIfAbsent(system, s -> new java.util.concurrent.CopyOnWriteArrayList<>());
        for (World w : l) if (w.source == source && w.random == random && w.minGen == at.getMinGenY() && w.depth == at.getGenDepth() && w.all == all) return w;
        synchronized (l) {
            if (l.size() > 16) l.clear(); // a world whose rules are made anew for each chunk would never end
            World w = new World(system, source, random, at, all);
            l.add(w);
            return w;
        }
    }

    // ------------------------------------------------------------------ one thread's room

    private static final ThreadLocal<HyperSurface> MINE = ThreadLocal.withInitial(HyperSurface::new);
    private static final byte[] ZERO = new byte[1 << 14];

    private final ByteBuffer sB = Moves.room(32 * 8), heightsB = Moves.room(256 * 4), bioB = Moves.room(256 * 8), rawB = Moves.room(CELLS * 8), ofB = Moves.room(CELLS);
    private final LongBuffer s = sB.asLongBuffer(), raw = rawB.asLongBuffer();
    private final IntBuffer heights = heightsB.asIntBuffer(), bio = bioB.asIntBuffer();
    private ByteBuffer kinds, runs, count, grid, cubes, moved, corners, known, facts, ids = Moves.room(4), placed = Moves.room(4);
    private int sections, cells, noises, blocks;
    private final byte[] row = new byte[CELLS];
    @SuppressWarnings("unchecked") private final Holder<Biome>[] biomes = new Holder[256];
    private int many;
    private final BlockPos.MutableBlockPos pos = new BlockPos.MutableBlockPos(), top = new BlockPos.MutableBlockPos();

    // the chunk at hand
    private ChunkAccess chunk;
    private LevelChunkSection[] parts;
    private World world;
    private SurfaceRules.Context context;
    private Object[] asked;
    private int x0, z0, floor, column, askedAt, askedY;
    private boolean wrote, changed;

    private void room(int parts, int high, int kindsOfNoise) {
        if (parts != sections) {
            sections = parts;
            kinds = Moves.room(parts * CELLS);
            runs = Moves.room(parts * CELLS * 4);
            count = Moves.room(parts * 4);
        }
        if (high != cells) {
            cells = high;
            grid = Moves.room(36 * high);
            cubes = Moves.room(36 * high);
            moved = Moves.room(36 * high);
            corners = Moves.room(36 * high * 24);
        }
        if (kindsOfNoise > noises) {
            noises = kindsOfNoise;
            known = Moves.room(noises * 16);
            facts = Moves.room(noises * 2048);
        }
        zero(count);
        zero(cubes);
        zero(moved);
        zero(known);
    }

    private static void zero(ByteBuffer b) {
        b.clear();
        while (b.remaining() > 0) b.put(ZERO, 0, Math.min(b.remaining(), ZERO.length));
    }

    // ------------------------------------------------------------------ a chunk

    /** Whether the chunk's surface is done; false leaves all of it to the game. */
    public static boolean build(SurfaceSystem system, RandomState random, BiomeManager biomes, Registry<Biome> all, boolean legacy, WorldGenerationContext at, ChunkAccess chunk, NoiseChunk noise, SurfaceRules.RuleSource source) {
        if (!Surfaces.PART.on()) return false;
        HyperSurface my = MINE.get();
        if (my.chunk != null) return false;
        try {
            if (chunk.getClass() != ProtoChunk.class || biomes.getClass() != BiomeManager.class || chunk.getHeightAccessorForGeneration() != chunk) { Surfaces.PART.fallback(); return false; }
            World w = world(system, source, random, at, all);
            if (w.no != null) { Surfaces.PART.fallback(); return false; }
            if (!Surfaces.PART.sample()) return my.run(w, system, random, biomes, all, legacy, at, chunk, noise, source);
            return my.compare(w, system, random, biomes, all, legacy, at, chunk, noise, source);
        } catch (Unlike e) {
            Surfaces.PART.fallback();
            if (SAID.add(e.getMessage())) mchyper.agent.Log.info(Surfaces.PART.id() + ": left to the game: " + e.getMessage());
            return false;
        } finally {
            my.chunk = null;
            my.parts = null;
            my.context = null;
            my.asked = null;
            Arrays.fill(my.biomes, 0, my.many, null);
        }
    }

    private static final Set<String> SAID = ConcurrentHashMap.newKeySet();

    /** Both ways, ours on a copy of the sections; the game's stands. */
    private boolean compare(World w, SurfaceSystem system, RandomState random, BiomeManager biomes, Registry<Biome> all, boolean legacy, WorldGenerationContext at, ChunkAccess chunk, NoiseChunk noise, SurfaceRules.RuleSource source) {
        LevelChunkSection[] in = chunk.getSections(), theirs = in.clone(), ours = new LevelChunkSection[in.length];
        for (int i = 0; i < in.length; i++) {
            ours[i] = new LevelChunkSection(copy(in[i].getStates()), in[i].getBiomes());
            ours[i].nonEmptyBlockCount = in[i].nonEmptyBlockCount;
            ours[i].tickingBlockCount = in[i].tickingBlockCount;
            ours[i].tickingFluidCount = in[i].tickingFluidCount;
        }
        List<long[]> before = heights(chunk), after;
        it.unimi.dsi.fastutil.shorts.ShortList[] marks = chunk.getPostProcessing();
        List<List<Short>> marked = marks(marks), marksAfter;
        System.arraycopy(ours, 0, in, 0, in.length);
        boolean did;
        try {
            did = run(w, system, random, biomes, all, legacy, at, chunk, noise, source);
        } finally {
            System.arraycopy(theirs, 0, in, 0, in.length);
            after = heights(chunk);
            marksAfter = marks(marks);
            int n = 0;
            for (Map.Entry<Heightmap.Types, Heightmap> e : chunk.getHeightmaps()) { long[] now = e.getValue().getRawData(); if (n < before.size()) System.arraycopy(before.get(n++), 0, now, 0, now.length); }
            for (int i = 0; i < marks.length; i++) if (marks[i] != null) while (marks[i].size() > marked.get(i).size()) marks[i].remove(marks[i].size() - 1);
        }
        if (!did) return false;
        system.mchyper$buildSurface(random, biomes, all, legacy, at, chunk, noise, source);
        Surfaces.PART.verified();
        String why = null;
        for (int i = 0; i < in.length && why == null; i++) why = differ(in[i], ours[i], (chunk.getMinBuildHeight() >> 4) + i);
        List<long[]> now = heights(chunk);
        for (int i = 0; i < now.size() && why == null; i++) if (i >= after.size() || !Arrays.equals(now.get(i), after.get(i))) why = "heights";
        if (why == null && !marks(marks).equals(marksAfter)) why = "fluids to update";
        if (why != null) Surfaces.PART.mismatch("chunk " + chunk.getPos().x + " " + chunk.getPos().z + ": " + why);
        return true;
    }

    /** The same blocks under the same numbers. The game's own copy grows the container it was made from. */
    private static PalettedContainer<BlockState> copy(PalettedContainer<BlockState> of) {
        PalettedContainer<BlockState> to = of.recreate();
        BitStorage from = of.mchyper$bits();
        int bits = from.getBits();
        if (bits == 0) return to;
        Palette<BlockState> list = of.mchyper$list();
        to.onResize(bits, list.valueFor(0));
        for (int i = 1; bits <= 8 && i < list.getSize(); i++) to.mchyper$list().idFor(list.valueFor(i));
        long[] words = from.getRaw();
        System.arraycopy(words, 0, to.mchyper$bits().getRaw(), 0, words.length);
        return to;
    }

    private static List<long[]> heights(ChunkAccess c) {
        List<long[]> l = new ArrayList<>();
        for (Map.Entry<Heightmap.Types, Heightmap> e : c.getHeightmaps()) l.add(e.getValue().getRawData().clone());
        return l;
    }

    private static List<List<Short>> marks(it.unimi.dsi.fastutil.shorts.ShortList[] of) {
        List<List<Short>> l = new ArrayList<>();
        for (List<Short> m : of) l.add(m == null ? new ArrayList<>() : new ArrayList<>(m));
        return l;
    }

    private static String differ(LevelChunkSection game, LevelChunkSection ours, int at) {
        for (int y = 0; y < 16; y++) for (int z = 0; z < 16; z++) for (int x = 0; x < 16; x++) if (game.getBlockState(x, y, z) != ours.getBlockState(x, y, z))
            return "block " + x + " " + (at * 16 + y) + " " + z + ": game " + game.getBlockState(x, y, z) + ", Blood " + ours.getBlockState(x, y, z);
        if (game.nonEmptyBlockCount != ours.nonEmptyBlockCount || game.tickingBlockCount != ours.tickingBlockCount || game.tickingFluidCount != ours.tickingFluidCount) return "counts of section " + at;
        if (!Arrays.equals(game.getStates().mchyper$bits().getRaw(), ours.getStates().mchyper$bits().getRaw())) return "numbers of section " + at;
        Palette<BlockState> a = game.getStates().mchyper$list(), b = ours.getStates().mchyper$list();
        if (a.getSize() != b.getSize()) return "list of section " + at;
        for (int i = 0; i < Math.min(a.getSize(), CELLS); i++) if (a.valueFor(i) != b.valueFor(i)) return "order of section " + at;
        return null;
    }

    private boolean run(World w, SurfaceSystem system, RandomState random, BiomeManager manager, Registry<Biome> all, boolean legacy, WorldGenerationContext at, ChunkAccess chunk, NoiseChunk noise, SurfaceRules.RuleSource source) {
        parts = chunk.getSections();
        floor = chunk.getMinBuildHeight();
        int ns = parts.length;
        x0 = chunk.getPos().x << 4;
        z0 = chunk.getPos().z << 4;
        if (legacy && (floor > 0 || floor + ns * 16 <= 0)) return false;
        this.chunk = chunk;
        world = w;
        wrote = false;
        column = -1;
        askedAt = -1;
        int high = ns * 4 + 2;
        room(ns, high, Math.max(1, w.tables == null ? 0 : w.tables.noises));
        biomes(manager.noiseBiomeSource, ns, high);
        boolean beside = Surfaces.beside;
        int only = 0;
        for (int i = 0; i < many; i++) {
            Holder<Biome> b = biomes[i];
            int r = w.root(b);
            bio.put(i * 2, r);
            bio.put(i * 2 + 1, (beside || b.is(Biomes.ERODED_BADLANDS) ? 1 : 0) | (b.is(Biomes.FROZEN_OCEAN) || b.is(Biomes.DEEP_FROZEN_OCEAN) ? 2 : 0));
            only = i == 0 || r == only ? r : -2;
        }
        // -2 is also where a list may end; such a list then only costs the look at each block's biome
        Tables t = w.tables;
        if (t.noises > noises) room(ns, high, t.noises);
        int most = floor;
        for (int c = 0; c < 256; c++) {
            int h = chunk.getHeight(Heightmap.Types.WORLD_SURFACE_WG, c >> 4, c & 15) + 1;
            heights.put(c, h);
            most = Math.max(most, h);
        }
        for (int i = 0; i < ns; i++) kinds(i, floor + i * 16 > most);
        context = new SurfaceRules.Context(system, random, chunk, noise, manager::getBiome, all, at);
        system.mchyper$before(random, manager, all, legacy, at, chunk, noise, source, pos, chunk.getPos(), x0, z0, this, context);
        for (int i = 0; i < 16; i++) s.put(i, 0);
        s.put(16, floor);
        s.put(18, x0);
        s.put(19, z0);
        s.put(20, manager.biomeZoomSeed);
        s.put(21, (floor >> 2) - 1);
        s.put(22, high);
        s.put(23, only);
        s.put(24, legacy ? 1 : 0);
        if (w.low) for (int i = 0; i < 4; i++) s.put(25 + i, noise.preliminarySurfaceLevel(x0 + (i & 1) * 16, z0 + (i >> 1) * 16));
        s.put(29, w.depthRandom);
        s.put(30, Math.max(1, t.bands.capacity() / 4));
        // where a mod has its own code beside every column, the walk is entered as often
        long sAt = Moves.address(sB), codeAt = Moves.address(t.code), kAt = Moves.address(t.k), seedsAt = Moves.address(t.seeds), noiseAt = Moves.address(t.noise), tabAt = Moves.address(t.tab), permAt = Moves.address(t.perm), bandsAt = Moves.address(t.bands);
        long heightsAt = Moves.address(heightsB), bioAt = Moves.address(bioB), gridAt = Moves.address(grid), kindsAt = Moves.address(kinds), factsAt = Moves.address(facts), knownAt = Moves.address(known);
        long cubesAt = Moves.address(cubes), cornersAt = Moves.address(corners), movedAt = Moves.address(moved), runsAt = Moves.address(runs), countAt = Moves.address(count);
        while (true) {
            int why = (int) SurfaceNative.walk(sAt, 32, codeAt, t.code.capacity() / 4, kAt, t.k.capacity() / 8, seedsAt, t.seeds.capacity() / 8, noiseAt, t.noise.capacity() / 4, tabAt, t.tab.capacity() / 8, permAt, t.perm.capacity(),
                bandsAt, t.bands.capacity() / 4, heightsAt, 256, bioAt, 512, gridAt, 36L * high, kindsAt, (long) ns * CELLS, factsAt, noises * 256L, knownAt, noises * 16L, cubesAt, 36L * high, cornersAt, 108L * high, movedAt, 36L * high,
                runsAt, (long) ns * CELLS, countAt, ns);
            if (why == DONE) break;
            int c = (int) s.get(0), dx = c >> 4, dz = c & 15, x = x0 + dx, z = z0 + dz;
            if (why == HEAD) {
                Holder<Biome> b = biomes[(int) s.get(9)];
                int h = (int) s.get(15);
                column(x, z);
                if (b.is(Biomes.ERODED_BADLANDS)) system.mchyper$open$erodedBadlandsExtension(this, x, z, h, chunk);
                if (beside) {
                    top.set(x, legacy ? 0 : h, z);
                    system.mchyper$beside(random, manager, all, legacy, at, chunk, noise, source, pos, chunk.getPos(), x0, z0, this, context, null, top, dx, dz, x, z, h, b);
                }
                if (changed) again(c);
            } else if (why == TAIL) {
                Holder<Biome> b = biomes[(int) s.get(9)];
                column(x, z);
                if (askedAt != c) context.updateXZ(x, z);
                askedAt = c;
                askedY = Integer.MIN_VALUE;
                system.mchyper$open$frozenOceanExtension(context.getMinSurfaceLevel(), b.value(), this, top, x, z, (int) s.get(15));
                if (changed) heights.put(c, chunk.getHeight(Heightmap.Types.WORLD_SURFACE_WG, dx, dz) + 1);
            } else if (why == ASKED) ask(c, x, z);
            else if (why == PLACE) {
                flush();
                wrote = true;
                column(x, z);
                setBlock((int) s.get(2) + 1, w.states[(int) (-2 - s.get(13)) >> 1]);
                heights.put(c, chunk.getHeight(Heightmap.Types.WORLD_SURFACE_WG, dx, dz) + 1);
            } else {
                if (wrote) throw new IllegalStateException("the surface stopped inside Blood at " + x + " " + z);
                Surfaces.PART.mismatch("the walk stopped inside Blood at " + x + " " + s.get(2) + " " + z);
                return false;
            }
        }
        java.lang.ref.Reference.reachabilityFence(t);
        flush();
        return true;
    }

    /** The numbers in {@code grid} of every biome cell in and around the chunk. The game clamps heights, so the lowest and the highest are there twice. */
    private void biomes(BiomeManager.NoiseBiomeSource from, int ns, int high) {
        many = 0;
        int qx = (x0 >> 2) - 1, qz = (z0 >> 2) - 1, low = (floor >> 2) - 1;
        boolean plain = from instanceof WorldGenRegion && PLAIN.get(from.getClass());
        for (int cx = -1; cx < 2; cx++) for (int cz = -1; cz < 2; cz++) {
            int ax = cx < 0 ? 0 : cx == 0 ? 1 : 5, bx = cx < 0 ? 0 : cx == 0 ? 4 : 5, az = cz < 0 ? 0 : cz == 0 ? 1 : 5, bz = cz < 0 ? 0 : cz == 0 ? 4 : 5;
            ChunkAccess c = plain ? ((WorldGenRegion) from).getChunk((x0 >> 4) + cx, (z0 >> 4) + cz, ChunkStatus.BIOMES, false) : null;
            LevelChunkSection[] of = c == null ? null : c.getSections();
            if (of == null || of.length != ns || c.getMinBuildHeight() != floor) {
                for (int x = ax; x <= bx; x++) for (int z = az; z <= bz; z++) for (int y = 0; y < high; y++) grid.put((x * 6 + z) * high + y, number(from.getNoiseBiome(qx + x, low + y, qz + z)));
                continue;
            }
            for (int i = 0; i < ns; i++) {
                PalettedContainerRO<Holder<Biome>> all = of[i].getBiomes();
                byte one = 0;
                boolean single = all.getClass() == PalettedContainer.class && ((PalettedContainer<Holder<Biome>>) all).mchyper$bits().getBits() == 0;
                if (single) one = number(((PalettedContainer<Holder<Biome>>) all).mchyper$list().valueFor(0));
                for (int x = ax; x <= bx; x++) for (int z = az; z <= bz; z++) for (int y = 0; y < 4; y++) grid.put((x * 6 + z) * high + 1 + i * 4 + y, single ? one : number(of[i].getNoiseBiome(x - 1 & 3, y, z - 1 & 3)));
            }
            for (int x = ax; x <= bx; x++) for (int z = az; z <= bz; z++) {
                int g = (x * 6 + z) * high;
                grid.put(g, grid.get(g + 1));
                grid.put(g + high - 1, grid.get(g + high - 2));
            }
        }
    }

    /** Whether a region under way answers for biomes the game's way. */
    private static final ClassValue<Boolean> PLAIN = new ClassValue<>() {
        @Override protected Boolean computeValue(Class<?> c) {
            try {
                return c.getMethod("getNoiseBiome", int.class, int.class, int.class).getDeclaringClass().getName().equals("net.minecraft.world.level.LevelReader")
                    && Surfaces.own(HyperSurface.class.getClassLoader(), "net/minecraft/world/level/", "LevelReader chunk/ChunkAccess chunk/LevelChunkSection");
            } catch (ReflectiveOperationException | LinkageError e) { return false; }
        }
    };

    private byte number(Holder<Biome> b) {
        for (int i = many - 1; i >= 0; i--) if (biomes[i] == b) return (byte) i;
        if (many == 256) throw new Unlike("more than 256 biomes in one chunk");
        biomes[many] = b;
        return (byte) many++;
    }

    private byte kind(BlockState b) { return (byte) (b.isAir() ? 0 : !b.getFluidState().isEmpty() ? 1 : b == world.system.defaultBlock ? 3 : 2); }

    private void kinds(int i, boolean over) {
        kinds.limit((i + 1) * CELLS).position(i * CELLS);
        PalettedContainer<BlockState> of = parts[i].getStates();
        int bits = of.mchyper$bits().getBits();
        if (over || parts[i].hasOnlyAir()) kinds.put(ZERO, 0, CELLS);
        else if (bits == 0) {
            Arrays.fill(row, kind(of.mchyper$list().valueFor(0)));
            kinds.put(row);
        } else if (bits > 8) {
            for (int c = 0; c < CELLS; c++) row[c] = kind(of.get(c & 15, c >> 8, c >> 4 & 15));
            kinds.put(row);
        } else {
            Palette<BlockState> list = of.mchyper$list();
            int n = list.getSize();
            for (int k = 0; k < 1 << bits; k++) ofB.put(k, k < n ? kind(list.valueFor(k)) : 0);
            long[] words = of.mchyper$bits().getRaw();
            raw.clear();
            raw.put(words);
            if (SurfaceNative.kinds(Moves.address(rawB), words.length, bits, Moves.address(ofB), 1 << bits, Moves.address(kinds) + (long) i * CELLS, CELLS) != 1) throw new Unlike("a section cannot be read");
        }
        kinds.clear();
    }

    /** The game's code changed this column before its rules: read again. */
    private void again(int c) {
        heights.put(c, chunk.getHeight(Heightmap.Types.WORLD_SURFACE_WG, c >> 4, c & 15) + 1);
        for (int y = 0; y < parts.length * 16; y++) kinds.put((y >> 4) * CELLS + (y & 15) * 256 + (c & 15) * 16 + (c >> 4), kind(parts[y >> 4].getBlockState(c >> 4, y & 15, c & 15)));
    }

    /** A question or a rule Blood cannot answer: the game's own objects are brought to this block and asked. */
    private void ask(int c, int x, int z) {
        int y = (int) s.get(2), at = (int) s.get(6) * NODE * 4, n = world.tables.code.getInt(at + 12);
        if (askedAt != c) { context.updateXZ(x, z); askedAt = c; askedY = Integer.MIN_VALUE; }
        if (askedY != y) { context.updateY((int) s.get(3), (int) s.get(14), (int) s.get(4), x, y, z); askedY = y; }
        Object source = world.asks[n];
        if (source == SurfaceRules.Temperature.INSTANCE) { s.put(8, context.temperature.test() ? 1 : 0); return; }
        flush(); // a mod may look at the chunk
        if (asked == null || asked.length <= n) asked = asked == null ? new Object[world.asks.length] : Arrays.copyOf(asked, world.asks.length);
        boolean rule = world.tables.code.getInt(at) == ASK_RULE;
        if (asked[n] == null) asked[n] = rule ? ((SurfaceRules.RuleSource) source).apply(context) : ((SurfaceRules.ConditionSource) source).apply(context);
        s.put(8, rule ? world.answered(((SurfaceRules.SurfaceRule) asked[n]).tryApply(x, y, z)) : ((SurfaceRules.Condition) asked[n]).test() ? 1 : 0);
    }

    // ------------------------------------------------------------------ placing

    /** Fields the drop-in's block maps add to a container; a container with a map is told of every block. */
    private static final MethodHandle SLOT = field("mchyper$slot"), TICK = field("mchyper$tick");

    private static MethodHandle field(String name) {
        try {
            return MethodHandles.lookup().unreflectGetter(PalettedContainer.class.getField(name)).asType(MethodType.methodType(int.class, PalettedContainer.class));
        } catch (ReflectiveOperationException e) { return MethodHandles.dropArguments(MethodHandles.constant(int.class, 0), 0, PalettedContainer.class); }
    }

    private static boolean mapped(PalettedContainer<BlockState> c) {
        try { return ((int) SLOT.invokeExact(c) | (int) TICK.invokeExact(c)) != 0; } catch (Throwable t) { throw new IllegalStateException(t); }
    }

    /** Puts what Blood named so far in the chunk. A block new to a section enters its list when the game would have put it there. */
    private void flush() {
        for (int i = 0; i < parts.length; i++) {
            int n = count.getInt(i * 4);
            if (n == 0) continue;
            count.putInt(i * 4, 0);
            wrote = true;
            put(parts[i], i, n);
        }
    }

    private void put(LevelChunkSection part, int i, int n) {
        BlockState[] states = world.states;
        PalettedContainer<BlockState> to = part.getStates();
        if (mapped(to)) {
            for (int r = 0; r < n; r++) {
                int v = runs.getInt((i * CELLS + r) * 4), z = v & 15, x = v >> 4 & 15;
                for (int y = v >> 8 & 15; y >= (v >> 12 & 15); y--) if (kinds.get(i * CELLS + y * 256 + z * 16 + x) == 3) part.setBlockState(x, y, z, states[v >>> 16]);
            }
            return;
        }
        if (blocks < states.length) {
            blocks = states.length + 64;
            ids = Moves.room(blocks * 4);
            placed = Moves.room(blocks * 4);
        }
        for (int k = 0; k < states.length; k++) { ids.putInt(k * 4, -1); placed.putInt(k * 4, 0); }
        long rawAt = Moves.address(rawB), kindsAt = Moves.address(kinds) + (long) i * CELLS, runsAt = Moves.address(runs) + (long) i * CELLS * 4;
        BitStorage data = to.mchyper$bits();
        long[] words = data.getRaw();
        int bits = data.getBits(), at = 0;
        raw.clear();
        raw.put(words);
        while (true) {
            if (bits == 0) while (at < n && !any(i, runs.getInt((i * CELLS + at) * 4))) at++;
            else {
                int got = (int) SurfaceNative.put(rawAt, words.length, bits, kindsAt, CELLS, runsAt, n, at, Moves.address(ids), states.length, Moves.address(placed), states.length) - 1;
                if (got < 0) throw new IllegalStateException("a section of the surface was not placed");
                at = got;
                raw.clear();
                raw.get(words);
            }
            if (at >= n) break;
            int block = runs.getInt((i * CELLS + at) * 4) >>> 16, id = to.mchyper$list().idFor(states[block]);
            if (to.mchyper$bits() != data) { // wider numbers: the game moved every block over
                data = to.mchyper$bits();
                words = data.getRaw();
                bits = data.getBits();
                raw.clear();
                raw.put(words);
                for (int k = 0; k < states.length; k++) ids.putInt(k * 4, -1);
            }
            ids.putInt(block * 4, id);
        }
        int[] counts = world.counts;
        int a = 0, b = 0, c = 0;
        for (int k = 1; k < states.length; k++) {
            int m = placed.getInt(k * 4);
            if (m == 0) continue;
            a += m * (counts[k * 3] - counts[0]);
            b += m * (counts[k * 3 + 1] - counts[1]);
            c += m * (counts[k * 3 + 2] - counts[2]);
        }
        part.nonEmptyBlockCount += a;
        part.tickingBlockCount += b;
        part.tickingFluidCount += c;
    }

    private boolean any(int i, int run) {
        for (int y = run >> 12 & 15; y <= (run >> 8 & 15); y++) if (kinds.get(i * CELLS + y * 256 + (run & 15) * 16 + (run >> 4 & 15)) == 3) return true;
        return false;
    }

    // ------------------------------------------------------------------ a column as the game's own code sees it

    private void column(int x, int z) {
        pos.setX(x).setZ(z);
        changed = false;
    }

    @Override public BlockState getBlock(int y) {
        flush();
        return chunk.getBlockState(pos.setY(y));
    }

    @Override public void setBlock(int y, BlockState s) {
        flush();
        if (y < floor || y >= floor + parts.length * 16) return;
        changed = wrote = true;
        chunk.setBlockState(pos.setY(y), s, false);
        if (!s.getFluidState().isEmpty()) chunk.markPosForPostprocessing(pos);
    }

    @Override public String toString() { return "ChunkBlockColumn " + chunk.getPos(); }
}
