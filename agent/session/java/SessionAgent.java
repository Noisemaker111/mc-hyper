// The recorded session's hooks in the game. The same agent runs on plain Java and beside the drop-in, listed after it, so the drop-in sees the game's own bytes.
import java.lang.instrument.*;
import java.lang.management.ManagementFactory;
import java.security.ProtectionDomain;
import java.util.*;
import org.objectweb.asm.*;
import org.objectweb.asm.commons.AdviceAdapter;

public final class SessionAgent implements ClassFileTransformer {
    static final String CORE = "java/util/SessionCore", MC = "net/minecraft/";
    /** Whole game methods, so both sides time the same work whatever runs inside them. */
    static final String[][] TIMED = {
        {"packet-compress", MC + "network/CompressionEncoder", "encode(Lio/netty/channel/ChannelHandlerContext;Lio/netty/buffer/ByteBuf;Lio/netty/buffer/ByteBuf;)V"},
        {"packet-decompress", MC + "network/CompressionDecoder", "decode(Lio/netty/channel/ChannelHandlerContext;Lio/netty/buffer/ByteBuf;Ljava/util/List;)V"},
        {"entity-tracking", MC + "server/level/ChunkMap", "tick()V"},
        {"entity-tracking", MC + "server/level/ChunkMap", "move(Lnet/minecraft/server/level/ServerPlayer;)V"},
        {"chunk-load", MC + "world/level/chunk/storage/RegionFileStorage", "read(Lnet/minecraft/world/level/ChunkPos;)Lnet/minecraft/nbt/CompoundTag;"},
        {"chunk-save", MC + "world/level/chunk/storage/RegionFileStorage", "write(Lnet/minecraft/world/level/ChunkPos;Lnet/minecraft/nbt/CompoundTag;)V"},
        {"lighting", MC + "world/level/lighting/LevelLightEngine", "runLightUpdates()I"},
        {"terrain", MC + "world/level/levelgen/NoiseBasedChunkGenerator", "doFill(*"},
        {"biomes", MC + "world/level/levelgen/NoiseBasedChunkGenerator", "doCreateBiomes(*"},
    };
    static final List<String> IDS = new ArrayList<>();
    static { for (String[] t : TIMED) if (!IDS.contains(t[0])) IDS.add(t[0]); }

    /** class, method prefix, hook at entry or null, hook at return or null */
    static final String[][] HOOKS = {
        {MC + "server/Main", "main(", "load", null},
        {"net/neoforged/fml/ModWorkManager", "parallelExecutor(", null, "wrapAsync"},
        {MC + "server/MinecraftServer", "runServer()V", "begin", null},
        {MC + "server/MinecraftServer", "tickServer(", "boundary", null},
        {MC + "server/MinecraftServer", "waitUntilNextTick()V", "wait", "waited"},
        {MC + "server/dedicated/DedicatedServer", "onServerExit()V", "end", null},
        {MC + "server/network/PlayerChunkSender", "sendChunk(", null, "sentChunk"},
        {MC + "Util", "getNanos()J", "nanos", null},
        {MC + "Util", "getMillis()J", "millis", null},
        {MC + "Util", "getEpochMillis()J", "epoch", null},
        {MC + "Util", "makeExecutor(", null, "wrap"},
        {MC + "Util", "makeIoExecutor(", null, "wrap"},
        {MC + "world/level/levelgen/RandomSupport", "generateUniqueSeed()J", "seed", null},
        {MC + "network/PacketEncoder", "encode(Lio/netty/channel/ChannelHandlerContext;Lnet/minecraft/network/protocol/Packet;Lio/netty/buffer/ByteBuf;)V", null, "sent"},
        {MC + "network/PacketDecoder", "decode(", null, "received"},
    };
    /** Only for `session.ts part`: every draw from the game's own generators and who asked, and what other threads post to the game. */
    static final String[] DRAWS = {MC + "world/level/levelgen/LegacyRandomSource", "next(I)I", "drawn", null}, POSTS = {MC + "util/thread/BlockableEventLoop", "tell(", "told", null};
    static final String[][] ALL = Integer.getInteger("session.trace", 0) > 0 ? append(append(HOOKS, DRAWS), POSTS) : HOOKS;
    static String[][] append(String[][] all, String[] one) { String[][] r = Arrays.copyOf(all, all.length + 1); r[all.length] = one; return r; }
    static final Set<String> todo = Collections.synchronizedSet(new TreeSet<>());

    /** Listed once before the drop-in as "watch": every native method of its bridge gets a counting wrapper, so the harness, not the drop-in, says what Blood ran. */
    static final class Watch implements ClassFileTransformer {
        static final String PREFIX = "session$native$";

