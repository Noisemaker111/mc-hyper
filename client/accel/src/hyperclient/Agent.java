// MC Hyper client accelerator: -javaagent:hyper-client.jar[=out=FILE,off]. Finds the model-part renderer by structure and makes it emit the
// same vertices with less work (see tpl/PartFast). Nothing is matched by game class or method names: roles are found by bytecode shape and
// JDK/JOML signatures, and anything that doesn't match exactly stays stock.
package hyperclient;

import hyperclient.boot.Bridge;
import java.io.File;
import java.io.InputStream;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.security.ProtectionDomain;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.jar.JarFile;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.Type;
import org.objectweb.asm.commons.ClassRemapper;
import org.objectweb.asm.commons.Remapper;
import org.objectweb.asm.tree.AbstractInsnNode;
import org.objectweb.asm.tree.ClassNode;
import org.objectweb.asm.tree.FieldInsnNode;
import org.objectweb.asm.tree.FieldNode;
import org.objectweb.asm.tree.FrameNode;
import org.objectweb.asm.tree.InsnList;
import org.objectweb.asm.tree.InsnNode;
import org.objectweb.asm.tree.JumpInsnNode;
import org.objectweb.asm.tree.LabelNode;
import org.objectweb.asm.tree.MethodInsnNode;
import org.objectweb.asm.tree.MethodNode;
import org.objectweb.asm.tree.VarInsnNode;

public final class Agent {
    /** The 11-argument vertex call (position, colour, uv, overlay, light, normal) every model vertex goes through, 1.21+. */
    static final String VERTEX = "(FFFIFFIIFFF)V";
    static final String M4 = "org/joml/Matrix4f";
    static final Set<String> consumers = ConcurrentHashMap.newKeySet();
    static final Set<String> expectConsumers = ConcurrentHashMap.newKeySet();

    public static void premain(String args, Instrumentation inst) throws Exception {
        Map<String, String> opts = new HashMap<>();
        if (args != null) {
            for (String kv : args.split(",")) {
                int i = kv.indexOf('=');
                opts.put(i > 0 ? kv.substring(0, i) : kv, i > 0 ? kv.substring(i + 1) : "");
            }
        }
        String boot = opts.get("boot");
        if (boot == null) {
            File self = new File(Agent.class.getProtectionDomain().getCodeSource().getLocation().toURI());
            boot = new File(self.getParentFile(), "hyper-client-boot.jar").getPath();
        }
        inst.appendToBootstrapClassLoaderSearch(new JarFile(boot));
        if (opts.containsKey("out")) {
            Bridge.open(opts.get("out"));
        }
        if (opts.containsKey("off")) {
            Bridge.on = false;
        }
        Bridge.note("agent loaded" + (Bridge.on ? "" : " (off)"));
        inst.addTransformer(new Transformer(), false);
    }

    static boolean skip(String n) {
        return n.startsWith("java/") || n.startsWith("jdk/") || n.startsWith("sun/") || n.startsWith("com/sun/") || n.startsWith("org/lwjgl/")
                || n.startsWith("org/joml/") || n.startsWith("com/google/") || n.startsWith("it/unimi/") || n.startsWith("io/netty/")
                || n.startsWith("org/slf4j/") || n.startsWith("org/apache/") || n.startsWith("hyperclient/") || n.startsWith("hyperprobe/")
                || n.startsWith("org/objectweb/") || n.startsWith("org/spongepowered/") || n.startsWith("net/fabricmc/") || n.startsWith("kotlin/");
    }

    static boolean contains(byte[] b, byte[] pat) {
        outer:
        for (int i = 0, n = b.length - pat.length; i <= n; i++) {
            for (int j = 0; j < pat.length; j++) {
                if (b[i + j] != pat[j]) {
                    continue outer;
                }
            }
            return true;
        }
        return false;
    }

    static final byte[] P_VERTEX = VERTEX.getBytes();
    static final byte[] P_LIST = "java/util/List".getBytes();
    static final byte[] P_III = "III)V".getBytes();

