// Writes ../climate_1211.blood: the overworld's climate functions as a program for the dropin kernels, the
// noises it samples (seeded at run time) and the biome search tree, read off Mojang's own classes.
//   javac -cp <game jars> -d <out> agent/src/main/java/mchyper/bridge/{TerrainGraph,TerrainNative,Native,NativeLib}.java ClimateTables.java
//   java -cp <out>:<game jars> mchyper.bridge.ClimateTables <out.blood>
package mchyper.bridge;

import java.lang.reflect.*;
import java.nio.*;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.levelgen.synth.*;

public class ClimateTables {
    static final StringBuilder out = new StringBuilder();
    static Object get(Object o, String n) { return TerrainGraph.get(o, n); }

    static void array(String name, String type, String why, List<String> v) {
        out.append("/// ").append(why).append("\n///\n/// @derived net/minecraft/world/level/").append(source).append('\n');
        out.append("pub const ").append(name).append(": [").append(type).append("; ").append(v.size()).append("] = [\n");
        for (int i = 0; i < v.size(); i += 40) out.append("    ").append(String.join(", ", v.subList(i, Math.min(i + 40, v.size())))).append(",\n");
        out.append("]\n\n");
    }

    /** Where the arrays now being written come from. */
    static String source = "levelgen/NoiseRouterData.overworld";

    static String real(double d) { String s = new java.math.BigDecimal(d).toPlainString(); return s.contains(".") ? s : s + ".0"; }

    static List<String> ints(TerrainNative.Mem m) { List<String> l = new ArrayList<>(); IntBuffer b = m.b.asIntBuffer(); for (int i = 0; i < m.n; i++) l.add("" + b.get(i)); return l; }

