// Writes the java.base classes whose behaviour depends on the moment they run (clocks, time-seeded randomness, hash salts, identity hashes, parking) into a --patch-module folder.
import java.io.*;
import java.nio.file.*;
import java.util.function.*;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class PatchBase {
    static final String CORE = "java/util/SessionCore", HASH = "java/util/SessionHash";
    static Path out;

    public static void main(String[] a) throws Exception {
        out = Paths.get(a[0]);
        patch("java/util/ImmutableCollections", c -> swap(c, "<clinit>", "java/lang/System", "nanoTime", new LdcInsnNode(0x5EED_5A17L)));
        patch("java/util/Random", c -> {
            swap(c, "<init>", "java/lang/System", "nanoTime", new InsnNode(Opcodes.LCONST_0));
            swap(c, "<init>", "java/util/Random", "seedUniquifier", call("seed", "()J"));
        });
        patch("java/util/UUID", c -> {
            InsnList l = new InsnList();
            LabelNode own = new LabelNode();
            l.add(call("uuid", "()Ljava/util/UUID;")); l.add(new InsnNode(Opcodes.DUP)); l.add(new JumpInsnNode(Opcodes.IFNULL, own));
            l.add(new InsnNode(Opcodes.ARETURN)); l.add(own); l.add(new InsnNode(Opcodes.POP));
            method(c, "randomUUID").instructions.insert(l);
        });
        patch("java/time/Clock", c -> {
            InsnList l = new InsnList();
            LabelNode own = new LabelNode();
            l.add(call("on", "()Z")); l.add(new JumpInsnNode(Opcodes.IFEQ, own)); l.add(call("epoch", "()J"));
            l.add(new MethodInsnNode(Opcodes.INVOKESTATIC, "java/time/Instant", "ofEpochMilli", "(J)Ljava/time/Instant;", false));
            l.add(new InsnNode(Opcodes.ARETURN)); l.add(own);
            method(c, "currentInstant").instructions.insert(l);
        });
        patch("java/util/Date", c -> swap(c, "<init>", "java/lang/System", "currentTimeMillis", call("wallMillis", "()J")));
        patch("java/util/GregorianCalendar", c -> swap(c, "<init>", "java/lang/System", "currentTimeMillis", call("wallMillis", "()J")));
        patch("java/lang/Enum", c -> swap(c, "hashCode", "java/lang/System", "identityHashCode", new MethodInsnNode(Opcodes.INVOKESTATIC, HASH, "named", "(Ljava/lang/Enum;)I", false)));
        patch("java/util/IdentityHashMap", c -> swap(c, "hash", "java/lang/System", "identityHashCode", new MethodInsnNode(Opcodes.INVOKESTATIC, HASH, "of", "(Ljava/lang/Object;)I", false)));
        patch("java/lang/Class", c -> {
            // HotSpot lists methods by where their names lie in memory, and NeoForge registers event handlers in that order.
            for (AbstractInsnNode i : method(c, "privateGetDeclaredMethods").instructions.toArray())
                if (i instanceof MethodInsnNode m && m.name.equals("getDeclaredMethods0")) method(c, "privateGetDeclaredMethods").instructions.insert(i, call("ordered", "([Ljava/lang/reflect/Method;)[Ljava/lang/reflect/Method;"));
            MethodVisitor m = c.visitMethod(Opcodes.ACC_PUBLIC, "hashCode", "()I", null, null);
            m.visitCode();
            m.visitVarInsn(Opcodes.ALOAD, 0);
            m.visitMethodInsn(Opcodes.INVOKEVIRTUAL, "java/lang/Class", "getName", "()Ljava/lang/String;", false);
            m.visitMethodInsn(Opcodes.INVOKESTATIC, HASH, "name", "(Ljava/lang/String;)I", false);
            m.visitInsn(Opcodes.IRETURN);
            m.visitMaxs(1, 1);
            m.visitEnd();
        });
        patch("java/util/concurrent/locks/LockSupport", c -> {
            int n = 0;
            for (MethodNode m : c.methods) if (m.name.startsWith("park")) {
                InsnList l = new InsnList();
                LabelNode go = new LabelNode();
                l.add(m.desc.startsWith("(Ljava/lang/Object;") ? new VarInsnNode(Opcodes.ALOAD, 0) : new InsnNode(Opcodes.ACONST_NULL));
                l.add(call("parked", "(Ljava/lang/Object;)Z")); l.add(new JumpInsnNode(Opcodes.IFEQ, go)); l.add(new InsnNode(Opcodes.RETURN)); l.add(go);
                m.instructions.insert(l);
                n++;
            }
            if (n < 6) throw new IllegalStateException("LockSupport has " + n + " parks");
        });
        patch("java/util/concurrent/CompletableFuture", c -> {
            for (AbstractInsnNode i : method(c, "<clinit>").instructions)
                if (i.getOpcode() == Opcodes.PUTSTATIC && ((FieldInsnNode) i).name.equals("ASYNC_POOL")) {
                    method(c, "<clinit>").instructions.insertBefore(i, call("wrapAsync", "(Ljava/util/concurrent/Executor;)Ljava/util/concurrent/Executor;"));
                    return;
                }
            throw new IllegalStateException("no ASYNC_POOL");
        });
    }

    static MethodInsnNode call(String name, String desc) { return new MethodInsnNode(Opcodes.INVOKESTATIC, CORE, name, desc, false); }

    static MethodNode method(ClassNode c, String name) {
        for (MethodNode m : c.methods) if (m.name.equals(name)) return m;
        throw new IllegalStateException(c.name + " has no " + name);
    }

    static void swap(ClassNode c, String in, String owner, String name, AbstractInsnNode with) {
        int n = 0;
        for (MethodNode m : c.methods) if (m.name.equals(in)) for (AbstractInsnNode i : m.instructions.toArray())
            if (i instanceof MethodInsnNode && ((MethodInsnNode) i).owner.equals(owner) && ((MethodInsnNode) i).name.equals(name)) { m.instructions.set(i, with); n++; }
        if (n != 1) throw new IllegalStateException(c.name + "." + in + " calls " + name + " " + n + " times");
    }

    static void patch(String name, Consumer<ClassNode> edit) throws IOException {
        ClassNode c = new ClassNode();
        try (InputStream in = Object.class.getModule().getResourceAsStream(name + ".class")) { new ClassReader(in).accept(c, 0); }
        edit.accept(c);
        ClassWriter plain = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        c.accept(plain);
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_FRAMES) {
            @Override protected String getCommonSuperClass(String a, String b) { return a.equals(b) ? a : "java/lang/Object"; }
        };
        new ClassReader(plain.toByteArray()).accept(w, ClassReader.SKIP_FRAMES);
        Path p = out.resolve(name + ".class");
        Files.createDirectories(p.getParent());
        Files.write(p, w.toByteArray());
    }
}