    static final class Transformer implements ClassFileTransformer {
        @Override
        public byte[] transform(ClassLoader loader, String name, Class<?> redefined, ProtectionDomain pd, byte[] bytes) {
            if (name == null || redefined != null || skip(name)) {
                return null;
            }
            try {
                boolean vertex = contains(bytes, P_VERTEX);
                boolean part = !vertex && contains(bytes, P_III) && contains(bytes, P_LIST);
                if (!vertex && !part) {
                    return null;
                }
                ClassNode cn = new ClassNode();
                new ClassReader(bytes).accept(cn, ClassReader.EXPAND_FRAMES);
                if (vertex && (cn.access & Opcodes.ACC_INTERFACE) != 0) {
                    return consumerInterface(cn);
                }
                if (vertex) {
                    return uvWrapper(cn);
                }
                return modelPart(cn, loader);
            } catch (Throwable e) {
                Bridge.note("transform failed for " + name + ": " + e);
                return null;
            }
        }
    }

    static boolean isCode(AbstractInsnNode in) {
        return in.getOpcode() >= 0;
    }

    static MethodNode method(ClassNode cn, String name, String desc) {
        for (MethodNode m : cn.methods) {
            if (m.name.equals(name) && m.desc.equals(desc)) {
                return m;
            }
        }
        return null;
    }

    static byte[] write(ClassNode cn) {
        ClassWriter cw = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        cn.accept(cw);
        return cw.toByteArray();
    }

    // ---- role 1: the vertex consumer interface (declares the 11-argument vertex method) --------------------------------

    static byte[] consumerInterface(ClassNode cn) {
        boolean declares = false;
        for (MethodNode m : cn.methods) {
            if (m.desc.equals(VERTEX)) {
                declares = true;
            }
        }
        if (!declares || method(cn, "hyper$kind", "()I") != null) {
            return null;
        }
        String self = "L" + cn.name + ";";
        cn.methods.add(simple(cn, "hyper$kind", "()I", new InsnNode(Opcodes.ICONST_0), new InsnNode(Opcodes.IRETURN)));
        cn.methods.add(simple(cn, "hyper$delegate", "()" + self, new InsnNode(Opcodes.ACONST_NULL), new InsnNode(Opcodes.ARETURN)));
        cn.methods.add(simple(cn, "hyper$u", "(F)F", new VarInsnNode(Opcodes.FLOAD, 1), new InsnNode(Opcodes.FRETURN)));
        cn.methods.add(simple(cn, "hyper$v", "(F)F", new VarInsnNode(Opcodes.FLOAD, 1), new InsnNode(Opcodes.FRETURN)));
        consumers.add(cn.name);
        Bridge.note("consumer interface: " + cn.name + (expectConsumers.contains(cn.name) ? " (expected by the part renderer)" : ""));
        return write(cn);
    }

    static MethodNode simple(ClassNode cn, String name, String desc, AbstractInsnNode... code) {
        MethodNode m = new MethodNode(Opcodes.ACC_PUBLIC | Opcodes.ACC_SYNTHETIC, name, desc, null, null);
        for (AbstractInsnNode in : code) {
            m.instructions.add(in);
        }
        return m;
    }

    // ---- role 2: the UV-remapping wrapper (record: delegate consumer + mapping; vertex = delegate.vertex(.., map.u(u), map.v(v), ..)) --

