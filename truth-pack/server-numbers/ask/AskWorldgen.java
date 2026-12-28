import com.mojang.serialization.*;
import java.nio.file.Path;
import java.util.*;
import java.util.function.*;
import java.util.stream.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.nbt.*;
import net.minecraft.resources.*;
import net.minecraft.server.level.*;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.*;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.chunk.status.WorldGenContext;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.carver.*;
import net.minecraft.world.level.levelgen.feature.ConfiguredFeature;
import net.minecraft.world.level.levelgen.placement.*;
import net.minecraft.world.level.levelgen.structure.*;
import net.minecraft.world.level.levelgen.structure.placement.*;
import net.minecraft.world.level.levelgen.structure.pools.*;
import net.minecraft.world.level.levelgen.structure.templatesystem.*;
import net.minecraft.world.level.levelgen.synth.NormalNoise;

/** What the world is made of, each part by itself: noises and densities at set points, whole chunks of each terrain, what a cave digs out,
 *  what a feature puts on each ground, where a placed one goes, where structures begin and of which pieces, and what each piece holds.
 *  Decimals are said bit for bit, as sixteen hex digits. A long row of blocks is said as `<state>*<how many>`, and all of a chunk or a
 *  piece also as one number: `h = h * 31 + letter` over the row's text, in 64 bits, so that a miss anywhere shows. */
