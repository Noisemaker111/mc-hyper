package mchyper.bridge;

import java.lang.reflect.Method;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.*;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.dimension.DimensionType;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.levelgen.synth.*;

/**
 * Writes ground_1211.blood: the overworld's density, ore veins, fluid and surface noises as TerrainGraph programs, and the surface
 * rules as a flat list of tests. Run it with ClimateTables, TerrainGraph and the game on the class path.
 */
public final class GroundTables {
    static final List<String> rules = new ArrayList<>(), sets = new ArrayList<>(), limits = new ArrayList<>(), randoms = new ArrayList<>();
    static final List<ResourceKey<NormalNoise.NoiseParameters>> columns = new ArrayList<>();
    static final List<Double> scales = new ArrayList<>();
    static List<String> biomes = new ArrayList<>();

    static Object get(Object o, String f) { return TerrainGraph.get(o, f); }

    static int id(BlockState s) { return Block.getId(s); }

    /** The lowest and highest block of the world whose heights are read. */
    static int low = -64, high = 319;
    static int y(Object anchor) {
        return switch (anchor.getClass().getSimpleName()) {
            case "Absolute" -> (Integer) get(anchor, "y");
            case "AboveBottom" -> low + (Integer) get(anchor, "offset");
            case "BelowTop" -> high - (Integer) get(anchor, "offset");
            default -> throw new IllegalStateException(anchor.toString());
        };
    }

    static int column(ResourceKey<NormalNoise.NoiseParameters> k, double scale) {
        for (int i = 0; i < columns.size(); i++) if (columns.get(i) == k && scales.get(i) == scale) return i;
        columns.add(k); scales.add(scale);
        return columns.size() - 1;
    }

    static int random(Object name) { String n = '"' + name.toString() + '"'; if (!randoms.contains(n)) randoms.add(n); return randoms.indexOf(n); }

    static void row(int at, int... v) { StringJoiner j = new StringJoiner(", "); for (int i : v) j.add("" + i); if (at < 0) rules.add(j.toString()); else rules.set(at, j.toString()); }

    /** One rule after another; a test that fails jumps past its own rule, to the next. */
    static void rule(Object r) throws Exception {
        switch (r.getClass().getSimpleName()) {
            case "SequenceRuleSource" -> { for (Object c : (List<?>) get(r, "sequence")) rule(c); }
            case "BlockRuleSource" -> row(-1, 0, 0, id((BlockState) get(r, "resultState")), 0, 0, 0, 0);
            case "Bandlands" -> row(-1, 1, 0, 0, 0, 0, 0, 0);
            case "TestRuleSource" -> {
                Object c = get(r, "ifTrue");
                int not = 0, at = rules.size();
                while (c.getClass().getSimpleName().equals("NotConditionSource")) { not ^= 1; c = get(c, "target"); }
                rules.add("");
                int[] t = test(c);
                rule(get(r, "thenRun"));
                row(at, t[0], not, t[1], t[2], t[3], t[4], rules.size());
            }
            default -> throw new IllegalStateException("rule " + r);
        }
    }