    static byte[] uvWrapper(ClassNode cn) {
        String vc = null;
        for (String i : cn.interfaces) {
            if (consumers.contains(i)) {
                vc = i;
            }
        }
        if (vc == null || !"java/lang/Record".equals(cn.superName)) {
            return null;
        }
        MethodNode m = method(cn, consumerVertexName(cn, vc), VERTEX);
        if (m == null) {
            return null;
        }
        List<AbstractInsnNode> code = new ArrayList<>();
        for (AbstractInsnNode in = m.instructions.getFirst(); in != null; in = in.getNext()) {
            if (isCode(in)) {
                code.add(in);
            }
        }
        // ALOAD0 GETFIELD d; FLOAD1-3; ILOAD4; ALOAD0 GETFIELD m; FLOAD5; INVOKE a(F)F; ALOAD0 GETFIELD m; FLOAD6; INVOKE b(F)F;
        // ILOAD7; ILOAD8; FLOAD9-11; INVOKEINTERFACE vc.vertex; RETURN
        if (code.size() != 21) {
            return null;
        }
        FieldInsnNode d = field(code.get(1)), map = field(code.get(7)), map2 = field(code.get(11));
        MethodInsnNode gu = call(code.get(9)), gv = call(code.get(13)), out = call(code.get(19));
        if (d == null || map == null || map2 == null || gu == null || gv == null || out == null || !map.name.equals(map2.name)
                || !d.desc.equals("L" + vc + ";") || !gu.desc.equals("(F)F") || !gv.desc.equals("(F)F") || !out.owner.equals(vc)
                || !out.desc.equals(VERTEX) || code.get(20).getOpcode() != Opcodes.RETURN) {
            return null;
        }
        int[] loads = {0, -1, 1, 2, 3, 4, 0, -1, 5, -1, 0, -1, 6, -1, 7, 8, 9, 10, 11};
        for (int i = 0; i < loads.length; i++) {
            if (loads[i] >= 0 && (!(code.get(i) instanceof VarInsnNode) || ((VarInsnNode) code.get(i)).var != loads[i])) {
                return null;
            }
        }
        String self = cn.name;
        cn.methods.add(simple(cn, "hyper$kind", "()I", new InsnNode(Opcodes.ICONST_2), new InsnNode(Opcodes.IRETURN)));
        cn.methods.add(simple(cn, "hyper$delegate", "()L" + vc + ";", new VarInsnNode(Opcodes.ALOAD, 0),
                new FieldInsnNode(Opcodes.GETFIELD, self, d.name, d.desc), new InsnNode(Opcodes.ARETURN)));
        cn.methods.add(simple(cn, "hyper$u", "(F)F", new VarInsnNode(Opcodes.ALOAD, 0), new FieldInsnNode(Opcodes.GETFIELD, self, map.name, map.desc),
                new VarInsnNode(Opcodes.FLOAD, 1), new MethodInsnNode(gu.getOpcode(), gu.owner, gu.name, gu.desc, gu.itf), new InsnNode(Opcodes.FRETURN)));
        cn.methods.add(simple(cn, "hyper$v", "(F)F", new VarInsnNode(Opcodes.ALOAD, 0), new FieldInsnNode(Opcodes.GETFIELD, self, map.name, map.desc),
                new VarInsnNode(Opcodes.FLOAD, 1), new MethodInsnNode(gv.getOpcode(), gv.owner, gv.name, gv.desc, gv.itf), new InsnNode(Opcodes.FRETURN)));
        Bridge.note("uv wrapper: " + cn.name);
        return write(cn);
    }

    /** The wrapper's own name for the 11-argument vertex method: the one with that descriptor it declares. */
    static String consumerVertexName(ClassNode cn, String vc) {
        for (MethodNode m : cn.methods) {
            if (m.desc.equals(VERTEX) && (m.access & Opcodes.ACC_STATIC) == 0) {
                return m.name;
            }
        }
        return "";
    }

    static FieldInsnNode field(AbstractInsnNode in) {
        return in instanceof FieldInsnNode && in.getOpcode() == Opcodes.GETFIELD ? (FieldInsnNode) in : null;
    }

    static MethodInsnNode call(AbstractInsnNode in) {
        return in instanceof MethodInsnNode ? (MethodInsnNode) in : null;
    }

    // ---- role 3: the model part (walks its cuboid list, compiling each cuboid into the consumer) ----------------------------

