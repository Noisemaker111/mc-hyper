// Family "chunk-tick.walk": a level's walk over its ticking chunks, natural spawning's rolls and the picks of random ticks, in Blood (src/game/.../HyperTick, bridge/Ticks,
// blood-dropin/ticks.blood). All the code the walk stands in for must be the game's own, but for hooks that were read; every change of what it reads is reported as it is made.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Ticks;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class TickPatch extends FamilyPatch implements Opcodes {
    private static final String N = "net/minecraft/", S = N + "server/level/", L = N + "world/level/", CACHE = S + "ServerChunkCache", TICK = S + "HyperTick", BRIDGE = "mchyper/bridge/Ticks", CONTAINER = L + "chunk/PalettedContainer", SECTION = L + "chunk/LevelChunkSection",
        SPAWNER = L + "NaturalSpawner", STATE = SPAWNER + "$SpawnState", HEIGHTS = L + "levelgen/Heightmap", ACCESS = L + "chunk/ChunkAccess", MAP = S + "ChunkMap", OBJ = "Ljava/lang/Object;";
    /** Methods a mod may have hooks in, when each was read (known-hooks.txt). Of the spawner's only the start matters: past the first block it looks at, the game's own runs. */
    private static final Set<String> HOOKED = new HashSet<String>(Arrays.asList("tickChunk", "spawnCategoryForPosition", "anyPlayerCloseEnoughForSpawning"));

    /** Class to the methods that must be the game's own, "name descriptor hash", ";;" between them. */
    private static final Map<String, String> SHAPES = new HashMap<String, String>();
    static {
        SHAPES.put("net/minecraft/server/level/ServerChunkCache", "tickChunks ()V cb341cf8ededa867");
        SHAPES.put("net/minecraft/server/level/ServerLevel", "tickChunk (Lnet/minecraft/world/level/chunk/LevelChunk;I)V 4ac0d98cdbd7ccf3;;isNaturalSpawningAllowed (Lnet/minecraft/world/level/ChunkPos;)Z 4830ae08c5d82ad0;;shouldTickBlocksAt (J)Z 58ca55a84a03d152");
        SHAPES.put("net/minecraft/server/level/DistanceManager", "inBlockTickingRange (J)Z 5d4fef92fa5c0bb4;;hasPlayersNearby (J)Z 3b7597c88fbff5ef;;shouldForceTicks (J)Z 979f1000c212f2f6;;addTicket (JLnet/minecraft/server/level/Ticket;)V 39a7093b771ebad9;;removeTicket (JLnet/minecraft/server/level/Ticket;)V ad759f61ed36c036");
        SHAPES.put("net/minecraft/server/level/DistanceManager$FixedPlayerDistanceChunkTracker", "setLevel (JI)V efac044b406c9d91");
        SHAPES.put("net/minecraft/server/level/TickingTracker", "setLevel (JI)V 89d7b25dfc678e27;;getLevel (J)I b1cad9d94b59991e");
        SHAPES.put("net/minecraft/server/level/ChunkMap", "anyPlayerCloseEnoughForSpawning (Lnet/minecraft/world/level/ChunkPos;)Z 542c8539923a5e49;;playerIsCloseEnoughForSpawning (Lnet/minecraft/server/level/ServerPlayer;Lnet/minecraft/world/level/ChunkPos;)Z 21a3e2f6ed510eae;;euclideanDistanceSquared (Lnet/minecraft/world/level/ChunkPos;Lnet/minecraft/world/entity/Entity;)D af58402a7ec71f0b;;getPlayersCloseForSpawning (Lnet/minecraft/world/level/ChunkPos;)Ljava/util/List; f1c8d31347dd8b84;;getChunks ()Ljava/lang/Iterable; 3613c6812b40918e");
        SHAPES.put("net/minecraft/server/level/ChunkHolder", "getTickingChunk ()Lnet/minecraft/world/level/chunk/LevelChunk; c6a2346cf1cb35d6;;getTickingChunkFuture ()Ljava/util/concurrent/CompletableFuture; d58ea27c8bca7ecb");
        SHAPES.put("net/minecraft/world/level/NaturalSpawner", "spawnForChunk (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/level/chunk/LevelChunk;Lnet/minecraft/world/level/NaturalSpawner$SpawnState;ZZZ)V 2b5de74882d7070e;;spawnCategoryForChunk (Lnet/minecraft/world/entity/MobCategory;Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/level/chunk/LevelChunk;Lnet/minecraft/world/level/NaturalSpawner$SpawnPredicate;Lnet/minecraft/world/level/NaturalSpawner$AfterSpawnCallback;)V 2291580e31a84ecc;;getRandomPosWithin (Lnet/minecraft/world/level/Level;Lnet/minecraft/world/level/chunk/LevelChunk;)Lnet/minecraft/core/BlockPos; 2338d45ccccf2732;;spawnCategoryForPosition (Lnet/minecraft/world/entity/MobCategory;Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/level/chunk/ChunkAccess;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/NaturalSpawner$SpawnPredicate;Lnet/minecraft/world/level/NaturalSpawner$AfterSpawnCallback;)V b4537218511cf0fd");
        SHAPES.put("net/minecraft/world/level/NaturalSpawner$SpawnState", "canSpawnForCategory (Lnet/minecraft/world/entity/MobCategory;Lnet/minecraft/world/level/ChunkPos;)Z 0e7ac77ad28d9438");
        SHAPES.put("net/minecraft/world/level/LocalMobCapCalculator", "canSpawn (Lnet/minecraft/world/entity/MobCategory;Lnet/minecraft/world/level/ChunkPos;)Z 1c8f1965d55cf893;;getPlayersNear (Lnet/minecraft/world/level/ChunkPos;)Ljava/util/List; 60dd4ce4918a02ed");
        SHAPES.put("net/minecraft/world/level/LocalMobCapCalculator$MobCounts", "canSpawn (Lnet/minecraft/world/entity/MobCategory;)Z 3f3f668c20876b42");
        SHAPES.put("net/minecraft/world/level/Level", "getBlockRandomPos (IIII)Lnet/minecraft/core/BlockPos; cf37ffd3b064f55d");
        SHAPES.put("net/minecraft/world/level/chunk/LevelChunkSection", "setBlockState (IIILnet/minecraft/world/level/block/state/BlockState;Z)Lnet/minecraft/world/level/block/state/BlockState; 8dfbf9d4f79d260b;;recalcBlockCounts ()V 65f720aff9a50a5e;;isRandomlyTicking ()Z 2023599c64936463;;isRandomlyTickingBlocks ()Z e7ddb5444620f3b1;;isRandomlyTickingFluids ()Z 1996a4f730039b90");
        SHAPES.put("net/minecraft/world/level/chunk/LevelChunk", "getBlockState (Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/state/BlockState; ef8784e9306dc071");
        SHAPES.put("net/minecraft/world/level/chunk/ChunkAccess", "getHeight (Lnet/minecraft/world/level/levelgen/Heightmap$Types;II)I afdf2750396ccff8");
        SHAPES.put("net/minecraft/world/level/chunk/PalettedContainer", "");
        SHAPES.put("net/minecraft/world/level/levelgen/Heightmap", "setHeight (III)V 12807dd74ea96b58;;setRawData (Lnet/minecraft/world/level/chunk/ChunkAccess;Lnet/minecraft/world/level/levelgen/Heightmap$Types;[J)V 1e4e509a5cf0bb8c;;getFirstAvailable (II)I dc0f3ade33a79b42;;getFirstAvailable (I)I 9eddf0998fa23754;;getIndex (II)I 44bf49c760c4a44a");
        SHAPES.put("net/minecraft/world/level/levelgen/LegacyRandomSource", "next (I)I b7a9f920d9305806");
        SHAPES.put("net/minecraft/world/level/levelgen/BitRandomSource", "nextInt (I)I 28e5e79130ed009e");
        SHAPES.put("net/minecraft/world/level/border/WorldBorder", "isWithinBounds (Lnet/minecraft/world/level/ChunkPos;)Z c324bcd3516974c6;;isWithinBounds (DD)Z 2e289e8e2d504692;;isWithinBounds (DDD)Z 069c25200f400b73");
        SHAPES.put("net/minecraft/world/level/entity/PersistentEntitySectionManager", "canPositionTick (Lnet/minecraft/world/level/ChunkPos;)Z feb040024de6995e;;updateChunkStatus (Lnet/minecraft/world/level/ChunkPos;Lnet/minecraft/world/level/entity/Visibility;)V d49bb96542c0e3ec");
        SHAPES.put("net/minecraft/util/Mth", "randomBetweenInclusive (Lnet/minecraft/util/RandomSource;II)I 10778bff6f321acb");
        SHAPES.put("net/minecraft/Util", "shuffle (Ljava/util/List;Lnet/minecraft/util/RandomSource;)V 379f87ba4c6fa872");
        Ticks.PART.needed = SHAPES.size();
        SHAPES.put(L + "block/state/BlockBehaviour$BlockStateBase", ""); // these only have a field made visible
        SHAPES.put(L + "block/state/BlockBehaviour$Properties", "");
        Ticks.PART.needed += 2;
    }

    @Override public String id() { return Ticks.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            ClassNode c = Hooks.node(in);
            String[] pins = SHAPES.get(name).isEmpty() ? new String[0] : SHAPES.get(name).split(";;(?=\\w)");
            for (String one : pins) {
                String[] p = one.split(" ");
                String is = ShapeHash.ofMethod(in, p[0], p[1]);
                if (p[2].equals(is)) continue;
                byte[] jar = HOOKED.contains(p[0]) ? Hooks.original(loader, name) : null;
                if (jar == null || !p[2].equals(ShapeHash.ofMethod(jar, p[0], p[1]))) throw new Exception(p[0] + " is not the code the walk was ported from (" + is + ")");
                ClassNode now = c, stock = Hooks.node(jar);
                if (p[0].equals("spawnCategoryForPosition")) { now = start(Hooks.node(in), p[0], p[1]); stock = start(stock, p[0], p[1]); }
                String why = Hooks.check(in, now, stock, p[0], p[1], false);
                if (!why.isEmpty()) throw new Exception(why);
                if (p[0].startsWith("any")) Ticks.asks = true;
            }
            String how = patch(c, name);
            Ticks.PART.proved(name);
            if (how.isEmpty()) return new ZipSwap.Result(in, "shape proved unchanged");
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), how);
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Ticks.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }

    /** The method up to its first look at a block's conducting. */
    private static ClassNode start(ClassNode c, String name, String desc) throws Exception {
        MethodNode m = Hooks.method(c, name, desc);
        boolean past = false;
        for (AbstractInsnNode i : m.instructions.toArray()) {
            if (past) m.instructions.remove(i);
            else past = i instanceof MethodInsnNode && ((MethodInsnNode) i).name.equals("isRedstoneConductor");
        }
        if (!past) throw new Exception(name + " looks at no block");
        return c;
    }

    private static String patch(ClassNode c, String name) throws Exception {
        if (name.equals(CACHE)) {
            field(c, "mchyper$tick", OBJ);
            show(c, "distanceManager", "lastInhabitedUpdate", "spawnEnemies", "spawnFriendlies", "lastSpawnState");
            call(c, "getFullChunk", "(JLjava/util/function/Consumer;)V", "mchyper$full");
            MethodNode m = Hooks.method(c, "tickChunks", "()V");
            InsnList l = new InsnList();
            LabelNode go = new LabelNode();
            l.add(new FieldInsnNode(GETSTATIC, BRIDGE, "PART", "Lmchyper/bridge/Around$Part;"));
            l.add(new MethodInsnNode(INVOKEVIRTUAL, "mchyper/bridge/Around$Part", "on", "()Z", false));
            l.add(new JumpInsnNode(IFEQ, go));
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new MethodInsnNode(INVOKESTATIC, TICK, "run", "(L" + CACHE + ";)Z", false));
            l.add(new JumpInsnNode(IFEQ, go));
            l.add(new InsnNode(RETURN));
            AroundPatch.first(m, l, go);
            AroundPatch.define(c, "HyperTick$Fill HyperTick$1 HyperTick", null);
            return "Blood walks the ticking chunks, rolls spawns and picks blocks; shadow-verified at run time";
        }
        if (name.equals(CONTAINER)) return container(c);
        if (name.equals(SECTION)) {
            int n = 0;
            for (MethodNode m : c.methods) {
                boolean counts = false;
                for (AbstractInsnNode i : m.instructions) counts |= i.getOpcode() == PUTFIELD && ((FieldInsnNode) i).name.startsWith("ticking");
                if (!counts || m.name.equals("<init>")) continue;
                for (AbstractInsnNode i : m.instructions.toArray()) if (i.getOpcode() == RETURN || i.getOpcode() == ARETURN) {
                    InsnList l = new InsnList();
                    l.add(new VarInsnNode(ALOAD, 0));
                    l.add(new FieldInsnNode(GETFIELD, SECTION, "states", "L" + CONTAINER + ";"));
                    l.add(new FieldInsnNode(GETFIELD, CONTAINER, "mchyper$tick", "I"));
                    l.add(new VarInsnNode(ALOAD, 0));
                    l.add(new MethodInsnNode(INVOKEVIRTUAL, SECTION, "isRandomlyTicking", "()Z", false));
                    l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "counted", "(IZ)V", false));
                    m.instructions.insertBefore(i, l);
                    n++;
                }
            }
            if (n == 0) throw new Exception("nothing counts the blocks that tick");
            return "whether a section ticks is reported";
        }
        if (name.equals(HEIGHTS)) {
            field(c, "mchyper$row", "I");
            for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions) if (i instanceof MethodInsnNode && ((MethodInsnNode) i).owner.equals(N + "util/BitStorage")) {
                String n = ((MethodInsnNode) i).name;
                if (!n.equals("get") && !(n.equals("set") && m.name.equals("setHeight")) && !n.equals("getRaw")) throw new Exception(m.name + " writes heights itself");
            }
            InsnList l = new InsnList();
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new FieldInsnNode(GETFIELD, HEIGHTS, "mchyper$row", "I"));
            for (int k = 1; k < 4; k++) l.add(new VarInsnNode(ILOAD, k));
            l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "height", "(IIII)V", false));
            before(Hooks.method(c, "setHeight", "(III)V"), l);
            int whole = 0;
            for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions.toArray()) if (i instanceof MethodInsnNode && ((MethodInsnNode) i).name.equals("arraycopy")) { // read in whole
                l = new InsnList();
                l.add(new VarInsnNode(ALOAD, 0));
                l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "reread", "(" + OBJ + ")V", false));
                m.instructions.insert(i, l);
                whole++;
            }
            if (whole != 1) throw new Exception("heights are read in whole " + whole + " times");
            return "column heights are reported";
        }
        if (name.equals(ACCESS)) {
            field(c, "mchyper$row", "I");
            int n = 0;
            for (MethodNode m : c.methods) if (m.name.endsWith("scheduleRandomTick")) { // a mod's list of blocks to tick with the chunk: its hook in tickChunk empties it
                InsnList l = new InsnList();
                l.add(new VarInsnNode(ALOAD, 0));
                l.add(new FieldInsnNode(GETFIELD, ACCESS, "mchyper$row", "I"));
                l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "wants", "(I)V", false));
                before(m, l);
                n++;
            }
            return n == 0 ? "a chunk knows its row" : "a chunk knows its row, and what " + n + " mods leave it to tick is reported";
        }
        if (name.equals(MAP)) { show(c, "visibleChunkMap", "playerMap"); return "its chunks and players can be read"; }
        if (name.equals(S + "ChunkHolder")) {
            int n = 0;
            for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions.toArray()) if (i.getOpcode() == PUTFIELD && ((FieldInsnNode) i).name.equals("tickingChunkFuture")) { m.instructions.insert(i, new MethodInsnNode(INVOKESTATIC, BRIDGE, "listed", "()V", false)); n++; }
            if (n == 0) throw new Exception("nothing starts a chunk ticking");
            return "chunks that start or stop ticking are reported";
        }
        if (name.equals(S + "DistanceManager") || name.equals(S + "DistanceManager$FixedPlayerDistanceChunkTracker") || name.equals(S + "TickingTracker") || name.equals(L + "entity/PersistentEntitySectionManager")) {
            for (MethodNode m : c.methods) if (m.name.equals("setLevel") || m.name.equals("updateChunkStatus") || (m.name.equals("addTicket") || m.name.equals("removeTicket")) && m.desc.startsWith("(J")) {
                InsnList l = new InsnList();
                if (m.name.endsWith("Ticket")) { l.add(new VarInsnNode(ALOAD, 3)); l.add(new MethodInsnNode(INVOKEVIRTUAL, S + "Ticket", "isForceTicks", "()Z", false)); }
                if (m.desc.startsWith("(J")) l.add(new VarInsnNode(LLOAD, 1));
                else if (m.desc.contains("Visibility;")) { l.add(new VarInsnNode(ALOAD, 1)); l.add(new MethodInsnNode(INVOKEVIRTUAL, L + "ChunkPos", "toLong", "()J", false)); }
                else continue; // hands on to the other
                l.add(m.name.endsWith("Ticket") ? new MethodInsnNode(INVOKESTATIC, BRIDGE, "ticket", "(ZJ)V", false) : new MethodInsnNode(INVOKESTATIC, BRIDGE, "gate", "(J)V", false));
                m.instructions.insert(l); // read only once the change is made
            }
            return "changes of where things tick are reported";
        }
        if (name.equals(SPAWNER)) { show(c, "MAGIC_NUMBER", "SPAWNING_CATEGORIES"); return "its constants can be read"; }
        if (name.equals(STATE)) {
            show(c, "spawnableChunkCount", "mobCategoryCounts", "localMobCapCalculator");
            for (MethodNode m : new ArrayList<MethodNode>(c.methods)) if (m.name.equals("canSpawn") || m.name.equals("afterSpawn")) call(c, m.name, m.desc, m.name.equals("canSpawn") ? "mchyper$may" : "mchyper$spawned");
            open(Hooks.method(c, "canSpawnForCategory", "(L" + N + "world/entity/MobCategory;L" + L + "ChunkPos;)Z"));
            return "its counts can be read";
        }
        if (name.equals(L + "LocalMobCapCalculator")) { show(c, "playerMobCounts"); return "its counts can be read"; }
        if (name.equals(L + "LocalMobCapCalculator$MobCounts")) { c.access |= ACC_PUBLIC; show(c, "counts"); return "its counts can be read"; }
        if (name.equals(L + "Level")) { show(c, "randValue"); return "its block picker can be read"; }
        if (name.equals(L + "levelgen/LegacyRandomSource")) { show(c, "seed"); return "its seed can be read"; }
        if (name.contains("BlockBehaviour$")) {
            show(c, "isRedstoneConductor");
            return "its conducting can be read";
        }
        return "";
    }

    private static String container(ClassNode c) throws Exception {
        String data = CONTAINER + "$Data";
        field(c, "mchyper$tick", "I");
        int stores = 0;
        for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions.toArray()) {
            boolean stored = i instanceof MethodInsnNode && ((MethodInsnNode) i).owner.equals("mchyper/bridge/Collide") && ((MethodInsnNode) i).name.equals("stored"); // patch/CollidePatch found where blocks are stored
            boolean emptied = i.getOpcode() == PUTFIELD && ((FieldInsnNode) i).name.equals("mchyper$slot");
            if (!stored && !emptied) continue;
            InsnList l = new InsnList();
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new FieldInsnNode(GETFIELD, CONTAINER, "mchyper$tick", "I"));
            if (stored) { l.add(new VarInsnNode(ILOAD, 1)); l.add(new VarInsnNode(ALOAD, 2)); stores++; }
            l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, stored ? "stored" : "replaced", stored ? "(II" + OBJ + ")V" : "(I)V", false));
            m.instructions.insert(i, l);
        }
        if (stores == 0) throw new Exception("where blocks are stored is not known");
        for (String[] p : new String[][] { { "storage", "L" + N + "util/BitStorage;" }, { "palette", "L" + L + "chunk/Palette;" } }) {
            MethodNode m = new MethodNode(ACC_PUBLIC | ACC_SYNTHETIC, "mchyper$" + p[0], "()" + p[1], null, null);
            m.visitVarInsn(ALOAD, 0);
            m.visitFieldInsn(GETFIELD, CONTAINER, "data", "L" + data + ";");
            m.visitMethodInsn(INVOKEVIRTUAL, data, p[0], "()" + p[1], false);
            m.visitInsn(ARETURN);
            c.methods.add(m);
        }
        return "block writes keep the walk's maps current";
    }

    // ---- small pieces ----

    private static void field(ClassNode c, String name, String desc) { c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, name, desc, null, null)); }

    private static void show(ClassNode c, String... names) throws Exception {
        int n = 0;
        for (FieldNode f : c.fields) if (Arrays.asList(names).contains(f.name)) { f.access = f.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC; n++; }
        if (n != names.length) throw new Exception("lacks one of " + Arrays.toString(names));
    }

    private static void open(MethodNode m) { m.access = m.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC; }

    /** A public way to a private method. */
    private static void call(ClassNode c, String name, String desc, String as) throws Exception {
        if (Hooks.method(c, name, desc) == null) throw new Exception("lacks " + name);
        MethodNode m = new MethodNode(ACC_PUBLIC | ACC_SYNTHETIC, as, desc, null, null);
        AroundPatch.args(m.instructions, m);
        m.instructions.add(new MethodInsnNode(INVOKESPECIAL, c.name, name, desc, false));
        m.instructions.add(new InsnNode(Type.getReturnType(desc).getOpcode(IRETURN)));
        c.methods.add(m);
    }

    /** Puts code before every return; it leaves the stack as it was. */
    private static void before(MethodNode m, InsnList l) {
        for (AbstractInsnNode i : m.instructions.toArray()) if (i.getOpcode() >= IRETURN && i.getOpcode() <= RETURN) {
            InsnList copy = new InsnList();
            Map<LabelNode, LabelNode> none = new HashMap<LabelNode, LabelNode>();
            for (AbstractInsnNode x : l) copy.add(x.clone(none));
            m.instructions.insertBefore(i, copy);
        }
    }
}