    /** The six climate functions of one of the game's settings for the overworld, under names that begin with `c`. */
    static TerrainGraph.Program climate(String c, RandomState rs) throws Exception {
        source = "levelgen/NoiseRouterData.overworld";
        Climate.Sampler s = rs.sampler();
        TerrainGraph g = new TerrainGraph();
        TerrainGraph.Node depth = g.read(s.depth());
        int up = depth.in[0].op == TerrainGraph.YGRAD ? 0 : 1;
        if (depth.op != TerrainGraph.ADD || depth.in[up].op != TerrainGraph.YGRAD || depth.in[1 - up].y) throw new IllegalStateException("depth is not a gradient and an offset");
        TerrainGraph.Node[] want = {g.read(s.temperature()), g.read(s.humidity()), g.read(s.continentalness()), g.read(s.erosion()), depth.in[1 - up], g.read(s.weirdness())};
        for (var n : want) if (n.y) throw new IllegalStateException("a climate value depends on height");
        Method flat = TerrainGraph.class.getDeclaredMethod("flat", int.class);
        flat.setAccessible(true);
        TerrainGraph.Program p = (TerrainGraph.Program) flat.invoke(g, 16);

        array(c + "_CODE", "i32", "The climate program; its layout is `docs/bridge.md`, \"Terrain tables\".", ints(p.code));
        List<String> k = new ArrayList<>(), sf = new ArrayList<>(), regs = new ArrayList<>();
        for (int i = 0; i < p.k.n; i++) k.add(real(p.k.b.asDoubleBuffer().get(i)));
        for (int i = 0; i < p.sf.n; i++) sf.add(real(p.sf.b.asFloatBuffer().get(i)) + "f32");
        array(c + "_K", "f64", "Its constants.", k);
        array(c + "_REGIONS", "i32", "Its one region.", ints(p.regions));
        array(c + "_NOISE", "i32", "Where each noise's octaves are.", ints(p.noise));
        array(c + "_SPLINES", "i32", "Its splines.", ints(p.sp));
        array(c + "_SPLINE_VALUES", "f32", "Their locations, derivatives and values.", sf);
        for (var n : want) regs.add("" + p.result[n.id]);
        array(c + "_OUT", "i32", "Registers of temperature, humidity, continentalness, erosion, the depth offset and weirdness.", regs);
        List<String> grad = new ArrayList<>();
        for (double d : depth.in[up].k) grad.add(real(d));
        if (c.equals("CLIMATE")) array("DEPTH_GRADIENT", "f64", "Depth falls with height: from y, to y, from value, to value.", grad);
        String from = "/// The room one run of it needs.\n///\n/// @derived net/minecraft/world/level/" + source + "\n";
        out.append(from).append("pub const " + c + "_DOUBLES: u64 = ").append(p.doubles).append("\n\n").append(from).append("pub const " + c + "_INTS: u64 = ").append(p.ints).append("\n\n");

        List<String> names = noises(g, rs);
        source = "levelgen/Noises.instantiate";
        array(c + "_NOISES", "str", "The noises: name, first octave, amplitudes.", names);
        return p;
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var all = VanillaRegistries.createLookup();
        RandomState rs = RandomState.create(all.asGetterLookup(), NoiseGeneratorSettings.OVERWORLD, 1211L);
        out.append("/// @generated by oracle/ClimateTables.java from the 1.21.1 bytecode. Do not edit.\n///\n");
        out.append("/// @derived net/minecraft/world/level/levelgen/NoiseRouterData.overworld\n/// @derived net/minecraft/world/level/biome/OverworldBiomeBuilder.addBiomes\nnamespace overworld\n\n");
        TerrainGraph.Program p = climate("CLIMATE", rs);
        Climate.Sampler s = rs.sampler();

        // the biome tree, preorder
        var list = all.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST).getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD).value().parameters();
        Object root = get(get(list, "index"), "root");
        List<String> biomes = new ArrayList<>(), spans = new ArrayList<>(), next = new ArrayList<>(), leaf = new ArrayList<>();
        walk(root, biomes, spans, next, leaf);
        List<String> lo = new ArrayList<>(), hi = new ArrayList<>(), q = new ArrayList<>();
        for (String x : spans) { lo.add(x.split(" ")[0]); hi.add(x.split(" ")[1]); }
        for (String b : biomes) q.add('"' + b + '"');
        source = "biome/OverworldBiomeBuilder.addBiomes";
        array("SPAN_LOW", "i32", "The climate ranges biomes use.", lo);
        array("SPAN_HIGH", "i32", "Their upper ends.", hi);
        array("BIOME_NAMES", "str", "The biomes of the overworld.", q);
        source = "biome/Climate$RTree.create";
        array("TREE_NEXT", "u16", "The search tree in preorder: the first node after each one's subtree.", next);
        array("TREE_LEAVES", "u8", "For each leaf in turn its seven ranges, then its biome.", leaf);
        String text = out.toString().stripTrailing() + "\n";
        Files.writeString(Path.of(a[0]), text);
        System.out.println(p.instructions + " instructions, " + next.size() + " nodes, " + leaf.size() / 8 + " leaves, " + spans.size() + " spans, " + biomes.size() + " biomes");
        for (int[] at : new int[][]{{0, 0, 0}, {25, 10, -40}, {-300, -12, 777}})
            System.out.println(Arrays.toString(at) + " " + s.sample(at[0], at[1], at[2]) + " " + list.findValue(s.sample(at[0], at[1], at[2])).unwrapKey().get().location());
        System.exit(0);
    }

    /** A graph's noises in the order their octaves were written. */
    static List<String> noises(TerrainGraph g, RandomState rs) {
        Map<?, ?> made = (Map<?, ?>) get(rs, "noiseIntances"), ids = (Map<?, ?>) get(g, "noiseIds");
        TreeMap<Integer, String> order = new TreeMap<>();
        for (var e : ids.entrySet()) {
            if (e.getKey() instanceof BlendedNoise) { order.put((Integer) e.getValue(), "blended"); continue; }
            for (var m : made.entrySet())
                if (m.getValue() == e.getKey()) {
                    NormalNoise.NoiseParameters np = ((NormalNoise) m.getValue()).parameters();
                    StringJoiner amps = new StringJoiner(" ");
                    for (double d : np.amplitudes()) amps.add(real(d));
                    order.put((Integer) e.getValue(), ((net.minecraft.resources.ResourceKey<?>) m.getKey()).location() + " " + np.firstOctave() + " " + amps);
                }
        }
        if (order.size() != ids.size()) throw new IllegalStateException("a noise without a name");
        List<String> names = new ArrayList<>();
        for (String n : order.values()) names.add('"' + n + '"');
        return names;
    }

    static int id(List<String> l, String s, int most) { int i = l.indexOf(s); if (i < 0) { i = l.size(); l.add(s); if (i >= most) throw new IllegalStateException("too many " + s); } return i; }

    static void walk(Object n, List<String> biomes, List<String> spans, List<String> next, List<String> leaf) {
        int at = next.size();
        next.add("");
        if (n.getClass().getSimpleName().equals("SubTree")) for (Object c : (Object[]) get(n, "children")) walk(c, biomes, spans, next, leaf);
        else {
            for (Object q : (Object[]) get(n, "parameterSpace")) { var r = (Climate.Parameter) q; leaf.add("" + id(spans, r.min() + " " + r.max(), 256)); }
            leaf.add("" + id(biomes, ((Holder<?>) get(n, "value")).unwrapKey().get().location().toString(), 256));
        }
        next.set(at, "" + next.size());
    }
}