    /**
     * A part's compile method: instance method (A pose, B consumer, int, int, int)V that reads a List field of its own class and calls
     * C.n(A, B, int, int, int)V on another class C. C.n must be a cuboid compiler: it takes A's Matrix4f, transforms positions with
     * Matrix4f.transformPosition, normals with A.(Vector3fc, Vector3f)Vector3f, and calls B's 11-argument vertex method.
     */
    static byte[] modelPart(ClassNode cn, ClassLoader loader) throws Exception {
        if (loader == null || (cn.access & Opcodes.ACC_INTERFACE) != 0) {
            return null;
        }
        for (MethodNode m : cn.methods) {
            if ((m.access & Opcodes.ACC_STATIC) != 0) {
                continue;
            }
            Type[] args = Type.getArgumentTypes(m.desc);
            if (args.length != 5 || Type.getReturnType(m.desc) != Type.VOID_TYPE || args[0].getSort() != Type.OBJECT || args[1].getSort() != Type.OBJECT
                    || args[2] != Type.INT_TYPE || args[3] != Type.INT_TYPE || args[4] != Type.INT_TYPE) {
                continue;
            }
            String listField = null;
            MethodInsnNode cubeCall = null;
            int cubeCalls = 0;
            for (AbstractInsnNode in = m.instructions.getFirst(); in != null; in = in.getNext()) {
                if (in instanceof FieldInsnNode && in.getOpcode() == Opcodes.GETFIELD && ((FieldInsnNode) in).owner.equals(cn.name)
                        && ((FieldInsnNode) in).desc.equals("Ljava/util/List;")) {
                    listField = ((FieldInsnNode) in).name;
                }
                if (in instanceof MethodInsnNode && in.getOpcode() == Opcodes.INVOKEVIRTUAL && ((MethodInsnNode) in).desc.equals(m.desc)
                        && !((MethodInsnNode) in).owner.equals(cn.name)) {
                    cubeCall = (MethodInsnNode) in;
                    cubeCalls++;
                }
            }
            if (listField == null || cubeCalls != 1) {
                continue;
            }
            Cuboid c = cuboid(loader, cubeCall.owner, cubeCall.name, m.desc, args[0].getInternalName(), args[1].getInternalName());
            if (c == null) {
                continue;
            }
            String[] stack = poseStack(cn, m, args[0].getInternalName());
            if (stack == null) {
                Bridge.note("part renderer " + cn.name + "." + m.name + ": no pose-stack caller found; stock");
                return null;
            }
            return patchPart(cn, m, listField, c, stack, args[0].getInternalName(), args[1].getInternalName());
        }
        return null;
    }

    static final class Cuboid {
        String owner, name, pose, normal, vertex;
    }

    static Cuboid cuboid(ClassLoader loader, String owner, String name, String desc, String poseType, String consumer) throws Exception {
        byte[] b;
        try (InputStream in = loader.getResourceAsStream(owner + ".class")) {
            if (in == null) {
                return null;
            }
            b = in.readAllBytes();
        }
        ClassNode cn = new ClassNode();
        new ClassReader(b).accept(cn, ClassReader.SKIP_FRAMES);
        MethodNode m = method(cn, name, desc);
        if (m == null) {
            return null;
        }
        Cuboid c = new Cuboid();
        c.owner = owner;
        c.name = name;
        int transforms = 0;
        for (AbstractInsnNode in = m.instructions.getFirst(); in != null; in = in.getNext()) {
            if (!(in instanceof MethodInsnNode)) {
                continue;
            }
            MethodInsnNode mi = (MethodInsnNode) in;
            if (mi.owner.equals(poseType) && mi.desc.equals("()L" + M4 + ";")) {
                c.pose = mi.name;
            } else if (mi.owner.equals(poseType) && mi.desc.equals("(Lorg/joml/Vector3fc;Lorg/joml/Vector3f;)Lorg/joml/Vector3f;")) {
                c.normal = mi.name;
            } else if (mi.owner.equals(consumer) && mi.desc.equals(VERTEX) && mi.getOpcode() == Opcodes.INVOKEINTERFACE) {
                c.vertex = mi.name;
            } else if (mi.owner.equals(M4) && mi.name.equals("transformPosition") && mi.desc.equals("(FFFLorg/joml/Vector3f;)Lorg/joml/Vector3f;")) {
                transforms++;
            }
        }
        return c.pose != null && c.normal != null && c.vertex != null && transforms == 1 ? c : null;
    }

    /** The part's draw entry point that hands the compile method `stack.last()`: (PS, B, int, int[, int])V calling PS.x()A then the compile method. */
    static String[] poseStack(ClassNode cn, MethodNode compile, String poseType) {
        for (MethodNode m : cn.methods) {
            String last = null, owner = null;
            for (AbstractInsnNode in = m.instructions.getFirst(); in != null; in = in.getNext()) {
                if (!(in instanceof MethodInsnNode)) {
                    continue;
                }
                MethodInsnNode mi = (MethodInsnNode) in;
                if (mi.desc.equals("()L" + poseType + ";") && !mi.owner.equals(poseType) && mi.getOpcode() == Opcodes.INVOKEVIRTUAL) {
                    owner = mi.owner;
                    last = mi.name;
                } else if (last != null && mi.owner.equals(cn.name) && mi.name.equals(compile.name) && mi.desc.equals(compile.desc)) {
                    Type[] a = Type.getArgumentTypes(m.desc);
                    if (a.length >= 1 && a[0].getInternalName().equals(owner)) {
                        return new String[]{owner, last};
                    }
                }
            }
        }
        return null;
    }