    @SuppressWarnings("unchecked")
    static int[] test(Object c) throws Exception {
        String n = c.getClass().getSimpleName();
        switch (n) {
            case "BiomeConditionSource": {
                long mask = 0;
                for (Object b : (List<?>) get(c, "biomes")) {
                    int i = biomes.indexOf(((ResourceKey<?>) b).location().toString());
                    if (i >= 0) mask |= 1L << i;
                }
                String m = "" + mask;
                if (!sets.contains(m)) sets.add(m);
                return new int[]{2, sets.indexOf(m), 0, 0, 0};
            }
            case "NoiseThresholdConditionSource": {
                limits.add(ClimateTables.real((Double) get(c, "minThreshold")));
                limits.add(ClimateTables.real((Double) get(c, "maxThreshold")));
                return new int[]{3, column((ResourceKey<NormalNoise.NoiseParameters>) get(c, "noise"), 1.0), limits.size() - 2, 0, 0};
            }
            case "VerticalGradientConditionSource": return new int[]{4, random(get(c, "randomName")), y(get(c, "trueAtAndBelow")), y(get(c, "falseAtAndAbove")), 0};
            case "YConditionSource": return new int[]{5, y(get(c, "anchor")), (Integer) get(c, "surfaceDepthMultiplier"), (Boolean) get(c, "addStoneDepth") ? 1 : 0, 0};
            case "WaterConditionSource": return new int[]{6, (Integer) get(c, "offset"), (Integer) get(c, "surfaceDepthMultiplier"), (Boolean) get(c, "addStoneDepth") ? 1 : 0, 0};
            case "Temperature": return new int[]{7, 0, 0, 0, 0};
            case "Steep": return new int[]{8, 0, 0, 0, 0};
            case "Hole": return new int[]{9, 0, 0, 0, 0};
            case "AbovePreliminarySurface": return new int[]{10, 0, 0, 0, 0};
            case "StoneDepthCheck": return new int[]{11, (Integer) get(c, "offset"), (Boolean) get(c, "addSurfaceDepth") ? 1 : 0, (Integer) get(c, "secondaryDepthRange"), get(c, "surfaceType").toString().equalsIgnoreCase("ceiling") ? 1 : 0};
            default: throw new IllegalStateException("condition " + n);
        }
    }

    /** An open end of a range is the largest number, which no value reaches. */
    static List<String> doubles(TerrainNative.Mem m) { List<String> l = new ArrayList<>(); for (int i = 0; i < m.n; i++) l.add(ClimateTables.real(Math.max(-Double.MAX_VALUE, Math.min(m.b.asDoubleBuffer().get(i), Double.MAX_VALUE)))); return l; }

    /** A block tag's blocks, read from the game's own data. */
    static void tag(String name, Set<Block> into) throws Exception {
        try (var in = Block.class.getResourceAsStream("/data/minecraft/tags/block/" + name + ".json")) {
            for (var v : com.google.gson.JsonParser.parseReader(new java.io.InputStreamReader(in)).getAsJsonObject().getAsJsonArray("values")) {
                String s = v.getAsString();
                if (s.startsWith("#")) tag(s.substring(s.indexOf(':') + 1), into);
                else into.add(net.minecraft.core.registries.BuiltInRegistries.BLOCK.get(net.minecraft.resources.ResourceLocation.parse(s)));
            }
        }
    }

    static List<String> list(int... v) { List<String> l = new ArrayList<>(); for (int i : v) l.add("" + i); return l; }

    static void program(String p, String what, TerrainGraph.Program t, TerrainGraph g, RandomState rs) {
        List<String> sf = new ArrayList<>();
        for (int i = 0; i < t.sf.n; i++) sf.add(ClimateTables.real(t.sf.b.asFloatBuffer().get(i)) + "f32");
        ClimateTables.array(p + "_CODE", "i32", "The program of " + what + "; its layout is `docs/bridge.md`, \"Terrain tables\".", ClimateTables.ints(t.code));
        ClimateTables.array(p + "_K", "f64", "Its constants.", doubles(t.k));
        ClimateTables.array(p + "_REGIONS", "i32", "Its regions.", ClimateTables.ints(t.regions));
        ClimateTables.array(p + "_NOISE", "i32", "Where each noise's octaves are.", ClimateTables.ints(t.noise));
        ClimateTables.array(p + "_SPLINES", "i32", "Its splines.", ClimateTables.ints(t.sp));
        ClimateTables.array(p + "_SPLINE_VALUES", "f32", "Their locations, derivatives and values.", sf);
        one(p + "_DOUBLES", "u64", "The room one run of it needs.", t.doubles);
        one(p + "_INTS", "u64", "The room one run of it needs.", t.ints);
        ClimateTables.array(p + "_NOISES", "str", "The noises: name, first octave, amplitudes; `blended` is the old terrain noise.", ClimateTables.noises(g, rs));
    }