final class AskWorldgen {
    // The registries have to stand before anything below names one.
    static final boolean STARTED = start();
    static boolean start() { try { Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world")); return true; } catch (Exception e) { throw new RuntimeException(e); } }

    static ServerLevel level;
    static final long[] SEEDS = { 0, 12345 };

    static String bits(double v) { return Long.toHexString(Double.doubleToLongBits(v == 0 ? 0.0 : v)); }
    static String sum(CharSequence s) { long h = 0; for (int i = 0; i < s.length(); i++) h = h * 31 + s.charAt(i); return Long.toHexString(h); }
    static String row(List<String> all) {
        var out = new StringBuilder(); int n = 0;
        for (int i = 0; i < all.size(); i++) { n++; if (i + 1 == all.size() || !all.get(i + 1).equals(all.get(i))) { if (out.length() > 0) out.append(','); out.append(all.get(i)); if (n > 1) out.append('*').append(n); n = 0; } }
        return out.toString();
    }
    static <T> String data(Codec<T> codec, T v) {
        var out = new TreeMap<String, String>();
        Watch.flat("", codec.encodeStart(Vanilla.registries.createSerializationContext(NbtOps.INSTANCE), v).getOrThrow(), out);
        return Watch.line(out);
    }
    static <T> List<Holder.Reference<T>> all(ResourceKey<? extends Registry<T>> of) { return Vanilla.registries.registryOrThrow(of).holders().sorted(Comparator.comparing(h -> h.key().location().toString())).toList(); }
    static String name(Holder<?> h) { return h.unwrapKey().map(k -> k.location().getPath()).orElse("own"); }
    static void ask(String kind, String name, String rest, String said) throws Exception { Scene.question(kind + "/" + name.replace(' ', '~'), rest, said); }
    interface Job { void run() throws Exception; }
    /** One thing vanilla cannot do does not end the rest. */
    static void each(String what, Job j) { try { j.run(); } catch (Throwable t) { Watch.refused.merge(what + ": " + t.getClass().getSimpleName() + " " + String.valueOf(t.getMessage()).split("\n")[0], 1, Integer::sum); } }

    // ---- worlds ----

    record World(NoiseBasedChunkGenerator gen, RandomState dice, long seed, LevelHeightAccessor tall) {}
    static final Map<String, World> worlds = new HashMap<>();
    static World world(ResourceKey<NoiseGeneratorSettings> of, long seed) {
        return worlds.computeIfAbsent(of.location().getPath() + seed, k -> {
            var settings = Vanilla.registries.registryOrThrow(Registries.NOISE_SETTINGS).getHolderOrThrow(of);
            var lists = Vanilla.registries.registryOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST);
            BiomeSource biomes = of == NoiseGeneratorSettings.END ? TheEndBiomeSource.create(Vanilla.registries.lookupOrThrow(Registries.BIOME)) : MultiNoiseBiomeSource.createFromPreset(lists.getHolderOrThrow(of == NoiseGeneratorSettings.NETHER ? MultiNoiseBiomeSourceParameterLists.NETHER : MultiNoiseBiomeSourceParameterLists.OVERWORLD));
            var s = settings.value().noiseSettings();
            return new World(new NoiseBasedChunkGenerator(biomes, settings), RandomState.create(settings.value(), Vanilla.registries.lookupOrThrow(Registries.NOISE), seed), seed, LevelHeightAccessor.create(s.minY(), s.height()));
        });
    }
    static final List<ResourceKey<NoiseGeneratorSettings>> PLACES = List.of(NoiseGeneratorSettings.OVERWORLD, NoiseGeneratorSettings.NETHER, NoiseGeneratorSettings.END);
    static final int[][] POINTS = { { 0, 0, 0 }, { 1, 2, 3 }, { -7, 40, 13 }, { 100, 64, -100 }, { 1000, 10, 1000 }, { -5000, -30, 777 }, { 123456, 100, -654321 }, { 16, -64, 16 }, { 31, 255, -1 }, { -33, 128, -33 }, { 8, 319, 8 }, { 20000, 63, -20000 } };
    static final String AT = Arrays.stream(POINTS).map(p -> p[0] + "," + p[1] + "," + p[2]).collect(Collectors.joining("+"));

    static void noises() throws Exception {
        for (var h : all(Registries.NOISE)) for (long seed : SEEDS) {
            NormalNoise n = world(NoiseGeneratorSettings.OVERWORLD, seed).dice.getOrCreateNoise(h.key());
            ask("noise", name(h), "world=" + seed + " at=" + AT, Arrays.stream(POINTS).map(p -> bits(n.getValue(p[0], p[1], p[2]))).collect(Collectors.joining(",")));
        }
        for (var h : all(Registries.DENSITY_FUNCTION)) for (long seed : SEEDS) {
            var of = name(h).startsWith("nether/") ? NoiseGeneratorSettings.NETHER : name(h).startsWith("end/") ? NoiseGeneratorSettings.END : NoiseGeneratorSettings.OVERWORLD;
            var s = Vanilla.registries.registryOrThrow(Registries.NOISE_SETTINGS).getOrThrow(of); var f = h.value();
            // Its noises are given to a function as the settings that use it are given theirs: settings that are this function throughout.
            var router = new NoiseRouter(f, f, f, f, f, f, f, f, f, f, f, f, f, f, f);
            var mine = new NoiseGeneratorSettings(s.noiseSettings(), s.defaultBlock(), s.defaultFluid(), router, s.surfaceRule(), s.spawnTarget(), s.seaLevel(), s.disableMobGeneration(), s.aquifersEnabled(), s.oreVeinsEnabled(), s.useLegacyRandomSource());
            var wired = RandomState.create(mine, Vanilla.registries.lookupOrThrow(Registries.NOISE), seed).router().finalDensity();
            ask("density", name(h), "world=" + seed + " settings=" + of.location().getPath() + " at=" + AT, Arrays.stream(POINTS).map(p -> bits(wired.compute(new DensityFunction.SinglePointContext(p[0], p[1], p[2])))).collect(Collectors.joining(",")));
        }
    }

    // ---- chunks ----

    static String states(ChunkAccess c, int x, int z, int from, int tall) { var out = new ArrayList<String>(); for (int y = from; y < from + tall; y++) out.add("" + Block.getId(c.getBlockState(new BlockPos(c.getPos().getMinBlockX() + x, y, c.getPos().getMinBlockZ() + z)))); return row(out); }
    static String whole(ChunkAccess c, World w) {
        var text = new StringBuilder();
        for (int x = 0; x < 16; x++) for (int z = 0; z < 16; z++) text.append(states(c, x, z, w.tall.getMinBuildHeight(), w.tall.getHeight())).append(';');
        return "columns=" + states(c, 0, 0, w.tall.getMinBuildHeight(), w.tall.getHeight()) + ";" + states(c, 7, 9, w.tall.getMinBuildHeight(), w.tall.getHeight()) + ";" + states(c, 15, 15, w.tall.getMinBuildHeight(), w.tall.getHeight()) + " all=" + sum(text);
    }
    /** The land alone, with no structure for it to make room for. The level's own would wait for this very thread to look one up. */
    static final StructureManager BARE = new StructureManager(level(), null, null) { @Override public List<StructureStart> startsForStructure(ChunkPos at, Predicate<Structure> which) { return List.of(); } };
    static ServerLevel level() { return Scene.level; }
    static ProtoChunk chunk(World w, ChunkPos at, boolean surface) throws Exception {
        var c = new ProtoChunk(at, UpgradeData.EMPTY, w.tall, Vanilla.registries.registryOrThrow(Registries.BIOME), null);
        w.gen.createBiomes(w.dice, Blender.empty(), BARE, c).get();
        c.setPersistedStatus(net.minecraft.world.level.chunk.status.ChunkStatus.BIOMES);
        w.gen.fillFromNoise(Blender.empty(), w.dice, BARE, c).get();
        if (surface) w.gen.buildSurface(c, new WorldGenerationContext(w.gen, w.tall), w.dice, BARE, biomes(w), Vanilla.registries.registryOrThrow(Registries.BIOME), Blender.empty());
        return c;
    }
    static BiomeManager biomes(World w) { return new BiomeManager((x, y, z) -> w.gen.getBiomeSource().getNoiseBiome(x, y, z, w.dice.sampler()), BiomeManager.obfuscateSeed(w.seed)); }
    static final int[][] CHUNKS = { { 0, 0 }, { 40, -25 }, { -300, 180 } };
    /** Whole chunks take minutes, so each of `-Dpart=<n>/<of>` runs asks its share of them. */
    static final int[] PART = Arrays.stream(System.getProperty("part", "0/1").split("/")).mapToInt(Integer::parseInt).toArray(); static int turn;
    static boolean mine() { return turn++ % PART[1] == PART[0]; }
    static void terrain() throws Exception {
        for (var h : all(Registries.NOISE_SETTINGS)) for (long seed : SEEDS) if (mine()) for (int[] at : CHUNKS) each("terrain/" + name(h), () -> {
            World w = world(h.key(), seed);
            String told = "world=" + seed + " chunk=" + at[0] + "," + at[1];
            var c = chunk(w, new ChunkPos(at[0], at[1]), false);
            var land = new ArrayList<String>();
            for (int x = 0; x < 4; x++) for (int z = 0; z < 4; z++) for (int y = QuartPos.fromBlock(w.tall.getMinBuildHeight()); y < QuartPos.fromBlock(w.tall.getMaxBuildHeight()); y++) land.add(name(c.getNoiseBiome(QuartPos.fromBlock(c.getPos().getMinBlockX()) + x, y, QuartPos.fromBlock(c.getPos().getMinBlockZ()) + z)));
            ask("terrain", name(h), told + " asked=biomes", row(land));
            ask("terrain", name(h), told + " asked=stone", whole(c, w));
            ask("terrain", name(h), told + " asked=surface", whole(chunk(w, new ChunkPos(at[0], at[1]), true), w));
        });
        for (var h : all(Registries.CONFIGURED_CARVER)) for (long seed : SEEDS) if (mine()) for (int[] at : CHUNKS) each("carver/" + name(h), () -> {
            World w = world(name(h).startsWith("nether") ? NoiseGeneratorSettings.NETHER : NoiseGeneratorSettings.OVERWORLD, seed);
            var c = chunk(w, new ChunkPos(at[0], at[1]), true);
            var before = new BlockState[16 * 16 * w.tall.getHeight()];
            var p = new BlockPos.MutableBlockPos();
            for (int i = 0; i < before.length; i++) before[i] = c.getBlockState(p.set(c.getPos().getMinBlockX() + (i & 15), w.tall.getMinBuildHeight() + (i >> 8), c.getPos().getMinBlockZ() + (i >> 4 & 15)));
            NoiseChunk noise = c.getOrCreateNoiseChunk(x -> { throw new IllegalStateException("no noise"); });
            var with = new CarvingContext(w.gen, Vanilla.registries, w.tall, noise, w.dice, w.gen.generatorSettings().value().surfaceRule());
            var mask = new CarvingMask(w.tall.getHeight(), w.tall.getMinBuildHeight());
            var dice = new WorldgenRandom(new LegacyRandomSource(0)); var by = biomes(w);
            for (int x = -8; x <= 8; x++) for (int z = -8; z <= 8; z++) { var from = new ChunkPos(at[0] + x, at[1] + z); dice.setLargeFeatureSeed(seed, from.x, from.z); if (h.value().isStartChunk(dice)) h.value().carve(with, c, by::getBiome, dice, noise.aquifer(), from, mask); }
            var out = new ArrayList<String>(); int n = 0;
            for (int i = 0; i < before.length; i++) { var now = c.getBlockState(p.set(c.getPos().getMinBlockX() + (i & 15), w.tall.getMinBuildHeight() + (i >> 8), c.getPos().getMinBlockZ() + (i >> 4 & 15))); if (now != before[i]) { n++; out.add((i & 15) + "," + (w.tall.getMinBuildHeight() + (i >> 8)) + "," + (i >> 4 & 15) + "," + Block.getId(now)); } }
            ask("carver", name(h), "world=" + seed + " chunk=" + at[0] + "," + at[1] + " around=8", "dug=" + n + " first=" + String.join("+", out.subList(0, Math.min(40, n))) + " all=" + sum(String.join("+", out)));
        });
    }
    static void layout() throws Exception {
        for (var h : all(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)) {
            for (int n = 0; n < 4; n++) { long s = Scene.seed(n); var r = new Random(s); var out = new ArrayList<String>(); for (int i = 0; i < 400; i++) { var t = Climate.target(r.nextFloat() * 3 - 1.5f, r.nextFloat() * 3 - 1.5f, r.nextFloat() * 3 - 1.5f, r.nextFloat() * 3 - 1.5f, r.nextFloat() * 1.4f - 0.2f, r.nextFloat() * 3 - 1.5f); out.add(name(h.value().parameters().findValue(t))); } ask("biome-layout", name(h), "asked=climates seed=" + s + " times=400", row(out)); }
            for (long seed : SEEDS) { World w = world(name(h).equals("nether") ? NoiseGeneratorSettings.NETHER : NoiseGeneratorSettings.OVERWORLD, seed); var out = new ArrayList<String>(); for (int x = -20; x < 20; x++) for (int z = -20; z < 20; z++) out.add(name(w.gen.getBiomeSource().getNoiseBiome(x * 40, 16, z * 40, w.dice.sampler()))); ask("biome-layout", name(h), "asked=map world=" + seed + " quarts=-800..760/40 y=16", row(out)); }
        }
        for (var h : all(Registries.BIOME)) ask("biome", name(h), "", data(Biome.DIRECT_CODEC, h.value()));
        for (var of : PLACES) {
            World w = world(of, 0);
            @SuppressWarnings("unchecked") var steps = ((Supplier<List<FeatureSorter.StepFeatureData>>) Vanilla.get(ChunkGenerator.class, w.gen, "featuresPerStep")).get();
            for (var b : w.gen.getBiomeSource().possibleBiomes().stream().sorted(Comparator.comparing(AskWorldgen::name)).toList()) {
                var f = b.value().getGenerationSettings().features();
                for (int n = 0; n < f.size(); n++) { int k = n; if (f.get(n).size() > 0) ask("biome-decoration", name(b) + " " + GenerationStep.Decoration.values()[n].getName(), "in=" + of.location().getPath(), f.get(n).stream().map(p -> name(p) + "#" + steps.get(k).indexMapping().applyAsInt(p.value())).collect(Collectors.joining(","))); }
            }
        }
        // The void is on no map: it is only ever chosen for a flat world.
        for (var b : all(Registries.BIOME)) if (PLACES.stream().noneMatch(of -> world(of, 0).gen.getBiomeSource().possibleBiomes().contains(b))) { var f = b.value().getGenerationSettings().features(); for (int n = 0; n < f.size(); n++) if (f.get(n).size() > 0) ask("biome-decoration", name(b) + " " + GenerationStep.Decoration.values()[n].getName(), "in=none", f.get(n).stream().map(AskWorldgen::name).collect(Collectors.joining(","))); }
        for (var h : all(Registries.DIMENSION_TYPE)) ask("dimension-type", name(h), "", data(net.minecraft.world.level.dimension.DimensionType.DIRECT_CODEC, h.value()));
        for (var h : all(Registries.WORLD_PRESET)) ask("world-preset", name(h), "", data(net.minecraft.world.level.levelgen.presets.WorldPreset.DIRECT_CODEC, h.value()));
        for (var h : all(Registries.FLAT_LEVEL_GENERATOR_PRESET)) ask("flat-preset", name(h), "", data(net.minecraft.world.level.levelgen.flat.FlatLevelGeneratorPreset.DIRECT_CODEC, h.value()));
    }

    // ---- features ----

    static final Map<String, Scene> GROUNDS = new LinkedHashMap<>();
    static BlockState block(String n) { return BuiltInRegistries.BLOCK.get(ResourceLocation.parse(n)).defaultBlockState(); }
    static void grounds() {
        Function<String, Scene> flat = b -> new Scene().fill(-12, -6, -12, 12, -2, 12, block(b.equals("grass_block") || b.equals("podzol") || b.equals("mycelium") ? "dirt" : b)).fill(-12, -1, -12, 12, -1, 12, block(b));
        for (String b : List.of("grass_block", "sand", "stone", "deepslate", "netherrack", "end_stone", "podzol", "mycelium", "crimson_nylium", "warped_nylium", "soul_soil", "snow_block", "red_sand", "moss_block", "basalt")) GROUNDS.put(b, flat.apply(b));
        GROUNDS.put("lake", new Scene().fill(-12, -6, -12, 12, -5, 12, block("sand")).fill(-12, -4, -12, 12, -1, 12, block("water")));
        GROUNDS.put("sea", new Scene().fill(-12, -6, -12, 12, -5, 12, block("gravel")).fill(-12, -4, -12, 12, 12, 12, block("water")));
        for (String b : List.of("stone", "deepslate", "netherrack", "end_stone", "dripstone_block")) GROUNDS.put("cave-" + b, new Scene().fill(-12, -6, -12, 12, 12, 12, block(b)).fill(-5, 0, -5, 5, 6, 5, block("air")));
        for (String b : List.of("stone", "deepslate", "netherrack", "ice")) GROUNDS.put("solid-" + b, new Scene().fill(-12, -6, -12, 12, 14, 12, block(b)));
        GROUNDS.put("cave-lava", new Scene().fill(-12, -6, -12, 12, 12, 12, block("netherrack")).fill(-5, 0, -5, 5, 6, 5, block("air")).fill(-5, -2, -5, 5, -1, 5, block("lava")));
        GROUNDS.put("cave-water", new Scene().fill(-12, -6, -12, 12, 12, 12, block("stone")).fill(-5, 0, -5, 5, 6, 5, block("water")));
        GROUNDS.put("air", new Scene().put(12, -6, 12, block("stone")));
    }
    /** Height maps only new land keeps are made when first asked for and never again: what they say must not hang on an earlier question. */
    static void freshHeights() {
        for (int x = 0; x < 3; x++) for (int z = 0; z < 3; z++) { var maps = (Map<?, ?>) Vanilla.get(ChunkAccess.class, level.getChunk(x, z), "heightmaps"); maps.remove(Heightmap.Types.WORLD_SURFACE_WG); maps.remove(Heightmap.Types.OCEAN_FLOOR_WG); }
    }
    /** Makes a biome of all the land about the scene. */
    static void allOf(Holder<Biome> b) {
        for (int x = 0; x < 3; x++) for (int z = 0; z < 3; z++) { var chunk = level.getChunk(x, z); for (int y = -64; y < 320; y += 16) chunk.getSection(chunk.getSectionIndex(y)).fillBiomesFromNoise((qx, q, qz, climate) -> b, null, 0, 0, 0); }
    }
    /** The side of its trunk a bee nest hangs on is shuffled by dice no world has a say in, so of a nest only the height is said, at the end. */
    static String nests(String blocks) {
        String nest = "," + Block.getId(Blocks.BEE_NEST.defaultBlockState().setValue(BeehiveBlock.FACING, Direction.SOUTH));
        var out = new ArrayList<String>(); var last = new ArrayList<String>();
        for (String b : blocks.split(" ")) if (b.endsWith(nest)) last.add("~," + b.split(",")[1] + ",~" + nest); else out.add(b);
        out.addAll(last); return String.join(" ", out);
    }
    /** This run's share of the features. */
    static List<Holder.Reference<ConfiguredFeature<?, ?>>> share() { var all = all(Registries.CONFIGURED_FEATURE); return IntStream.range(0, all.size()).filter(i -> i % PART[1] == PART[0]).<Holder.Reference<ConfiguredFeature<?, ?>>>mapToObj(all::get).toList(); }
    static void features(ChunkGenerator flat) throws Exception {
        // Down to the bottom of the world: a spike of ice goes on under the scene, and what is not seen is not put back either.
        Scene.flat(264, 38);
        grounds();
        var found = new HashMap<String, Integer>();
        // Each ground is laid once, and every feature tried on it.
        for (var g : GROUNDS.entrySet()) {
            g.getValue().lay();
            for (var h : share()) {
                if (found.getOrDefault(name(h), 0) >= 12) continue;
                int here = 0;
                for (int n = 0; n < 4 && here < 3; n++) for (int y : g.getKey().startsWith("cave") ? new int[] { 0, 6 } : g.getKey().startsWith("solid") ? new int[] { 4 } : g.getKey().equals("lake") || g.getKey().equals("sea") ? new int[] { 0, -4 } : new int[] { 0 }) {
                    long seed = Scene.seed(n);
                    String[] said = { null };
                    each("feature/" + name(h), () -> {
                        try { Watch.dice(seed); freshHeights(); boolean did = h.value().place(level, flat, RandomSource.create(seed), Scene.MID.above(y)); String blocks = nests(did ? Scene.changesUnderneath() : Scene.changes()); if (did || !blocks.isEmpty()) said[0] = "did=" + did + (blocks.isEmpty() ? "" : " blocks=" + blocks.replace(' ', '+')); }
                        finally { AskMobs.clean(); if (said[0] != null) Scene.settle(); }
                    });
                    if (said[0] == null) continue;
                    here++; found.merge(name(h), 1, Integer::sum);
                    ask("feature", name(h), "seed=" + seed + " y=" + y, said[0]);
                }
            }
        }
        rare(flat, found);
        System.out.println("features that grow on no ground: " + share().stream().map(AskWorldgen::name).filter(n -> !found.containsKey(n)).toList());
    }
    /** What none of the grounds suits is tried at every height and from a corner of these, which have a wall with one hole, dirt laid
     *  bare, a shore, ice in the sea, a corridor and a deep hill. */
    static void rare(ChunkGenerator flat, Map<String, Integer> found) throws Exception {
        Scene.raise(40); Scene.flat(104, 38);
        var grounds = new ArrayList<Scene>();
        for (String b : List.of("stone", "netherrack", "packed_ice")) grounds.add(new Scene().fill(-12, -6, -12, 12, 14, 12, block(b)).fill(0, 0, 0, 1, 0, 0, block("air")));
        for (String b : List.of("dirt", "netherrack", "basalt")) grounds.add(new Scene().fill(-12, -6, -12, 12, -1, 12, block(b)));
        grounds.add(new Scene().fill(-12, -6, -12, 12, -1, 12, block("sand")).fill(-12, -1, 1, 12, -1, 1, block("water")));
        grounds.add(new Scene().fill(-12, -6, -12, 12, -5, 12, block("gravel")).fill(-12, -4, -12, 12, 6, 12, block("water")).fill(1, -4, -12, 2, 6, 12, block("packed_ice")));
        grounds.add(new Scene().fill(-12, -6, -12, 12, 14, 12, block("stone")).fill(-12, 0, 0, 12, 1, 0, block("air")));
        grounds.add(new Scene().fill(-12, -26, -12, 12, 6, 12, block("stone")));
        var left = share().stream().filter(h -> !found.containsKey(name(h))).toList();
        for (Scene g : grounds) {
            g.lay();
            for (var h : left) {
                int here = 0;
                for (int side : new int[] { 0, -8 }) for (int y = 6; y >= -6 && here < 4; y--) for (int n = 0; n < 6 && here < 4; n++) {
                    if (found.getOrDefault(name(h), 0) >= 12) break;
                    long seed = Scene.seed(n); int at = y;
                    String[] said = { null };
                    each("feature/" + name(h), () -> {
                        try { Watch.dice(seed); freshHeights(); boolean did = h.value().place(level, flat, RandomSource.create(seed), Scene.MID.offset(side, at, side)); String blocks = nests(did ? Scene.changesUnderneath() : Scene.changes()); if (!blocks.isEmpty()) said[0] = "did=" + did + " blocks=" + blocks.replace(' ', '+'); }
                        finally { AskMobs.clean(); if (said[0] != null) Scene.settle(); }
                    });
                    if (said[0] == null) continue;
                    here++; found.merge(name(h), 1, Integer::sum);
                    ask("feature", name(h), "seed=" + seed + " y=" + y + " side=" + side + " height=" + Scene.MID.getY(), said[0]);
                }
            }
        }
        Scene.raise(200);
    }
    /** Flat ground as deep and as high as another world's: rules count heights in the world a feature is for. */
    static ChunkGenerator flat(ChunkGenerator like, int low, int deep) { return new FlatLevelSource(((FlatLevelSource) like).settings()) { @Override public int getSeaLevel() { return 63; } @Override public int getMinY() { return low; } @Override public int getGenDepth() { return deep; } }; }
    static void places(ChunkGenerator flat) throws Exception {
        if (GROUNDS.isEmpty()) grounds();
        // Where a placed one goes: the places its rules pick in the scene's chunk, on two grounds, in a biome that has it.
        for (String g : List.of("grass_block", "cave-stone", "sea")) {
            GROUNDS.get(g).lay();
            for (var h : all(Registries.PLACED_FEATURE)) for (int n = 0; n < 3; n++) {
                long seed = Scene.seed(n);
                each("placed-feature/" + name(h), () -> {
                    var in = all(Registries.BIOME).stream().filter(b -> b.value().getGenerationSettings().hasFeature(h.value())).findFirst();
                    freshHeights(); if (in.isPresent()) allOf(in.get());
                    int of = in.isEmpty() ? 0 : IntStream.range(0, 3).filter(i -> world(PLACES.get(i), 0).gen.getBiomeSource().possibleBiomes().contains(in.get())).findFirst().orElse(0);
                    var over = of == 0 ? flat : flat(flat, 0, 128);
                    var with = new PlacementContext(level, over, Optional.of(h.value())); var dice = RandomSource.create(seed);
                    Stream<BlockPos> at = Stream.of(new BlockPos(Scene.MID.getX() & ~15, over.getMinY(), Scene.MID.getZ() & ~15));
                    for (PlacementModifier m : h.value().placement()) at = at.flatMap(p -> m.getPositions(with, dice, p));
                    ask("placed-feature", name(h), "seed=" + seed + " in=" + PLACES.get(of).location().getPath() + " biome=" + in.map(AskWorldgen::name).orElse("any"), "at=" + at.limit(400).map(p -> (p.getX() & 15) + "," + p.getY() + "," + (p.getZ() & 15)).collect(Collectors.joining("+")));
                });
            }
        }
    }

    // ---- structures ----

    static String box(BoundingBox b) { return b.minX() + "," + b.minY() + "," + b.minZ() + "," + b.maxX() + "," + b.maxY() + "," + b.maxZ(); }
    static String plain(Object o) { return o.toString().replaceAll("minecraft:", "").replaceAll("@[0-9a-f]{5,8}\\b", "").replace(' ', '_'); }
    /** A piece of a pool by its kind and what it is made from. */
    static String part(net.minecraft.world.level.levelgen.structure.pools.StructurePoolElement e) {
        if (e instanceof net.minecraft.world.level.levelgen.structure.pools.EmptyPoolElement) return "empty";
        if (e instanceof net.minecraft.world.level.levelgen.structure.pools.FeaturePoolElement) return "feature:" + name((Holder<?>) Vanilla.get(net.minecraft.world.level.levelgen.structure.pools.FeaturePoolElement.class, e, "feature"));
        if (e instanceof net.minecraft.world.level.levelgen.structure.pools.ListPoolElement) { var in = (List<?>) Vanilla.get(net.minecraft.world.level.levelgen.structure.pools.ListPoolElement.class, e, "elements"); return "list:" + in.stream().map(c -> part((net.minecraft.world.level.levelgen.structure.pools.StructurePoolElement) c)).collect(Collectors.joining("&")); }
        var of = (com.mojang.datafixers.util.Either<?, ?>) Vanilla.get(net.minecraft.world.level.levelgen.structure.pools.SinglePoolElement.class, e, "template");
        return (e instanceof net.minecraft.world.level.levelgen.structure.pools.LegacySinglePoolElement ? "legacy:" : "single:") + ((ResourceLocation) of.left().get()).getPath();
    }
    static void structures() throws Exception {
        var made = level.getStructureManager();
        for (var h : all(Registries.STRUCTURE_SET)) for (long seed : SEEDS) for (var of : PLACES) each("structure-set/" + name(h), () -> {
            World w = world(of, seed);
            var state = states.computeIfAbsent(of.location().getPath() + seed, k -> ChunkGeneratorStructureState.createForNormal(w.dice, seed, w.gen.getBiomeSource(), Vanilla.registries.lookupOrThrow(Registries.STRUCTURE_SET)));
            if (!state.possibleStructureSets().contains(h)) return;
            var out = new ArrayList<String>();
            if (h.value().placement() instanceof ConcentricRingsStructurePlacement rings) state.getRingPositionsFor(rings).forEach(c -> out.add(c.x + "," + c.z));
            else for (int x = -60; x <= 60; x++) for (int z = -60; z <= 60; z++) if (h.value().placement().isStructureChunk(state, x, z)) out.add(x + "," + z);
            ask("structure-set", name(h), "world=" + seed + " in=" + of.location().getPath() + " chunks=-60..60", h.value().structures().stream().map(s -> name(s.structure()) + ":" + s.weight()).collect(Collectors.joining(",", "of=", "")) + " at=" + String.join("+", out));
        });
        for (var h : all(Registries.STRUCTURE)) {
            int had = 0;
            for (var of : PLACES) for (long seed : SEEDS) for (int[] at : new int[][] { { 0, 0 }, { 40, -25 }, { -300, 180 }, { 77, 501 } }) {
                if (had >= 5) continue;
                World w = world(of, seed);
                // Only where the game would have it: in a dimension with a biome of its.
                if (w.gen.getBiomeSource().possibleBiomes().stream().noneMatch(b -> h.value().biomes().contains(b))) continue;
                boolean[] did = { false };
                each("structure/" + name(h), () -> {
                    var start = h.value().generate(Vanilla.registries, w.gen, w.gen.getBiomeSource(), w.dice, made, seed, new ChunkPos(at[0], at[1]), 0, w.tall, b -> true);
                    String said = !start.isValid() ? "none" : start.getPieces().stream().map(p -> plain(BuiltInRegistries.STRUCTURE_PIECE.getKey(p.getType())) + ":" + box(p.getBoundingBox()) + ":" + p.getGenDepth() + ":" + p.getOrientation() + ":" + p.getRotation() + (p instanceof TemplateStructurePiece t ? ":" + plain(Vanilla.get(TemplateStructurePiece.class, t, "templateName")) + ":" + p.getMirror() : p instanceof PoolElementStructurePiece q ? ":" + part(q.getElement()) : "")).collect(Collectors.joining("+")).toLowerCase(Locale.ROOT);
                    did[0] = start.isValid();
                    ask("structure", name(h), "world=" + seed + " in=" + of.location().getPath() + " chunk=" + at[0] + "," + at[1], said);
                });
                if (did[0]) had++;
            }
            if (had == 0) System.out.println("begins nowhere: " + name(h));
        }
        for (var h : all(Registries.TEMPLATE_POOL)) {
            var p = h.value();
            ask("structure-pool", name(h), "asked=what", "size=" + p.size() + " highest=" + p.getMaxSize(made) + " else=" + name(p.getFallback()));
            for (int n = 0; n < 3; n++) { long seed = Scene.seed(n); if (p.size() == 0) continue; ask("structure-pool", name(h), "asked=shuffled seed=" + seed, row(p.getShuffledTemplates(RandomSource.create(seed)).stream().map(AskWorldgen::part).toList())); var dice = RandomSource.create(seed); ask("structure-pool", name(h), "asked=picks seed=" + seed + " times=20", row(IntStream.range(0, 20).mapToObj(i -> part(p.getRandomTemplate(dice))).toList())); }
        }
        for (String piece : made.listTemplates().filter(t -> t.getNamespace().equals("minecraft")).map(ResourceLocation::getPath).sorted().toList()) each("structure-piece", () -> piece(piece, made.get(ResourceLocation.withDefaultNamespace(piece)).orElseThrow()));
        new Scene().fill(-12, -1, -12, 12, -1, 12, block("stone")).fill(-12, 0, 0, 12, 0, 12, block("water")).lay();
        for (var h : all(Registries.PROCESSOR_LIST)) each("structure-weathering/" + name(h), () -> weathered(name(h), h.value()));
    }
    static final Map<String, ChunkGeneratorStructureState> states = new HashMap<>();
    static void piece(String name, StructureTemplate t) throws Exception {
        @SuppressWarnings("unchecked") var kinds = (List<StructureTemplate.Palette>) Vanilla.get(StructureTemplate.class, t, "palettes");
        for (int k = 0; k < kinds.size(); k++) for (Rotation r : k == 0 ? List.of(Rotation.NONE, Rotation.CLOCKWISE_90) : List.of(Rotation.NONE)) for (Mirror m : k == 0 ? List.of(Mirror.NONE, Mirror.FRONT_BACK) : List.of(Mirror.NONE)) {
            var how = new StructurePlaceSettings().setRotation(r).setMirror(m);
            var of = new TreeMap<Integer, Integer>(); var rows = new TreeMap<Long, String>(); var kept = new TreeMap<String, String>();
            for (var b : kinds.get(k).blocks()) {
                BlockPos p = StructureTemplate.calculateRelativePosition(how, b.pos()); int id = Block.getId(b.state().mirror(m).rotate(r));
                of.merge(id, 1, Integer::sum);
                rows.put(((long) p.getY() + 512) << 40 | ((long) p.getZ() + 512) << 20 | (p.getX() + 512), p.getX() + "," + p.getY() + "," + p.getZ() + "," + id);
                if (b.nbt() != null && r == Rotation.NONE && m == Mirror.NONE) Watch.flat(p.getX() + "," + p.getY() + "," + p.getZ(), b.nbt(), kept);
            }
            var size = t.getSize(r);
            int people = ((List<?>) Vanilla.get(StructureTemplate.class, t, "entityInfoList")).size();
            ask("structure-piece", name, "palette=" + k + " turned=" + r.getSerializedName() + " mirrored=" + m.getSerializedName(), "size=" + size.getX() + "," + size.getY() + "," + size.getZ() + " blocks=" + of.entrySet().stream().map(e -> e.getKey() + "*" + e.getValue()).collect(Collectors.joining(",")) + " all=" + sum(String.join("+", rows.values())) + (kept.isEmpty() ? "" : " kept=" + kept.size() + "," + sum(Watch.line(kept))) + (people == 0 ? "" : " creatures=" + people));
        }
    }
    static void weathered(String name, StructureProcessorList list) throws Exception {
        // The blocks its own rules speak of, and a few they do not.
        var words = new TreeMap<String, String>();
        Watch.flat("", StructureProcessorType.DIRECT_CODEC.encodeStart(Vanilla.registries.createSerializationContext(NbtOps.INSTANCE), list).getOrThrow(), words);
        var of = new TreeSet<String>(List.of("stone_bricks", "cobblestone", "oak_planks", "dirt_path", "chest"));
        for (String w : words.values()) { String tag = w.startsWith("#") ? w.substring(1) : w; if (ResourceLocation.tryParse(tag) == null) continue; var id = ResourceLocation.parse(tag); if (BuiltInRegistries.BLOCK.containsKey(id)) of.add(id.getPath()); BuiltInRegistries.BLOCK.getTag(net.minecraft.tags.TagKey.create(Registries.BLOCK, id)).ifPresent(t -> t.stream().limit(6).forEach(b -> of.add(name(b)))); }
        of.remove("air");
        for (String b : of) {
            var in = new ArrayList<StructureTemplate.StructureBlockInfo>();
            for (int n = 0; n < 48; n++) in.add(new StructureTemplate.StructureBlockInfo(new BlockPos(n % 8, n / 16, n / 8 % 2 * 8 - 4), block(b), null));
            var how = new StructurePlaceSettings(); list.list().forEach(how::addProcessor);
            Watch.dice(7);
            var out = StructureTemplate.processBlockInfos(level, Scene.MID, Scene.MID, how, in);
            ask("structure-weathering", name, "block=" + Block.getId(block(b)) + " box=8,3,2/8 from=0,0,-4", row(out.stream().map(i -> (i.pos().getX() - Scene.MID.getX()) + "," + (i.pos().getY() - Scene.MID.getY()) + "," + (i.pos().getZ() - Scene.MID.getZ()) + "," + Block.getId(i.state()) + (i.nbt() == null ? "" : "!")).toList()));
        }
    }

    public static void main(String[] args) throws Exception {
        level = AskMobs.level = AskSpawns.level = Scene.level;
        String part = System.getProperty("only", ""), family = "worldgen" + (part.isEmpty() ? "" : "-" + part) + (PART[1] == 1 ? "" : "-" + PART[0]);
        Scene.open(family, args[0]);
        ChunkMap map = level.getChunkSource().chunkMap;
        var with = (WorldGenContext) Vanilla.get(ChunkMap.class, map, "worldGenContext");
        // Its flat ground reaches from as low, and its sea stands as high, as the real world's.
        var flat = new FlatLevelSource(((FlatLevelSource) with.generator()).settings()) { @Override public int getSeaLevel() { return 63; } @Override public int getMinY() { return -64; } };
        Vanilla.set(ChunkMap.class, map, "worldGenContext", new WorldGenContext(with.level(), flat, with.structureManager(), with.lightEngine(), with.mainThreadMailBox()));
        for (var j : new TreeMap<String, Job>(Map.of("a-noises", AskWorldgen::noises, "b-layout", AskWorldgen::layout, "c-terrain", AskWorldgen::terrain, "d-features", () -> features(flat), "e-structures", AskWorldgen::structures, "f-places", () -> places(flat))).entrySet()) {
            if (!j.getKey().contains(part)) continue;
            long from = System.nanoTime(); j.getValue().run(); System.out.println(j.getKey() + ": " + (System.nanoTime() - from) / 1_000_000_000 + " s");
        }
        Watch.refused.forEach((k, n) -> System.out.println("vanilla cannot: " + n + "x " + k));
        Scene.close(family);
        Runtime.getRuntime().halt(0);
    }
}