    static byte[] patchPart(ClassNode cn, MethodNode compile, String listField, Cuboid c, String[] stack, String poseType, String consumer) throws Exception {
        expectConsumers.add(consumer);
        cn.fields.add(new FieldNode(Opcodes.ACC_PUBLIC | Opcodes.ACC_TRANSIENT, "hyper$c", "Ljava/lang/Object;", null, null));
        ClassNode tpl = new ClassNode();
        byte[] tb;
        try (InputStream in = Agent.class.getResourceAsStream("/hyperclient/tpl/PartFast.class")) {
            tb = in.readAllBytes();
        }
        final String part = cn.name;
        Remapper map = new Remapper() {
            @Override
            public String map(String n) {
                switch (n) {
                    case "hyperclient/stub/ModelPart":
                    case "hyperclient/tpl/PartFast":
                        return part;
                    case "hyperclient/stub/Pose":
                        return poseType;
                    case "hyperclient/stub/VertexConsumer":
                        return consumer;
                    default:
                        return n;
                }
            }

            @Override
            public String mapMethodName(String owner, String name, String desc) {
                if (owner.equals("hyperclient/tpl/PartFast")) {
                    return name.startsWith("<") ? name : "hyper$" + name;
                }
                if (owner.equals("hyperclient/stub/Pose")) {
                    return name.equals("pose") ? c.pose : name.equals("transformNormal") ? c.normal : name;
                }
                if (owner.equals("hyperclient/stub/VertexConsumer") && name.equals("addVertex")) {
                    return c.vertex;
                }
                return name;
            }
        };
        new ClassReader(tb).accept(new ClassRemapper(tpl, map), ClassReader.EXPAND_FRAMES);
        for (MethodNode m : tpl.methods) {
            if (m.name.startsWith("<")) {
                continue;
            }
            m.access = Opcodes.ACC_PRIVATE | Opcodes.ACC_STATIC | Opcodes.ACC_SYNTHETIC;
            cn.methods.add(m);
        }
        // Head of the compile method: if (hyper$fast(this, pose, consumer, a, b, c)) return;
        Type[] args = Type.getArgumentTypes(compile.desc);
        InsnList pre = new InsnList();
        pre.add(new VarInsnNode(Opcodes.ALOAD, 0));
        pre.add(new VarInsnNode(Opcodes.ALOAD, 1));
        pre.add(new VarInsnNode(Opcodes.ALOAD, 2));
        pre.add(new VarInsnNode(Opcodes.ILOAD, 3));
        pre.add(new VarInsnNode(Opcodes.ILOAD, 4));
        pre.add(new VarInsnNode(Opcodes.ILOAD, 5));
        pre.add(new MethodInsnNode(Opcodes.INVOKESTATIC, part, "hyper$fast", "(L" + part + ";L" + poseType + ";L" + consumer + ";III)Z", false));
        LabelNode cont = new LabelNode();
        pre.add(new JumpInsnNode(Opcodes.IFEQ, cont));
        pre.add(new InsnNode(Opcodes.RETURN));
        pre.add(cont);
        pre.add(new FrameNode(Opcodes.F_NEW, 6, new Object[]{part, args[0].getInternalName(), args[1].getInternalName(), Opcodes.INTEGER, Opcodes.INTEGER, Opcodes.INTEGER}, 0, new Object[0]));
        compile.instructions.insert(pre);
        Bridge.Shape s = new Bridge.Shape();
        s.part = part;
        s.cubesField = listField;
        s.compileName = compile.name;
        s.compileDesc = compile.desc;
        s.cube = c.owner;
        s.cubeCompile = c.name;
        s.poseStack = stack[0];
        s.poseStackLast = stack[1];
        s.addVertex = c.vertex;
        Bridge.shapes.put(part, s);
        Bridge.note("part renderer: " + part + "." + compile.name + " -> cuboid " + c.owner + "." + c.name + " (pose " + c.pose + ", normal " + c.normal
                + ", vertex " + c.vertex + "), pose stack " + stack[0] + "." + stack[1] + ", consumer " + consumer
                + (consumers.contains(consumer) ? "" : " (not loaded yet)"));
        return write(cn);
    }
}