    static void one(String name, String type, String why, Object v) {
        ClimateTables.out.append("/// ").append(why).append("\n///\n/// @derived net/minecraft/world/level/").append(ClimateTables.source).append("\npub const ").append(name).append(": ").append(type).append(" = ").append(v).append("\n\n");
    }

    static TerrainGraph.Program flat(TerrainGraph g, int cap) throws Exception {
        Method m = TerrainGraph.class.getDeclaredMethod("flat", int.class);
        m.setAccessible(true);
        return (TerrainGraph.Program) m.invoke(g, cap);
    }

    /** The density, veins, aquifer barrier and rough surface of one of the game's settings for the overworld, under names that begin with `n`. */
    static TerrainGraph.Program ground(String n, String what, RandomState rs, NoiseGeneratorSettings settings) throws Exception {
        NoiseRouter router = rs.router();
        TerrainGraph g = new TerrainGraph();
        TerrainGraph.Node density = g.read(router.finalDensity());
        TerrainGraph.Node[] extra = {g.read(router.veinToggle()), g.read(router.veinRidged()), g.read(router.veinGap()), g.read(router.barrierNoise())};
        TerrainGraph.Node rough = g.read(router.initialDensityWithoutJaggedness());
        TerrainGraph.Program p = g.compile(density, extra, 252, rough, -64 + 384, 8, 384 / 8 + 1);
        program(n, what, p, g, rs);
        ClimateTables.array(n + "_OUTS", "i32", "Flat caches, corners, their registers and the density's.", ClimateTables.ints(p.outs));
        ClimateTables.array(n + "_SIGN", "i32", "Interpolators that settle a cell (`dropin.fill_density`).", ClimateTables.ints(p.sign));
        ClimateTables.array(n + "_SURE", "f64", "The range that keeps a solid cell solid.", doubles(p.sure));
        ClimateTables.array(n + "_SURFACE", "i32", "The rough surface search (`dropin.surface_levels`).", ClimateTables.ints(p.surface));
        ClimateTables.array(n + "_SURFACE_OUTS", "i32", "Its registers for each column.", ClimateTables.ints(p.surfaceOuts));
        one(n + "_SURFACE_VALUES", "u64", "The room its column values need.", p.surfaceValues);
        if (n.equals("GROUND")) one("GROUND_COLUMNS", "u64", "Columns it takes at once.", TerrainGraph.COLUMNS);
        one(n + "_FLATS", "u64", "Flat caches.", p.flatCount);
        one(n + "_CORNERS", "u64", "Interpolators.", p.cornerCount);
        one(n + "_BLOCK_COORDS", "i32", "Whether blocks need their coordinates.", p.blockCoords ? 1 : 0);
        one(n + "_RESULT", "i32", "The density's register.", p.result[0]);
        one(n + "_BARRIER", "i32", "The aquifer barrier's region.", p.top[4]);
        ClimateTables.source = "levelgen/OreVeinifier.create";
        int[] ore = {p.top[1], p.top[2], p.top[3], p.result[1], p.result[2], 0, 0, 0, 0, 0, p.toggle};
        List<String> states = new ArrayList<>();
        states.add("" + id(Blocks.AIR.defaultBlockState())); states.add("" + id(settings.defaultBlock()));
        int kind = 0;
        for (Object v : Class.forName("net.minecraft.world.level.levelgen.OreVeinifier$VeinType").getEnumConstants()) {
            if (!v.toString().equals(new String[]{"COPPER", "IRON"}[kind])) throw new IllegalStateException("vein order");
            for (String f : new String[]{"ore", "rawOreBlock", "filler"}) states.add("" + id((BlockState) get(v, f)));
            ore[6 + kind * 2] = (Integer) get(v, "minY"); ore[7 + kind * 2] = (Integer) get(v, "maxY");
            kind++;
        }
        states.add("" + id(Blocks.LAVA.defaultBlockState())); states.add("" + id(settings.defaultFluid()));
        ClimateTables.array(n + "_ORE", "i32", "The vein functions and heights (`dropin.fill_blocks`).", list(ore));
        if (n.equals("GROUND")) ClimateTables.array("GROUND_STATES", "u16", "The block of each of its ids: air, stone, copper vein, iron vein, lava, water.", states);
        return p;
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var all = VanillaRegistries.createLookup();
        RandomState rs = RandomState.create(all.asGetterLookup(), NoiseGeneratorSettings.OVERWORLD, 1211L);
        NoiseGeneratorSettings settings = all.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD).value();
        NoiseRouter router = rs.router();
        StringBuilder out = ClimateTables.out;
        out.append("/// @generated by oracle/GroundTables.java from the 1.21.1 bytecode. Do not edit.\n///\n/// @derived net/minecraft/world/level/levelgen/NoiseRouterData.overworld\n/// @derived net/minecraft/data/worldgen/SurfaceRuleData.overworld\nnamespace overworld\n\n");

