// Family "worldgen-chunks.surface": the surface of new land is walked in Blood (src/game/.../HyperSurface, blood-dropin/surface.blood). The game's code it stands in for, and the shapes of mods'
// rules it can see through, are in known-surface.txt. Mods' hooks in SurfaceSystem.buildSurface: one that only keeps things at hand is passed over, one that acts beside a column or before the rules are made runs there as ever.
package mchyper.patch;

import java.io.*;
import java.lang.instrument.*;
import java.util.*;
import mchyper.bridge.Surfaces;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class SurfacePatch extends FamilyPatch implements Opcodes, Surfaces.Judge {
    private static final String N = "net/minecraft/", W = N + "world/level/", G = W + "levelgen/", C = W + "chunk/", RULES = G + "SurfaceRules$", SYSTEM = G + "SurfaceSystem", MANAGER = W + "biome/BiomeManager", SECTION = C + "LevelChunkSection", CONTAINER = C + "PalettedContainer",
        POS = "L" + N + "core/BlockPos$MutableBlockPos;", TAKES = "(L" + G + "RandomState;L" + MANAGER + ";L" + N + "core/Registry;ZL" + G + "WorldGenerationContext;L" + C + "ChunkAccess;L" + G + "NoiseChunk;L" + RULES + "RuleSource;", BUILD = TAKES + ")V",
        BEFORE = TAKES + POS + "L" + W + "ChunkPos;IIL" + C + "BlockColumn;L" + RULES + "Context;", BESIDE = BEFORE + "L" + RULES + "SurfaceRule;" + POS + "IIIIIL" + N + "core/Holder;";
    /** Class to "name descriptor hashes", and a mod's rule's kind to the same for its class and those inside it. */
    private static final Map<String, List<String>> SHAPES = new HashMap<String, List<String>>(), KINDS = new LinkedHashMap<String, List<String>>();
    /** Without these nothing is done in Blood; the rest only answers for its own kind of rule. */
    private static final Set<String> MUST = new HashSet<String>(Arrays.asList(SYSTEM, SYSTEM + "$1", MANAGER, SECTION, CONTAINER, CONTAINER + "$Data", C + "ProtoChunk", C + "ChunkAccess", G + "Heightmap", RULES + "Context", N + "util/LinearCongruentialGenerator"));
    static {
        try {
            BufferedReader r = new BufferedReader(new InputStreamReader(mchyper.agent.Resources.open("mchyper/known-surface.txt"), "UTF-8"));
            List<String> at = null;
            for (String l; (l = r.readLine()) != null; ) {
                if (l.startsWith("class ")) SHAPES.put(l.substring(6), at = new ArrayList<String>());
                else if (l.startsWith("rule ")) KINDS.put(l.substring(5), at = new ArrayList<String>());
                else if (!l.isEmpty() && !l.startsWith("#")) at.add(l);
            }
            r.close();
        } catch (Exception e) { throw new IllegalStateException("known-surface.txt", e); }
        Surfaces.PART.needed = MUST.size() - 1; // the column the game makes for itself loads with its first chunk, which is then the game's
    }

    @Override public String id() { return Surfaces.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            ClassNode c = Hooks.node(in);
            byte[] jar = Hooks.original(loader, name);
            for (String one : SHAPES.get(name)) {
                String[] p = one.split(" ");
                String why = name.equals(SYSTEM) && p[0].equals("buildSurface") ? "" : same(in, c, jar, p[0], p[1], p[2]);
                if (!why.isEmpty()) throw new Exception(why);
            }
            if (name.startsWith(RULES)) for (MethodNode m : c.methods) { // what a mod answers in the place of a class it extends
                if (Hooks.mixinOf(m) == null || !Arrays.asList("test", "compute", "tryApply", "getContextLastUpdate").contains(m.name)) continue;
                String why = Hooks.handsOut(in, m, m.name);
                if (!why.isEmpty()) throw new Exception(why);
            }
            String how = "shape proved unchanged";
            byte[] out = in;
            if (name.equals(SYSTEM)) { system(in, c, jar); how = "a chunk's surface is one walk in Blood; shadow-verified at run time"; Surfaces.judge = this; }
            if (name.equals(MANAGER)) open(c, "noiseBiomeSource", "biomeZoomSeed");
            if (name.equals(SECTION)) open(c, "nonEmptyBlockCount", "tickingBlockCount", "tickingFluidCount");
            if (name.equals(CONTAINER)) for (String[] p : new String[][] { { "mchyper$bits", "storage", "()L" + N + "util/BitStorage;" }, { "mchyper$list", "palette", "()L" + C + "Palette;" } }) {
                MethodNode m = new MethodNode(ASM9, ACC_PUBLIC | ACC_SYNTHETIC, p[0], p[2], null, null);
                m.visitVarInsn(ALOAD, 0);
                m.visitFieldInsn(GETFIELD, CONTAINER, "data", "L" + CONTAINER + "$Data;");
                m.visitMethodInsn(INVOKEVIRTUAL, CONTAINER + "$Data", p[1], p[2], false);
                m.visitInsn(ARETURN);
                m.visitMaxs(1, 1);
                c.methods.add(m);
            }
            if (name.equals(SYSTEM) || name.equals(MANAGER) || name.equals(SECTION) || name.equals(CONTAINER)) {
                ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
                c.accept(w);
                out = w.toByteArray();
            }
            Surfaces.own(name);
            if (MUST.contains(name) && !name.equals(SYSTEM + "$1")) Surfaces.PART.proved(name);
            return new ZipSwap.Result(out, how);
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            if (MUST.contains(name)) Surfaces.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }

    private static void open(ClassNode c, String... fields) {
        for (FieldNode f : c.fields) if (Arrays.asList(fields).contains(f.name)) f.access = f.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC;
    }

    /** "" when a method is the code that was read, with no mod's hand in it but those that were read too. */
    private static String same(byte[] in, ClassNode c, byte[] jar, String name, String desc, String pins) {
        List<String> all = Arrays.asList(pins.split(","));
        String is = ShapeHash.ofMethod(in, name, desc);
        if (is != null && all.contains(is)) return "";
        if (is == null || jar == null || !all.contains(String.valueOf(ShapeHash.ofMethod(jar, name, desc)))) return name + " is not the code it was ported from (" + is + ")";
        String why = Hooks.reached(in, c, name, desc);
        if (!why.isEmpty()) return name + ": " + why;
        MethodNode m = Hooks.method(c, name, desc);
        return Hooks.mixinOf(m) != null || beside(c, Hooks.method(Hooks.node(jar), name, desc), m) != null ? "" : name + " lost code of the game's";
    }

    /** What was put in front of each of the game's instructions, by place; null when the rest is not the game's in order. A call a mod's redirect took the place of is not missed. */
    private static Map<AbstractInsnNode, List<AbstractInsnNode>> beside(ClassNode c, MethodNode jar, MethodNode now) {
        List<AbstractInsnNode> want = Hooks.code(jar), got = Hooks.code(now);
        boolean redirected = false;
        for (AbstractInsnNode g : got) redirected |= g instanceof MethodInsnNode && ((MethodInsnNode) g).owner.equals(c.name) && ((MethodInsnNode) g).name.startsWith("redirect$");
        if (redirected) for (Iterator<AbstractInsnNode> i = want.iterator(); i.hasNext(); ) {
            AbstractInsnNode w = i.next();
            boolean there = !(w instanceof MethodInsnNode);
            for (AbstractInsnNode g : got) there |= Hooks.same(w, g);
            if (!there) i.remove();
        }
        Map<AbstractInsnNode, List<AbstractInsnNode>> all = new LinkedHashMap<AbstractInsnNode, List<AbstractInsnNode>>();
        List<AbstractInsnNode> extra = new ArrayList<AbstractInsnNode>();
        int i = 0;
        for (AbstractInsnNode g : got) {
            if (i == want.size() || !Hooks.same(want.get(i), g)) { extra.add(g); continue; }
            if (!extra.isEmpty()) { all.put(want.get(i), extra); extra = new ArrayList<AbstractInsnNode>(); }
            i++;
        }
        return i == want.size() ? all : null;
    }

    private static void system(byte[] in, ClassNode c, byte[] jar) throws Exception {
        MethodNode m = Hooks.method(c, "buildSurface", BUILD);
        if (m == null || jar == null) throw new Exception("another buildSurface");
        String is = ShapeHash.ofMethod(jar, "buildSurface", BUILD), pins = "";
        for (String s : SHAPES.get(SYSTEM)) if (s.startsWith("buildSurface ")) pins = s.split(" ")[2];
        if (!Arrays.asList(pins.split(",")).contains(is)) throw new Exception("buildSurface is not the code it was ported from (" + is + ")");
        if (Hooks.mixinOf(m) != null) throw new Exception("a mod's own buildSurface: " + Hooks.mixinOf(m));
        Map<AbstractInsnNode, List<AbstractInsnNode>> put = beside(c, Hooks.method(Hooks.node(jar), "buildSurface", BUILD), m);
        if (put == null) throw new Exception("buildSurface lost code of the game's");
        MethodNode before = new MethodNode(ASM9, ACC_PUBLIC | ACC_SYNTHETIC, "mchyper$before", BEFORE + ")V", null, null), column = new MethodNode(ASM9, ACC_PUBLIC | ACC_SYNTHETIC, "mchyper$beside", BESIDE + ")V", null, null);
        for (Map.Entry<AbstractInsnNode, List<AbstractInsnNode>> e : put.entrySet()) {
            List<AbstractInsnNode> args = new ArrayList<AbstractInsnNode>();
            String odd = null, run = null;
            MethodNode to = where(e.getKey()) == 0 ? before : where(e.getKey()) == 1 ? column : null;
            for (AbstractInsnNode x : e.getValue()) {
                MethodInsnNode call = x instanceof MethodInsnNode ? (MethodInsnNode) x : null;
                MethodNode hook = call != null && call.owner.equals(SYSTEM) ? Hooks.method(c, call.name, call.desc) : null;
                if (hook != null && Hooks.mixinOf(hook) != null) {
                    String skip = Hooks.handsOut(in, hook, "buildSurface");
                    if (skip.isEmpty()) { args.clear(); continue; }
                    String runs = Hooks.handsOut(in, hook, "buildSurface:runs");
                    if (!runs.isEmpty()) throw new Exception("buildSurface: " + skip);
                    run = call.name;
                    if (to == null) throw new Exception(run + " runs at a place that is not known");
                    int slots = to == before ? 15 : 23;
                    for (AbstractInsnNode a : args) if (a instanceof VarInsnNode && (((VarInsnNode) a).var >= slots || ((VarInsnNode) a).var == 15)) throw new Exception(run + " takes what is not there yet");
                    args.add(call);
                    for (AbstractInsnNode a : args) to.instructions.add(a.clone(null));
                    args.clear();
                } else if (x.getOpcode() == ACONST_NULL || x instanceof VarInsnNode && x.getOpcode() <= ALOAD) args.add(x);
                else if (call != null && !call.owner.startsWith("com/llamalad7/mixinextras/") && !call.owner.startsWith("org/spongepowered/")) throw new Exception("buildSurface also calls " + call.owner + "." + call.name);
                else odd = String.valueOf(x.getOpcode());
            }
            if (run != null && odd != null) throw new Exception(run + " is called another way (" + odd + ")");
            if (run != null && to == column) Surfaces.beside = true;
        }
        for (MethodNode x : new MethodNode[] { before, column }) { x.instructions.add(new InsnNode(RETURN)); x.maxLocals = 23; x.maxStack = 32; }
        MethodNode own = AroundPatch.copy(m, "mchyper$buildSurface");
        for (String n : new String[] { "erodedBadlandsExtension", "frozenOceanExtension" }) for (MethodNode x : new ArrayList<MethodNode>(c.methods)) if (x.name.equals(n)) Hooks.door(c, x);
        Collections.addAll(c.methods, before, column, own);
        InsnList l = new InsnList();
        LabelNode go = new LabelNode();
        AroundPatch.args(l, m);
        l.add(new MethodInsnNode(INVOKESTATIC, G + "HyperSurface", "build", "(L" + SYSTEM + ";" + TAKES.substring(1) + ")Z", false));
        l.add(new JumpInsnNode(IFEQ, go));
        l.add(new InsnNode(RETURN));
        AroundPatch.first(m, l, go);
        open(c, "defaultBlock", "clayBands", "clayBandsOffsetNoise", "surfaceNoise", "surfaceSecondaryNoise", "noiseRandom");
        MethodNode init = Hooks.method(c, "<clinit>", "()V");
        InsnList d = new InsnList();
        d.add(new MethodInsnNode(INVOKESTATIC, "java/lang/invoke/MethodHandles", "lookup", "()Ljava/lang/invoke/MethodHandles$Lookup;", false));
        d.add(new MethodInsnNode(INVOKESTATIC, "mchyper/bridge/Surfaces", "define", "(Ljava/lang/invoke/MethodHandles$Lookup;)V", false));
        init.instructions.insert(d);
    }

    /** 0 where the rules are made, 1 before a column's height is read again, -1 elsewhere. */
    private static int where(AbstractInsnNode next) {
        if (!(next instanceof MethodInsnNode)) return -1;
        MethodInsnNode n = (MethodInsnNode) next;
        if (n.name.equals("apply") && n.owner.equals(RULES + "RuleSource")) return 0;
        if (!n.name.equals("getHeight")) return -1;
        for (AbstractInsnNode p = n.getPrevious(); p != null; p = p.getPrevious()) if (p instanceof MethodInsnNode && ((MethodInsnNode) p).name.equals("erodedBadlandsExtension")) return 1;
        return -1;
    }

    // ------------------------------------------------------------------ mods' rules

    @Override public String shape(Class<?> rule) {
        try {
            String name = rule.getName().replace('.', '/');
            for (Map.Entry<String, List<String>> k : KINDS.entrySet()) {
                String no = null;
                for (String one : k.getValue()) {
                    String[] p = one.split(" ");
                    String cls = name;
                    if (p[0].startsWith("$")) { int dot = p[0].indexOf('.'); cls += p[0].substring(0, dot); p[0] = p[0].substring(dot + 1); }
                    Class<?> of = cls.equals(name) ? rule : Class.forName(cls.replace('/', '.'), false, rule.getClassLoader());
                    byte[] b = woven(of);
                    no = b == null ? "its code cannot be read" : same(b, Hooks.node(b), Hooks.original(of.getClassLoader(), cls), p[0], p[1], p[2]);
                    if (!no.isEmpty()) break;
                }
                if (no != null && no.isEmpty()) return k.getKey();
            }
        } catch (Exception e) { /* another shape */ } catch (LinkageError e) { /* another shape */ }
        return null;
    }

    /** A loaded class's code with every mod's hand in it. */
    private static byte[] woven(final Class<?> of) throws Exception {
        Instrumentation i = TrackPass2.inst;
        if (i == null) return null;
        final byte[][] got = new byte[1][];
        ClassFileTransformer t = new ClassFileTransformer() {
            @Override public byte[] transform(ClassLoader l, String n, Class<?> c, java.security.ProtectionDomain d, byte[] b) { if (c == of) got[0] = b.clone(); return null; }
        };
        i.addTransformer(t, true);
        try { i.retransformClasses(of); } finally { i.removeTransformer(t); }
        return got[0];
    }
}
