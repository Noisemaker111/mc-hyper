// Whether two chunks could meet in the code their surface or cave step runs. The game's own code there shares nothing it writes; this reads what mods added to it:
// their hooks in the game's classes (as woven), their rules in the world's rule tree, and whatever of their own those call.
package mchyper.patch;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import mchyper.bridge.Lanes;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class Shared implements Lanes.Judge, mchyper.bridge.Side.Judge {
    static final String GEN = "net/minecraft/world/level/levelgen/", GENERATOR = GEN + "NoiseBasedChunkGenerator";
    private static final String TASKS = "net/minecraft/world/level/chunk/status/ChunkStatusTasks", SYSTEM = GEN + "SurfaceSystem", RULES = GEN + "SurfaceRules", CARVER = GEN + "carver/";
    private static final String[] LIBRARIES = { "java/", "javax/", "jdk/", "sun/", "com/sun/", "it/unimi/", "com/google/", "org/apache/", "com/mojang/", "org/spongepowered/", "com/llamalad7/", "org/slf4j/", "org/joml/", "kotlin/", "mchyper/" },
        // of these only the surface family is read: the rest already runs on many threads (biomes, fill), or belongs to the one chunk
        GAME = { "net/minecraft/", "net/neoforged/", "net/minecraftforge/", "net/fabricmc/" };
    private static final Set<String> CHANGES = new HashSet<String>(Arrays.asList("put", "putAll", "putIfAbsent", "computeIfAbsent", "computeIfPresent", "compute", "merge", "add", "addAll", "addFirst", "addLast", "push", "pop", "poll",
        "offer", "remove", "removeIf", "removeFirst", "removeLast", "clear", "set", "replace", "sort", "enqueue", "dequeue", "trim", "rehash", "getAndMoveToFirst", "getAndMoveToLast"));

    private static final Map<String, byte[]> KEPT = new ConcurrentHashMap<String, byte[]>();

    /** "class method hash" of code that was read and is safe side by side once a world's first chunk ran alone (known-shared.txt). */
    private static final Set<String> KNOWN = new HashSet<String>();
    /** The same for code that is safe under a lock: class to "class method hash"; LOCKED once the class was given it. */
    private static final Map<String, String> LOCKS = new HashMap<String, String>();
    private static final Set<String> LOCKED = Collections.newSetFromMap(new ConcurrentHashMap<String, Boolean>());

    static {
        try {
            BufferedReader r = new BufferedReader(new InputStreamReader(mchyper.agent.Resources.open("mchyper/known-shared.txt"), "UTF-8"));
            for (String l; (l = r.readLine()) != null; ) {
                if (l.startsWith("lock ")) LOCKS.put(l.split(" ")[1], l.substring(5)); else if (!l.isEmpty() && !l.startsWith("#")) KNOWN.add(l);
            }
            r.close();
        } catch (Exception e) { throw new IllegalStateException("known-shared.txt", e); }
    }

    static boolean locks(String name) { return LOCKS.containsKey(name); }

    /** The class with its method behind a lock, or null when it is not the code that was read: the step then stays in the queue. */
    static byte[] lock(String name, byte[] in) {
        String[] l = LOCKS.get(name).split(" ");
        ClassNode c = Hooks.node(in);
        boolean done = false;
        for (MethodNode m : c.methods) if (m.name.equals(l[1]) && l[2].equals(ShapeHash.ofMethod(in, m.name, m.desc))) { m.access |= Opcodes.ACC_SYNCHRONIZED; done = true; }
        if (!done) return null;
        ClassWriter w = new ClassWriter(0);
        c.accept(w);
        LOCKED.add(LOCKS.get(name));
        return w.toByteArray();
    }

    /** Whether a call can look at another chunk than the one at hand. */
    private static boolean beside(MethodInsnNode x) {
        String o = x.owner.substring(x.owner.lastIndexOf('/') + 1);
        return x.owner.startsWith("net/minecraft/") && (o.equals("WorldGenRegion") || o.endsWith("Level") || o.endsWith("LevelReader") || o.endsWith("LevelAccessor") || o.equals("ServerChunkCache"))
            && (x.name.startsWith("getChunk") && !x.name.equals("getChunkSource") || x.name.startsWith("getBlock") || x.name.equals("getFluidState") || x.name.startsWith("getHeight") || x.name.equals("isEmptyBlock"));
    }

    static boolean family(String name) { return name.equals(TASKS) || name.equals(GENERATOR) || name.equals(SYSTEM) || name.startsWith(RULES) || name.startsWith(CARVER); }

    // ------------------------------------------------------------------ features side by side (bridge/Side)

    private static final String FEATURE = GEN + "feature/", REGION = "net/minecraft/server/level/WorldGenRegion", CHUNKS = "net/minecraft/world/level/chunk/ChunkGenerator", SETTINGS = "net/minecraft/world/level/biome/BiomeGenerationSettings";

    /** Classes every feature goes through, or that hold a feature's rules. */
    static boolean side(String name) {
        return name.startsWith(FEATURE) || name.startsWith(GEN + "placement/") || name.startsWith(GEN + "blockpredicates/") || name.startsWith(GEN + "heightproviders/") || name.startsWith("net/minecraft/util/valueproviders/")
            || name.equals(REGION) || name.equals(CHUNKS) || name.equals(SETTINGS) || name.equals(TASKS);
    }

    /** The game's features that were read (1.21.1): each keeps everything it changes in its own call or in the chunks it may write. Not among them: trees and big plants, whatever builds from a template, spawners and loot. */
    private static final Set<String> BESIDE = new HashSet<String>(Arrays.asList("OreFeature", "ScatteredOreFeature", "RandomPatchFeature", "RandomSelectorFeature", "SimpleRandomSelectorFeature", "RandomBooleanSelectorFeature", "SimpleBlockFeature",
        "BlockColumnFeature", "GeodeFeature", "DiskFeature", "SpringFeature", "MultifaceGrowthFeature", "SculkPatchFeature", "DripstoneClusterFeature", "LargeDripstoneFeature", "PointedDripstoneFeature", "VegetationPatchFeature",
        "WaterloggedVegetationPatchFeature", "SnowAndFreezeFeature", "KelpFeature", "SeagrassFeature", "SeaPickleFeature", "BambooFeature", "UnderwaterMagmaFeature", "VinesFeature", "BlueIceFeature", "BasaltColumnsFeature", "BasaltPillarFeature",
        "DeltaFeature", "GlowstoneFeature", "ReplaceBlobsFeature", "NetherForestVegetationFeature", "TwistingVinesFeature", "WeepingVinesFeature", "BlockPileFeature", "BlockBlobFeature", "FillLayerFeature", "ReplaceBlockFeature", "NoOpFeature"));

    @Override public String around(ClassLoader loader) throws Exception {
        this.loader = loader;
        Walk w = new Walk(loader, new HashSet<String>());
        w.wide = true;
        w.from(TASKS, "mchyper$side$generateFeatures");
        w.from(TASKS, "mchyper$side$initializeLight");
        w.from(TASKS, "mchyper$side$generateSpawn");
        w.from(CHUNKS, "applyBiomeDecoration");
        w.from(CHUNKS, "getBiomeGenerationSettings");
        w.from(FEATURE + "Feature", "place");
        w.from(FEATURE + "ConfiguredFeature", "place");
        String placed = GEN + "placement/PlacedFeature"; // what a mod adds to set one up runs before any chunk
        for (String m : new String[] { "place", "placeWithBiomeCheck", "placeWithContext", "mchyper$own$placeWithContext" }) w.from(placed, m);
        w.from(FEATURE + "ConfiguredFeature", "mchyper$own$place");
        for (String k : KEPT.keySet()) if (side(k) && !k.equals(TASKS) && !k.equals(CHUNKS) && !k.equals(placed) && !k.startsWith(FEATURE)) w.whole(k, true);
        return w.run();
    }

    private volatile ClassLoader loader;
    private final Map<Class<?>, String> features = new ConcurrentHashMap<Class<?>, String>();

    @Override public String alone(Object placed) throws Exception {
        Set<Object> met = Collections.newSetFromMap(new IdentityHashMap<Object, Boolean>());
        if (placed.getClass().getName().endsWith(".PlacedFeature")) {
            for (Object m : (List<?>) call(placed, "placement")) { String why = foreign(m, met); if (why != null) return why + " in where a feature is placed"; }
            return null;
        }
        Object feature = call(placed, "feature");
        Class<?> k = feature.getClass();
        String why = features.get(k);
        if (why == null) {
            String name = k.getName().replace('.', '/');
            if (!name.startsWith(FEATURE) || !BESIDE.contains(name.substring(FEATURE.length()))) why = k.getName();
            else {
                Walk w = new Walk(loader, new HashSet<String>());
                w.wide = true;
                w.whole(name, true);
                why = w.run();
                why = why == null ? "" : k.getName() + ": " + why;
            }
            features.put(k, why);
        }
        if (!why.isEmpty()) return why;
        why = foreign(call(placed, "config"), met);
        return why == null ? null : why + " in a " + k.getSimpleName();
    }

    private static final Set<String> ENDS = new HashSet<String>(Arrays.asList("net.minecraft.core.Holder", "net.minecraft.core.HolderSet", "net.minecraft.core.Registry", "net.minecraft.world.level.block.Block", "net.minecraft.world.level.block.state.StateHolder",
        "net.minecraft.world.level.material.Fluid", "net.minecraft.resources.ResourceKey", "net.minecraft.resources.ResourceLocation", "net.minecraft.tags.TagKey", "net.minecraft.world.level.block.state.properties.Property",
        "net.minecraft.world.entity.EntityType", "net.minecraft.world.item.Item", "com.mojang.serialization.Codec", "com.mojang.serialization.MapCodec"));

    private static boolean ends(Class<?> c) {
        for (Class<?> k = c; k != null; k = k.getSuperclass()) {
            if (ENDS.contains(k.getName())) return true;
            for (Class<?> i : k.getInterfaces()) if (ends(i)) return true;
        }
        return false;
    }

    /** The first thing in a feature's rules that is not the game's own code; a feature held inside is asked by itself when its turn comes. */
    private static String foreign(Object root, Set<Object> met) throws Exception {
        Deque<Object> todo = new ArrayDeque<Object>();
        if (root != null) todo.add(root);
        while (!todo.isEmpty()) {
            Object o = todo.pop();
            if (!met.add(o)) continue;
            if (met.size() > 20000) return "too much to read";
            Class<?> c = o.getClass();
            if (o instanceof Enum || ends(c) || c.isArray() && c.getComponentType().isPrimitive()) continue;
            if (o instanceof Object[]) { todo.addAll(Walk.real((Object[]) o)); continue; }
            if (o instanceof Collection) { todo.addAll(Walk.real(((Collection<?>) o).toArray())); continue; }
            if (o instanceof Map) { todo.addAll(Walk.real(((Map<?, ?>) o).values().toArray())); todo.addAll(Walk.real(((Map<?, ?>) o).keySet().toArray())); continue; }
            String n = c.getName();
            if (o instanceof Optional) { if (((Optional<?>) o).isPresent()) todo.add(((Optional<?>) o).get()); continue; }
            if (n.startsWith("java.")) continue;
            if (!n.startsWith("net.minecraft.") && !n.startsWith("com.mojang.") && !n.startsWith("it.unimi.") && !n.startsWith("com.google.")) return n;
            if (n.contains("$$Lambda")) continue;
            if (n.equals("net.minecraft.world.level.levelgen.heightproviders.UniformHeight")) quiet(o);
            if (n.startsWith("it.unimi.") || n.startsWith("com.google.")) continue;
            for (Field f : Walk.fields(c)) { Object v = f.get(o); if (v != null) todo.add(v); }
        }
        return null;
    }

    /** The game keeps which wrong heights it warned about in a set that two threads must not change at once. */
    private static void quiet(Object height) throws Exception {
        Field f = height.getClass().getDeclaredField("warnedFor");
        f.setAccessible(true);
        Object set = f.get(height);
        if (set.getClass().getName().contains("Synchronized")) return;
        ClassLoader l = height.getClass().getClassLoader();
        f.set(height, Class.forName("it.unimi.dsi.fastutil.longs.LongSets", true, l).getMethod("synchronize", Class.forName("it.unimi.dsi.fastutil.longs.LongSet", true, l)).invoke(null, set));
    }

    static void keep(String name, byte[] bytes) { KEPT.put(name, bytes); }

    private static boolean starts(String name, String[] with) {
        for (String w : with) if (name.startsWith(w)) return true;
        return false;
    }

    @Override public String shared(ClassLoader loader, Object generator, Object rules, Set<String> lock) throws Exception {
        // what the biome and fill steps reach, the game itself already runs for many chunks at once
        Walk already = new Walk(loader, new HashSet<String>());
        already.from(GENERATOR, "createBiomes");
        already.from(GENERATOR, "fillFromNoise");
        already.run();
        Walk w = new Walk(loader, lock);
        w.seen.addAll(already.seen);
        w.from(TASKS, "generateSurface");
        w.from(TASKS, "mchyper$surface");
        w.from(GENERATOR, "buildSurface");
        w.from(SYSTEM, "buildSurface");
        for (String k : KEPT.keySet()) if (k.startsWith(RULES)) w.whole(k, true);
        w.tree(rules);
        return w.run();
    }

    /** The surface step's code was found to share nothing by now; this reads what the cave step adds, with the carvers of every biome this world can have. */
    @Override public String carvers(ClassLoader loader, Object generator, Object rules) throws Exception {
        ClassNode g = KEPT.get(GENERATOR) == null ? null : Hooks.node(KEPT.get(GENERATOR));
        if (g == null || Hooks.method(g, "mchyper$seed", "()J") == null) return "it takes its random numbers another way";
        Walk already = new Walk(loader, new HashSet<String>());
        already.from(GENERATOR, "createBiomes");
        already.from(GENERATOR, "fillFromNoise");
        already.from(TASKS, "mchyper$surface");
        already.from(GENERATOR, "buildSurface");
        already.from(SYSTEM, "buildSurface");
        already.tree(rules);
        already.run();
        Walk w = new Walk(loader, new HashSet<String>());
        w.seen.addAll(already.seen);
        w.made.addAll(already.made);
        w.from(TASKS, "generateCarvers");
        w.from(TASKS, "mchyper$carvers");
        w.from(GENERATOR, "applyCarvers");
        w.from(SYSTEM, "topMaterial");
        for (String k : KEPT.keySet()) if (k.startsWith(CARVER)) w.whole(k, true);
        ClassLoader l = generator.getClass().getClassLoader();
        Object air = Class.forName("net.minecraft.world.level.levelgen.GenerationStep$Carving", true, l).getField("AIR").get(null);
        Set<Class<?>> kinds = new HashSet<Class<?>>();
        for (Object biome : (Collection<?>) call(call(generator, "getBiomeSource"), "possibleBiomes")) {
            Object has = call(call(biome, "value"), "getGenerationSettings");
            for (Object carver : (Iterable<?>) has.getClass().getMethod("getCarvers", air.getClass()).invoke(has, air)) kinds.add(call(call(carver, "value"), "worldCarver").getClass());
        }
        for (Class<?> k : kinds) {
            String name = k.getName().replace('.', '/');
            w.rule.add(name);
            w.whole(name, true);
        }
        return w.run();
    }

    private static Object call(Object on, String method) throws Exception {
        java.lang.reflect.Method m = null;
        for (Class<?> k = on.getClass(); m == null && k != null; k = k.getSuperclass()) if (Modifier.isPublic(k.getModifiers())) try { m = k.getMethod(method); } catch (NoSuchMethodException next) { /* above */ }
        if (m == null) for (Class<?> i : on.getClass().getInterfaces()) try { m = i.getMethod(method); } catch (NoSuchMethodException next) { /* another */ }
        if (m == null) throw new NoSuchMethodException(on.getClass().getName() + "." + method);
        return m.invoke(on);
    }

    private static final class Walk {
        final ClassLoader loader;
        boolean wide; // the code may look at and write the chunks around: their turns are kept (bridge/Side)
        final Set<String> lock, seen = new HashSet<String>(), made = new HashSet<String>();
        final Map<String, ClassNode> nodes = new HashMap<String, ClassNode>();
        final Deque<Object[]> next = new ArrayDeque<Object[]>();
        /** Findings against a class that may turn out to be made afresh for each chunk. */
        final Map<String, String> unless = new LinkedHashMap<String, String>();
        final Set<String> bad = new LinkedHashSet<String>(), rule = new HashSet<String>(), kept = new HashSet<String>();

        Walk(ClassLoader loader, Set<String> lock) { this.loader = loader; this.lock = lock; }

        ClassNode node(String name) {
            if (nodes.containsKey(name)) return nodes.get(name);
            byte[] b = bytes(name);
            ClassNode n = b == null ? null : Hooks.node(b);
            nodes.put(name, n);
            return n;
        }

        boolean ours(String owner) { return !owner.startsWith("[") && (family(owner) || wide && side(owner) || !starts(owner, LIBRARIES) && !starts(owner, GAME)); }

        void from(String cls, String method) {
            ClassNode c = node(cls);
            if (c != null) for (MethodNode m : c.methods) if (m.name.equals(method)) add(c, m);
        }

        void add(ClassNode c, MethodNode m) { if (seen.add(c.name + "." + m.name + m.desc)) next.add(new Object[] { c, m }); }

        /** Every method of a class whose objects the step calls through an interface; the maker of a rule kept for good runs once, before any chunk. */
        void whole(String cls, boolean kept) {
            ClassNode c = node(cls);
            if (c == null) { if (kept && !cls.contains("$$Lambda")) bad.add("cannot read " + cls); return; }
            for (MethodNode m : c.methods) if (!m.name.equals("<clinit>") && !(m.name.equals("<init>") && kept)) add(c, m);
            if (c.superName != null && ours(c.superName)) whole(c.superName, kept);
        }

        void called(String owner, String name, String desc) {
            for (String o = owner; o != null && ours(o); ) {
                ClassNode c = node(o);
                if (c == null) { bad.add("cannot read " + o); return; }
                MethodNode m = Hooks.method(c, name, desc);
                if (m != null) { add(c, m); return; }
                for (String i : c.interfaces) if (ours(i) && node(i) != null && (m = Hooks.method(node(i), name, desc)) != null) { add(node(i), m); return; }
                o = c.superName;
            }
        }

        /** The rule objects themselves: each class met in the world's rule tree. */
        void tree(Object root) throws Exception {
            Set<Object> met = Collections.newSetFromMap(new IdentityHashMap<Object, Boolean>());
            Deque<Object> todo = new ArrayDeque<Object>();
            if (root != null) todo.add(root);
            while (!todo.isEmpty()) {
                Object o = todo.pop();
                if (o == null || !met.add(o)) continue;
                if (met.size() > 1000000) { bad.add("the rule tree does not end"); return; }
                Class<?> c = o.getClass();
                if (o instanceof Object[]) { todo.addAll(real((Object[]) o)); continue; }
                if (o instanceof Collection) { todo.addAll(real(((Collection<?>) o).toArray())); continue; }
                if (o instanceof Map) { todo.addAll(real(((Map<?, ?>) o).values().toArray())); continue; }
                if (c.isArray()) continue;
                String name = c.getName().replace('.', '/');
                boolean is = false;
                for (Class<?> k = c; k != null; k = k.getSuperclass()) for (Class<?> i : k.getInterfaces()) is |= i.getName().replace('.', '/').startsWith(RULES);
                if (!is) continue;                                  // a rule's numbers, tags and noises; not code of the step
                if (name.contains("$$Lambda")) { rule.add(name); for (Field f : fields(c)) todo.addAll(real(new Object[] { f.get(o) })); whole(name.substring(0, name.indexOf("$$Lambda")), true); continue; }
                rule.add(name);
                if (!name.startsWith("net/minecraft/")) whole(name, true);
                for (Field f : fields(c)) todo.addAll(real(new Object[] { f.get(o) }));
            }
        }

        private static List<Object> real(Object[] a) {
            List<Object> l = new ArrayList<Object>();
            for (Object o : a) if (o != null) l.add(o);
            return l;
        }

        private static List<Field> fields(Class<?> c) {
            List<Field> l = new ArrayList<Field>();
            for (Class<?> k = c; k != null && k != Object.class; k = k.getSuperclass()) for (Field f : k.getDeclaredFields()) if (!f.getType().isPrimitive() && !Modifier.isStatic(f.getModifiers())) { f.setAccessible(true); l.add(f); }
            return l;
        }

        String run() {
            while (!next.isEmpty()) { Object[] n = next.pop(); read((ClassNode) n[0], (MethodNode) n[1]); }
            for (Map.Entry<String, String> e : unless.entrySet()) {
                String of = e.getKey().substring(0, e.getKey().indexOf(' '));
                if (!made.contains(of) || rule.contains(of) || kept.contains(of)) bad.add(e.getValue());
            }
            return bad.isEmpty() ? null : bad.toString();
        }

        private static boolean container(String desc) { return (desc.startsWith("Ljava/util/") && !desc.contains("/concurrent/") && !desc.contains("/function/") || desc.startsWith("Lit/unimi/dsi/fastutil/")) && !desc.contains("Optional"); }

        void read(ClassNode c, MethodNode m) {
            boolean stock = c.name.startsWith("net/minecraft/") && !merged(m), once = m.name.equals("<init>") || m.name.equals("<clinit>"), changes = false;
            String at = c.name.substring(c.name.lastIndexOf('/') + 1) + "." + m.name;
            if (!stock) {
                String id = c.name + " " + m.name + " " + ShapeHash.ofMethod(bytes(c.name), m.name, m.desc);
                if (KNOWN.contains(id) || LOCKED.contains(id)) return;
            }
            if ((m.access & Opcodes.ACC_NATIVE) != 0) bad.add(at + " is native");
            List<FieldInsnNode> held = new ArrayList<FieldInsnNode>();
            for (AbstractInsnNode i : m.instructions) {
                if (i instanceof TypeInsnNode && i.getOpcode() == Opcodes.NEW && ours(((TypeInsnNode) i).desc)) {
                    if (made.add(((TypeInsnNode) i).desc)) whole(((TypeInsnNode) i).desc, false);
                } else if (i instanceof MethodInsnNode) {
                    MethodInsnNode x = (MethodInsnNode) i;
                    if (ours(x.owner)) called(x.owner, x.name, x.desc);
                    if (starts(x.owner, new String[] { "java/util/", "it/unimi/" }) && CHANGES.contains(x.name)) changes = true;
                    if (!stock && !wide && beside(x)) bad.add(at + " looks beside its chunk (" + x.owner.substring(x.owner.lastIndexOf('/') + 1) + "." + x.name + ") " + ShapeHash.ofMethod(bytes(c.name), m.name, m.desc));
                    if (!stock && !wide && x.name.startsWith("setBlock") && !x.owner.contains("/chunk/")) bad.add(at + " may write beside its chunk (" + x.owner + "." + x.name + ")");
                } else if (i instanceof InvokeDynamicInsnNode) {
                    for (Object a : ((InvokeDynamicInsnNode) i).bsmArgs) if (a instanceof Handle && ours(((Handle) a).getOwner())) called(((Handle) a).getOwner(), ((Handle) a).getName(), ((Handle) a).getDesc());
                } else if (i instanceof FieldInsnNode && !stock) {
                    FieldInsnNode f = (FieldInsnNode) i;
                    boolean put = f.getOpcode() == Opcodes.PUTFIELD || f.getOpcode() == Opcodes.PUTSTATIC, fixed = f.getOpcode() == Opcodes.GETSTATIC || f.getOpcode() == Opcodes.PUTSTATIC;
                    if (put && !once) { String what = at + " writes " + f.owner + "." + f.name + " " + ShapeHash.ofMethod(bytes(c.name), m.name, m.desc); if (fixed) bad.add(what); else if (!f.owner.startsWith(RULES)) unless.put(f.owner + " " + what, what); }
                    if (!put && container(f.desc)) held.add(f);
                    if (!put && fixed && f.desc.equals("Ljava/lang/ThreadLocal;")) perThread(f.owner);
                    else if (!put && fixed && f.desc.startsWith("L")) kept.add(f.desc.substring(1, f.desc.length() - 1));
                    if (!put && fixed && (f.desc.endsWith("util/RandomSource;") || f.desc.equals("Ljava/util/Random;"))) bad.add(at + " draws from the shared " + f.owner + "." + f.name);
                }
            }
            if (changes && !once && (m.access & Opcodes.ACC_SYNCHRONIZED) == 0) for (FieldInsnNode f : held) {
                String what = at + " changes " + f.owner + "." + f.name + " " + ShapeHash.ofMethod(bytes(c.name), m.name, m.desc);
                if (f.getOpcode() == Opcodes.GETSTATIC) bad.add(what);
                else if (f.owner.equals(SYSTEM) && f.desc.equals("Ljava/util/Map;")) lock.add(f.name);
                else if (!f.owner.startsWith(RULES)) unless.put(f.owner + " " + what, what);
            }
        }

        /** What a thread-local of this class starts with is each thread's own. */
        void perThread(String owner) {
            ClassNode c = node(owner);
            MethodNode m = c == null ? null : Hooks.method(c, "<clinit>", "()V");
            if (m == null) return;
            for (AbstractInsnNode i : m.instructions) {
                if (!(i instanceof MethodInsnNode) || !((MethodInsnNode) i).name.equals("withInitial") || !(i.getPrevious() instanceof InvokeDynamicInsnNode)) continue;
                Handle h = (Handle) ((InvokeDynamicInsnNode) i.getPrevious()).bsmArgs[1];
                if (h.getTag() == Opcodes.H_NEWINVOKESPECIAL) { made.add(h.getOwner()); continue; }
                MethodNode f = h.getOwner().equals(owner) ? Hooks.method(c, h.getName(), h.getDesc()) : null;
                if (f != null) for (AbstractInsnNode x : f.instructions) if (x.getOpcode() == Opcodes.NEW) made.add(((TypeInsnNode) x).desc);
            }
        }

        byte[] bytes(String name) { byte[] b = KEPT.get(name); return b != null ? b : Hooks.original(loader, name); }

        private static boolean merged(MethodNode m) {
            if (m.visibleAnnotations != null) for (AnnotationNode a : m.visibleAnnotations) if (a.desc.endsWith("/MixinMerged;")) return true;
            return false;
        }
    }
}