        TerrainGraph.Program p = ground("GROUND", "the ground", rs, settings);
        ClimateTables.source = "dimension/DimensionType.WAY_BELOW_MIN_Y";
        one("WAY_BELOW", "i32", "A fluid level under every world.", DimensionType.WAY_BELOW_MIN_Y);

        // what an aquifer asks at its centre
        ClimateTables.source = "levelgen/Aquifer$NoiseBasedAquifer.computeSurfaceLevel";
        TerrainGraph f = new TerrainGraph();
        TerrainGraph.Node[] ask = {f.read(router.fluidLevelFloodednessNoise()), f.read(router.fluidLevelSpreadNoise()), f.read(router.lavaNoise()), f.read(router.barrierNoise())};
        TerrainGraph.Program fluid = flat(f, 64);
        program("FLUID", "an aquifer's fluid noises", fluid, f, rs);
        ClimateTables.array("FLUID_OUT", "i32", "Registers of floodedness, spread, lava and barrier.", list(fluid.result[ask[0].id], fluid.result[ask[1].id], fluid.result[ask[2].id], fluid.result[ask[3].id]));

        // the surface
        ClimateTables.walk(get(get(all.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST).getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD).value().parameters(), "index"), "root"),
            biomes, new ArrayList<>(), new ArrayList<>(), new ArrayList<>());
        column(Noises.SURFACE, 1.0); column(Noises.SURFACE_SECONDARY, 1.0); column(Noises.CLAY_BANDS_OFFSET, 1.0);
        column(Noises.BADLANDS_SURFACE, 1.0); column(Noises.BADLANDS_PILLAR, 0.2); column(Noises.BADLANDS_PILLAR_ROOF, 0.75);
        column(Noises.ICEBERG_SURFACE, 1.0); column(Noises.ICEBERG_PILLAR, 1.28); column(Noises.ICEBERG_PILLAR_ROOF, 1.17);
        rule(settings.surfaceRule());
        ClimateTables.source = "levelgen/SurfaceSystem.<init>";
        TerrainGraph s = new TerrainGraph();
        var params = all.lookupOrThrow(Registries.NOISE);
        List<TerrainGraph.Node> nodes = new ArrayList<>();
        for (int i = 0; i < columns.size(); i++) {
            var k = columns.get(i);
            nodes.add(s.read(DensityFunctions.noise(params.getOrThrow(k), scales.get(i), scales.get(i)).mapAll(new DensityFunction.Visitor() {
                public DensityFunction apply(DensityFunction d) { return d; }
                public DensityFunction.NoiseHolder visitNoise(DensityFunction.NoiseHolder h) { return new DensityFunction.NoiseHolder(h.noiseData(), rs.getOrCreateNoise(k)); }
            })));
        }
        TerrainGraph.Program surf = flat(s, 256);
        program("SURFACE", "the surface's noises, a value a column", surf, s, rs);
        int[] regs = new int[nodes.size()];
        for (int i = 0; i < regs.length; i++) regs[i] = surf.result[nodes.get(i).id];
        ClimateTables.array("SURFACE_OUT", "i32", "Registers of depth, second depth, clay offset, badlands surface, pillar and roof, iceberg surface, pillar and roof, then the rules' own.", list(regs));
        ClimateTables.source = "levelgen/SurfaceRules$SequenceRule.tryApply";
        ClimateTables.array("RULES", "i32", "The surface rules, seven numbers each: what, whether turned round, four operands, where to go when it fails.", List.of(String.join(", ", rules).split(", ")));
        ClimateTables.array("RULE_BIOMES", "i64", "Sets of biomes by their place in `BIOME_NAMES`.", sets);
        ClimateTables.array("RULE_LIMITS", "f64", "Least and most of each noise test.", limits);
        ClimateTables.array("RULE_RANDOMS", "str", "The randoms of the gradients.", randoms);
        ClimateTables.source = "levelgen/SurfaceSystem.<clinit>";
        ClimateTables.array("CLAY", "u16", "Terracotta: plain, orange, yellow, brown, red, white, light gray.", list(id(Blocks.TERRACOTTA.defaultBlockState()), id(Blocks.ORANGE_TERRACOTTA.defaultBlockState()),
            id(Blocks.YELLOW_TERRACOTTA.defaultBlockState()), id(Blocks.BROWN_TERRACOTTA.defaultBlockState()), id(Blocks.RED_TERRACOTTA.defaultBlockState()), id(Blocks.WHITE_TERRACOTTA.defaultBlockState()), id(Blocks.LIGHT_GRAY_TERRACOTTA.defaultBlockState())));
        one("PACKED_ICE", "u16", "What an iceberg is made of.", id(Blocks.PACKED_ICE.defaultBlockState()));
        one("SNOW_BLOCK", "u16", "What an iceberg is capped with.", id(Blocks.SNOW_BLOCK.defaultBlockState()));
        ClimateTables.source = "levelgen/carver/WorldCarver.carveBlock";
        one("GRASS_BLOCK", "u16", "Grass.", id(Blocks.GRASS_BLOCK.defaultBlockState()));
        one("MYCELIUM", "u16", "Mycelium.", id(Blocks.MYCELIUM.defaultBlockState()));
        one("DIRT", "u16", "Dirt.", id(Blocks.DIRT.defaultBlockState()));
        Set<Block> soft = new LinkedHashSet<>();
        tag("overworld_carver_replaceables", soft);
        TreeSet<Integer> open = new TreeSet<>();
        for (Block b : soft) for (BlockState t : b.getStateDefinition().getPossibleStates()) open.add(id(t));
        List<String> spans = new ArrayList<>();
        for (int i : open) { if (!open.contains(i - 1)) spans.add("" + i); if (!open.contains(i + 1)) spans.add("" + (i + 1)); }
        ClimateTables.array("CARVABLE", "u16", "What a cave can cut: spans of states, each from and up to.", spans);
        ClimateTables.source = "biome/Biome.getHeightAdjustedTemperature";
        List<String> temps = new ArrayList<>(), frozen = new ArrayList<>();
        var reg = all.lookupOrThrow(Registries.BIOME);
        for (String b : biomes) {
            Biome v = reg.getOrThrow(ResourceKey.create(Registries.BIOME, net.minecraft.resources.ResourceLocation.parse(b))).value();
            temps.add(ClimateTables.real(v.getBaseTemperature()) + "f32");
            frozen.add("" + (get(get(v, "climateSettings"), "temperatureModifier").toString().equalsIgnoreCase("frozen") ? 1 : 0));
        }
        ClimateTables.array("BIOME_TEMPERATURE", "f32", "Each biome's temperature, as `BIOME_NAMES`.", temps);
        ClimateTables.array("BIOME_FROZEN", "u8", "Whether it has patches of frozen ocean.", frozen);
        Files.writeString(Path.of(a[0]), out.toString().stripTrailing() + "\n");
        System.out.println(p.instructions + " instructions, " + rules.size() + " rules, " + columns.size() + " surface noises, sets " + sets.size() + " " + randoms);
        System.exit(0);
    }
}