        @Override public byte[] transform(Module m, ClassLoader l, String name, Class<?> was, ProtectionDomain d, byte[] bytes) {
            if (name == null || was != null || !name.startsWith("mchyper/")) return null;
            try {
                ClassReader r = new ClassReader(bytes);
                ClassWriter w = new ClassWriter(r, ClassWriter.COMPUTE_MAXS);
                boolean[] any = {false};
                r.accept(new ClassVisitor(Opcodes.ASM9, w) {
                    @Override public MethodVisitor visitMethod(int access, String n, String desc, String sig, String[] ex) {
                        if ((access & Opcodes.ACC_NATIVE) == 0) return super.visitMethod(access, n, desc, sig, ex);
                        if ((access & Opcodes.ACC_STATIC) == 0) throw new IllegalStateException(name + "." + n + " is not static");
                        any[0] = true;
                        MethodVisitor v = super.visitMethod(access & ~Opcodes.ACC_NATIVE, n, desc, sig, ex);
                        v.visitCode();
                        v.visitLdcInsn(name.substring(name.lastIndexOf('/') + 1) + "." + n);
                        v.visitMethodInsn(Opcodes.INVOKESTATIC, CORE, "entered", "(Ljava/lang/String;)V", false);
                        int at = 0;
                        for (Type t : Type.getArgumentTypes(desc)) { v.visitVarInsn(t.getOpcode(Opcodes.ILOAD), at); at += t.getSize(); }
                        v.visitMethodInsn(Opcodes.INVOKESTATIC, name, PREFIX + n, desc, false);
                        v.visitInsn(Type.getReturnType(desc).getOpcode(Opcodes.IRETURN));
                        v.visitMaxs(0, 0);
                        v.visitEnd();
                        return super.visitMethod(access, PREFIX + n, desc, sig, ex);
                    }
                }, 0);
                return any[0] ? w.toByteArray() : null;
            } catch (Throwable t) {
                t.printStackTrace();
                Runtime.getRuntime().halt(98);
                return null;
            }
        }
    }

    public static void premain(String args, Instrumentation inst) {
        if ("watch".equals(args)) {
            Watch w = new Watch();
            inst.addTransformer(w, true);
            inst.setNativeMethodPrefix(w, Watch.PREFIX);
            return;
        }
        com.sun.management.ThreadMXBean t = (com.sun.management.ThreadMXBean) ManagementFactory.getThreadMXBean();
        String[] ids = IDS.toArray(new String[0]);
        SessionCore.byName = Boolean.getBoolean("session.large");
        for (String[] f : TIMED) todo.add(f[1] + "." + f[2]);
        for (String[] h : ALL) todo.add(h[0] + "." + h[1]);
        SessionCore.meters(ids, t::getCurrentThreadCpuTime);
        SessionCore.cpuOf(t::getThreadCpuTime, ((com.sun.management.OperatingSystemMXBean) ManagementFactory.getOperatingSystemMXBean())::getProcessCpuTime);
        SessionCore.missing(() -> String.join(", ", todo));
        inst.addTransformer(new SessionAgent(), true);
    }

    @Override public byte[] transform(Module m, ClassLoader l, String name, Class<?> was, ProtectionDomain d, byte[] bytes) {
        if (name == null || l == null || l == ClassLoader.getPlatformClassLoader()) return null;
        for (String skip : NOT_HASHED) if (name.startsWith(skip)) return null;
        boolean ours = false;
        for (String[] t : TIMED) ours |= t[1].equals(name);
        for (String[] h : ALL) ours |= h[0].equals(name);
        try {
            ClassReader r = new ClassReader(bytes);
            ClassWriter w = new ClassWriter(r, ours ? ClassWriter.COMPUTE_MAXS : 0);
            Hashed h = new Hashed(ours ? new Visitor(w, name) : w);
            r.accept(h, ours ? ClassReader.EXPAND_FRAMES : 0);
            return ours || h.changed ? w.toByteArray() : null;
        } catch (Throwable t) {
            t.printStackTrace();
            Runtime.getRuntime().halt(98);
            return null;
        }
    }

    static boolean fits(String rule, String method) { return rule.endsWith("*") || rule.endsWith("(") ? method.startsWith(rule.replace("*", "")) : method.equals(rule); }

    /** ASM and the launcher's own classes load before or beside the game; the drop-in's are left as shipped. */
    static final String[] NOT_HASHED = {"session/asm/", "org/objectweb/asm/", "cpw/mods/bootstraplauncher/", "cpw/mods/cl/", "cpw/mods/util/", "mchyper/", "SessionAgent"};

    /** These time real waits (sockets, log files), so they keep the real clock. */
    static final String[] REAL_CLOCK = {"io/netty/", "org/apache/", "com/google/", "com/electronwill/", "it/unimi/"};

    /** Mods' own thread pools that read or change the game (of the 40 the 218 mods make, the rest are screens, downloads and files): their work queues with the game's own. */
    static final Set<String> OWN_POOLS = Set.of(
        "org/cyclops/integrateddynamics/core/network/IngredientObserver", "org/cyclops/cyclopscore/ingredient/collection/IngredientMapMultiClassified", "org/cyclops/cyclopscore/ingredient/collection/IngredientCollectionMultiClassified",
        "appeng/me/service/CraftingService", "net/mehvahdjukaar/supplementaries/common/block/tiles/BlockGeneratorBlockTile", "com/telepathicgrunt/the_bumblezone/utils/ThreadExecutor",
        "com/finndog/moogs_structures/utils/AsyncLocator", "com/github/jarva/arsadditions/server/util/AsyncLocator", "com/telepathicgrunt/repurposedstructures/utils/AsyncLocator");

    /** Repeatable identity hashes and clocks: classes that would inherit Object.hashCode count their objects, and System.identityHashCode asks them. */
    static final class Hashed extends ClassVisitor {
        static final String HASH = "java/util/SessionHash", COUNTED = HASH + "$Counted", FIELD = "session$hash";
        String owner;
        boolean root, own, changed, key, library;
        Hashed(ClassVisitor v) { super(Opcodes.ASM9, v); }

        @Override public void visit(int version, int access, String name, String sig, String superName, String[] itf) {
            owner = name;
            for (String l : REAL_CLOCK) library |= name.startsWith(l);
            key = name.equals(MC + "resources/ResourceKey");
            boolean record = "java/lang/Record".equals(superName);
            own = record; // its hash is its contents; only the identity hash is added
            root = (record || "java/lang/Object".equals(superName)) && (access & (Opcodes.ACC_INTERFACE | Opcodes.ACC_MODULE)) == 0;
            if (root) {
                changed = true;
                itf = Arrays.copyOf(itf, itf.length + 1);
                itf[itf.length - 1] = COUNTED;
                if (sig != null) sig += "L" + COUNTED + ";";
            }
            super.visit(version, access, name, sig, superName, itf);
        }

        @Override public MethodVisitor visitMethod(int access, String name, String desc, String sig, String[] ex) {
            if (name.equals("hashCode") && desc.equals("()I")) own = true;
            return new MethodVisitor(Opcodes.ASM9, super.visitMethod(access, name, desc, sig, ex)) {
                @Override public void visitMethodInsn(int op, String o, String n, String d, boolean itf) {
                    if (o.equals("java/lang/System") && n.equals("identityHashCode")) { changed = true; o = HASH; n = "of"; }
                    else if (o.equals("java/lang/System") && !library && (n.equals("nanoTime") || n.equals("currentTimeMillis"))) {
                        changed = true;
                        o = CORE;
                        n = n.equals("nanoTime") ? "wallNanos" : "wallMillis";
                    }
                    else if (o.equals("java/util/concurrent/ThreadLocalRandom") && !library && n.equals("current")) { changed = true; o = CORE; n = "local"; }
                    else if (root && op == Opcodes.INVOKESPECIAL && o.equals("java/lang/Object") && n.equals("hashCode")) { op = Opcodes.INVOKEVIRTUAL; o = owner; n = FIELD; }
                    if (o.equals("java/util/Timer") && n.equals("scheduleAtFixedRate") && owner.equals("hellfirepvp/observerlib/common/data/WorldCacheIOThread")) {
                        changed = true;
                        super.visitMethodInsn(Opcodes.INVOKESTATIC, CORE, "never", "(Ljava/util/Timer;Ljava/util/TimerTask;JJ)V", false);
                        return;
                    }
                    super.visitMethodInsn(op, o, n, d, itf);
                    if (o.equals("java/util/concurrent/Executors") && d.endsWith(")Ljava/util/concurrent/ExecutorService;") && OWN_POOLS.contains(owner)) {
                        changed = true;
                        super.visitMethodInsn(Opcodes.INVOKESTATIC, CORE, "wrap", "(Ljava/util/concurrent/ExecutorService;)Ljava/util/concurrent/ExecutorService;", false);
                    }
                }
            };
        }

        @Override public void visitEnd() {
            if (root) {
                super.visitField(Opcodes.ACC_PRIVATE | Opcodes.ACC_TRANSIENT | Opcodes.ACC_SYNTHETIC, FIELD, "I", null, null).visitEnd();
                MethodVisitor m = super.visitMethod(Opcodes.ACC_PUBLIC | Opcodes.ACC_SYNTHETIC, FIELD, "()I", null, null);
                m.visitCode();
                m.visitVarInsn(Opcodes.ALOAD, 0);
                m.visitVarInsn(Opcodes.ALOAD, 0);
                m.visitFieldInsn(Opcodes.GETFIELD, owner, FIELD, "I");
                m.visitVarInsn(Opcodes.ALOAD, 0);
                m.visitMethodInsn(Opcodes.INVOKESTATIC, HASH, key ? "text" : "count", "(ILjava/lang/Object;)I", false);
                m.visitInsn(Opcodes.DUP_X1);
                m.visitFieldInsn(Opcodes.PUTFIELD, owner, FIELD, "I");
                m.visitInsn(Opcodes.IRETURN);
                m.visitMaxs(3, 1);
                m.visitEnd();
                if (!own) {
                    m = super.visitMethod(Opcodes.ACC_PUBLIC, "hashCode", "()I", null, null);
                    m.visitCode();
                    m.visitVarInsn(Opcodes.ALOAD, 0);
                    m.visitMethodInsn(Opcodes.INVOKEVIRTUAL, owner, FIELD, "()I", false);
                    m.visitInsn(Opcodes.IRETURN);
                    m.visitMaxs(1, 1);
                    m.visitEnd();
                }
            }
            super.visitEnd();
        }
    }

    static final class Visitor extends ClassVisitor {
        final String owner;
        Visitor(ClassVisitor v, String owner) { super(Opcodes.ASM9, v); this.owner = owner; }

        @Override public MethodVisitor visitMethod(int access, String name, String desc, String sig, String[] ex) {
            MethodVisitor v = super.visitMethod(access, name, desc, sig, ex);
            if ((access & (Opcodes.ACC_SYNTHETIC | Opcodes.ACC_ABSTRACT)) != 0) return v;
            for (int i = 0; i < TIMED.length; i++) if (TIMED[i][1].equals(owner) && fits(TIMED[i][2], name + desc)) {
                todo.remove(owner + "." + TIMED[i][2]);
                v = new Timed(v, access, name, desc, IDS.indexOf(TIMED[i][0]));
            }
            for (String[] h : ALL) if (h[0].equals(owner) && fits(h[1], name + desc)) {
                todo.remove(owner + "." + h[1]);
                v = new Hook(v, access, name, desc, h[2], h[3]);
            }
            return v;
        }
    }

    static final class Timed extends AdviceAdapter {
        final int family;
        Timed(MethodVisitor v, int access, String name, String desc, int family) { super(Opcodes.ASM9, v, access, name, desc); this.family = family; }
        @Override protected void onMethodEnter() { push(family); super.visitMethodInsn(INVOKESTATIC, CORE, "enter", "(I)V", false); }
        @Override protected void onMethodExit(int op) { push(family); super.visitMethodInsn(INVOKESTATIC, CORE, "exit", "(I)V", false); }
    }

    static final class Hook extends AdviceAdapter {
        final String in, out;
        Hook(MethodVisitor v, int access, String name, String desc, String in, String out) { super(Opcodes.ASM9, v, access, name, desc); this.in = in; this.out = out; }

        void core(String name, String desc) { super.visitMethodInsn(INVOKESTATIC, CORE, name, desc, false); }

        @Override protected void onMethodEnter() {
            if (in == null) return;
            switch (in) {
                case "load": case "begin": core(in, "()V"); break;
                case "boundary": loadThis(); core("boundary", "(Ljava/lang/Object;)V"); break;
                case "told": loadArg(0); core("told", "(Ljava/lang/Object;)V"); break;
                case "drawn": loadThis(); core("drawn", "(Ljava/lang/Object;)V"); break;
                case "wait": push(true); core("waiting", "(Z)V"); break;
                case "end": core("end", "()V"); break;
                default: { // a replaced clock or seed: the game's own before the session
                    Label own = new Label();
                    core("on", "()Z");
                    ifZCmp(EQ, own);
                    core(in, "()J");
                    super.visitInsn(LRETURN);
                    mark(own);
                    super.visitFrame(F_NEW, 0, null, 0, null);
                }
            }
        }

        @Override protected void onMethodExit(int op) {
            if (out == null || op == ATHROW) return;
            switch (out) {
                case "waited": push(false); core("waiting", "(Z)V"); break;
                case "wrapAsync": core("wrapAsync", "(Ljava/util/concurrent/Executor;)Ljava/util/concurrent/Executor;"); break;
                case "wrap": core("wrap", "(Ljava/util/concurrent/ExecutorService;)Ljava/util/concurrent/ExecutorService;"); break;
                default: core(out, "()V");
            }
        }
    }
}
