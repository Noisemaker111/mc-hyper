// Family "worldgen-chunks.climate-search": Climate.RTree.search, the leaf lookup behind every biome chosen for a multi-noise world, runs on
// Blood. The classes are recognised by the instructions of their methods with every game name replaced by its order of appearance, so it holds
// under any mapping and any mixin that touches one of these methods leaves that class stock. The tree is copied only when every class in it was
// proved (bridge/ClimateTree), and only for the game's own distance lambda.
package mchyper.patch;

import java.security.MessageDigest;
import java.util.*;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;
import mchyper.bridge.ClimateTree;

public final class ClimatePatch extends FamilyPatch {
    static final String NODE = "mchyper/bridge/ClimateNode", PARAM = "mchyper/bridge/ClimateParam", HOLDER = "mchyper/bridge/ClimateHolder",
        TREE = "mchyper/bridge/ClimateTree";
    /** Shapes of the 1.21.1 methods ({@link #shape}). */
    static final String PARAM_DISTANCE = "558877075441236d50c287f1", SQUARE = "2736a3a47be61eb71d4bbb0c", NODE_DISTANCE = "0fbc32edf0506de47612a555", SUBTREE_SEARCH = "27dd5824a16d223d05eb6b66", TREE_SEARCH = "5ac27b94e975f80b6aae03ea";

    @Override public String id() { return "worldgen-chunks.climate-search"; }

    @Override public long needs() { return mchyper.bridge.Classes.CLIMATE; }

    @Override public boolean wants(String name, byte[] b) {
        boolean longs = false;
        for (int i = 0; i + 3 < b.length && !longs; i++)
            longs = b[i] == '(' && (b[i + 1] == '[' && b[i + 2] == 'J' || b[i + 1] == 'J' && b[i + 2] == ')' && b[i + 3] == 'J');
        if (!longs) return false;
        ClassNode c = read(b);
        for (MethodNode m : c.methods) {
            if ((m.access & Opcodes.ACC_STATIC) != 0 && m.desc.equals("(J)J") && SQUARE.equals(shape(m))) ClimateTree.square(c.name + "." + m.name);
            if (kindOf(c, m) != null) return true;
        }
        return metricSites(c, false) > 0;
    }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] bytes) {
        ClassNode c = read(bytes);
        StringBuilder did = new StringBuilder();
        for (MethodNode m : new ArrayList<MethodNode>(c.methods)) {
            String kind = kindOf(c, m);
            if (kind == null) continue;
            if (!kind.equals("param") && !kind.equals("tree") && !kind.equals("node") && declaresDistance(c))
                return new ZipSwap.Result(null, "overrides the node distance");
            if (kind.equals("param")) param(c, m);
            else if (kind.equals("node")) node(c, m);
            else if (kind.equals("subtree")) subtree(c, m);
            else if (kind.equals("leaf")) leaf(c, m);
            else tree(c, m);
            did.append(did.length() > 0 ? ", " : "").append(kind);
        }
        int sites = metricSites(c, true);
        if (sites > 0) did.append(did.length() > 0 ? ", " : "").append(sites).append(" distance lambda(s)");
        if (did.length() == 0) return new ZipSwap.Result(null, "no biome search shape");
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), "biome search: " + did + ((", " + did + ",").contains(", tree,") ? "; shadow-verified at run time" : ""));
    }

    private static ClassNode read(byte[] b) {
        ClassNode c = new ClassNode();
        new ClassReader(b).accept(c, 0);
        return c;
    }

    /** Which part of the search this method is, or null. */
    private static String kindOf(ClassNode c, MethodNode m) {
        if ((m.access & (Opcodes.ACC_STATIC | Opcodes.ACC_ABSTRACT)) != 0) return null;
        Type[] a = Type.getArgumentTypes(m.desc);
        if (m.desc.equals("(J)J")) return PARAM_DISTANCE.equals(shape(m)) ? "param" : null;
        if (m.desc.equals("([J)J")) return NODE_DISTANCE.equals(shape(m)) && abstractSearch(c) != null ? "node" : null;
        if (a.length == 3 && a[0].getDescriptor().equals("[J")) {
            String self = "L" + c.name + ";";
            if (a[1].equals(Type.getReturnType(m.desc)) && a[1].getDescriptor().equals(self)) {
                List<AbstractInsnNode> code = code(m);
                return code.size() == 2 && code.get(0).getOpcode() == Opcodes.ALOAD && ((VarInsnNode) code.get(0)).var == 0
                    && code.get(1).getOpcode() == Opcodes.ARETURN ? "leaf" : null;
            }
            return SUBTREE_SEARCH.equals(shape(m)) ? "subtree" : null;
        }
        return a.length == 2 && m.desc.endsWith(")Ljava/lang/Object;") && TREE_SEARCH.equals(shape(m)) ? "tree" : null;
    }

    private static MethodNode abstractSearch(ClassNode c) {
        for (MethodNode m : c.methods) {
            Type[] a = Type.getArgumentTypes(m.desc);
            if ((m.access & Opcodes.ACC_ABSTRACT) != 0 && a.length == 3 && a[0].getDescriptor().equals("[J") && a[1].equals(Type.getReturnType(m.desc))) return m;
        }
        return null;
    }

    private static boolean declaresDistance(ClassNode c) {
        for (MethodNode m : c.methods) if (m.desc.equals("([J)J")) return true;
        return false;
    }

    private static List<AbstractInsnNode> code(MethodNode m) {
        List<AbstractInsnNode> out = new ArrayList<AbstractInsnNode>();
        for (AbstractInsnNode i = m.instructions.getFirst(); i != null; i = i.getNext()) if (i.getOpcode() >= 0) out.add(i);
        return out;
    }

    private static <T extends AbstractInsnNode> T find(MethodNode m, Class<T> type, int opcode, int skip) {
        for (AbstractInsnNode i : code(m)) if (i.getOpcode() == opcode && skip-- == 0) return type.cast(i);
        throw new IllegalStateException("a proved shape lacks opcode " + opcode);
    }

    /** SHA-256 over the instructions, game class and member names replaced by their order of first appearance, JDK names kept. */
    static String shape(MethodNode m) {
        Map<String, String> names = new HashMap<String, String>();
        Map<LabelNode, Integer> labels = new HashMap<LabelNode, Integer>();
        int at = 0;
        for (AbstractInsnNode i = m.instructions.getFirst(); i != null; i = i.getNext())
            if (i instanceof LabelNode) labels.put((LabelNode) i, at);
            else if (i.getOpcode() >= 0) at++;
        StringBuilder s = new StringBuilder(desc(m.desc, names));
        for (AbstractInsnNode i : code(m)) {
            s.append('\n').append(i.getOpcode());
            if (i instanceof VarInsnNode) s.append(' ').append(((VarInsnNode) i).var);
            else if (i instanceof IntInsnNode) s.append(' ').append(((IntInsnNode) i).operand);
            else if (i instanceof LdcInsnNode) s.append(' ').append(((LdcInsnNode) i).cst.getClass().getSimpleName()).append(((LdcInsnNode) i).cst);
            else if (i instanceof IincInsnNode) s.append(' ').append(((IincInsnNode) i).var).append(' ').append(((IincInsnNode) i).incr);
            else if (i instanceof JumpInsnNode) s.append(' ').append(labels.get(((JumpInsnNode) i).label));
            else if (i instanceof TypeInsnNode) s.append(' ').append(type(((TypeInsnNode) i).desc, names));
            else if (i instanceof FieldInsnNode) { FieldInsnNode f = (FieldInsnNode) i; s.append(' ').append(member(f.owner, f.name, f.desc, names)); }
            else if (i instanceof MethodInsnNode) { MethodInsnNode f = (MethodInsnNode) i; s.append(' ').append(member(f.owner, f.name, f.desc, names)); }
            else if (!(i instanceof InsnNode)) s.append(" ?");
        }
        try {
            StringBuilder hex = new StringBuilder();
            for (byte x : MessageDigest.getInstance("SHA-256").digest(s.toString().getBytes("UTF-8"))) hex.append(String.format("%02x", x & 255));
            return hex.substring(0, 24);
        } catch (Exception e) {
            throw new IllegalStateException(e);
        }
    }

    private static String token(String key, String kind, Map<String, String> names) {
        String t = names.get(key);
        if (t == null) names.put(key, t = kind + names.size());
        return t;
    }

    private static String type(String internal, Map<String, String> names) {
        if (internal.startsWith("[")) return desc(internal, names);
        return internal.startsWith("java/") ? internal : token(internal, "C", names);
    }

    private static String desc(String d, Map<String, String> names) {
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < d.length(); i++) {
            char ch = d.charAt(i);
            if (ch != 'L') { out.append(ch); continue; }
            int end = d.indexOf(';', i);
            out.append('L').append(type(d.substring(i + 1, end), names)).append(';');
            i = end;
        }
        return out.toString();
    }

    private static String member(String owner, String name, String d, Map<String, String> names) {
        boolean jdk = owner.startsWith("java/");
        return type(owner, names) + '.' + (jdk ? name : token(owner + '.' + name + d, "M", names)) + ' ' + desc(d, names);
    }

    private static MethodNode add(ClassNode c, String name, String desc) {
        MethodNode m = new MethodNode(Opcodes.ACC_PUBLIC | Opcodes.ACC_SYNTHETIC, name, desc, null, null);
        c.methods.add(m);
        return m;
    }

    private static void getter(ClassNode c, String name, String desc, FieldInsnNode field) {
        MethodNode m = add(c, name, desc);
        m.visitVarInsn(Opcodes.ALOAD, 0);
        m.visitFieldInsn(Opcodes.GETFIELD, c.name, field.name, field.desc);
        m.visitInsn(Type.getReturnType(desc).getOpcode(Opcodes.IRETURN));
    }

    private static void constant(ClassNode c, String name, String value) {
        MethodNode m = add(c, name, "()Ljava/lang/String;");
        if (value == null) m.visitInsn(Opcodes.ACONST_NULL); else m.visitLdcInsn(value);
        m.visitInsn(Opcodes.ARETURN);
    }

    private static void param(ClassNode c, MethodNode distance) {
        c.interfaces.add(PARAM);
        getter(c, "mchyper$max", "()J", find(distance, FieldInsnNode.class, Opcodes.GETFIELD, 0));
        getter(c, "mchyper$min", "()J", find(distance, FieldInsnNode.class, Opcodes.GETFIELD, 1));
    }

    private static void node(ClassNode c, MethodNode distance) {
        MethodNode search = abstractSearch(c);
        MethodInsnNode square = find(distance, MethodInsnNode.class, Opcodes.INVOKESTATIC, 0);
        c.interfaces.add(NODE);
        c.fields.add(new FieldNode(Opcodes.ACC_PUBLIC | Opcodes.ACC_TRANSIENT | Opcodes.ACC_SYNTHETIC, "mchyper$id", "I", null, null));
        getter(c, "mchyper$params", "()[Ljava/lang/Object;", find(distance, FieldInsnNode.class, Opcodes.GETFIELD, 0));
        MethodNode children = add(c, "mchyper$children", "()[Ljava/lang/Object;");
        children.visitInsn(Opcodes.ACONST_NULL);
        children.visitInsn(Opcodes.ARETURN);
        constant(c, "mchyper$kind", null);
        constant(c, "mchyper$names", c.name + "." + distance.name + "|" + search.name + search.desc + "|" + square.owner + "." + square.name);
        MethodNode id = add(c, "mchyper$id", "()I");
        id.visitVarInsn(Opcodes.ALOAD, 0);
        id.visitFieldInsn(Opcodes.GETFIELD, c.name, "mchyper$id", "I");
        id.visitInsn(Opcodes.IRETURN);
        MethodNode set = add(c, "mchyper$id", "(I)V");
        set.visitVarInsn(Opcodes.ALOAD, 0);
        set.visitVarInsn(Opcodes.ILOAD, 1);
        set.visitFieldInsn(Opcodes.PUTFIELD, c.name, "mchyper$id", "I");
        set.visitInsn(Opcodes.RETURN);
    }

    private static void subtree(ClassNode c, MethodNode search) {
        getter(c, "mchyper$children", "()[Ljava/lang/Object;", find(search, FieldInsnNode.class, Opcodes.GETFIELD, 0));
        constant(c, "mchyper$kind", "S" + search.name + search.desc);
    }

    private static void leaf(ClassNode c, MethodNode search) {
        constant(c, "mchyper$kind", "L" + search.name + search.desc);
    }

    /** Puts the fast path in front of the stock body, which stays as the fallback for anything the bridge turns down. */
    private static void tree(ClassNode c, MethodNode m) {
        MethodInsnNode array = find(m, MethodInsnNode.class, Opcodes.INVOKEVIRTUAL, 0);
        FieldInsnNode root = find(m, FieldInsnNode.class, Opcodes.GETFIELD, 0), last = find(m, FieldInsnNode.class, Opcodes.GETFIELD, 1),
            value = find(m, FieldInsnNode.class, Opcodes.GETFIELD, 3);
        TypeInsnNode leafCast = find(m, TypeInsnNode.class, Opcodes.CHECKCAST, 0);
        MethodInsnNode search = find(m, MethodInsnNode.class, Opcodes.INVOKEVIRTUAL, 2);
        String leaf = leafCast.desc;
        Type[] a = Type.getArgumentTypes(m.desc);
        Object[] entry = {c.name, a[0].getInternalName(), a[1].getInternalName()};
        Object[] found = {c.name, a[0].getInternalName(), a[1].getInternalName(), "[J", leaf, "java/lang/Object"};
        c.interfaces.add(HOLDER);
        c.fields.add(new FieldNode(Opcodes.ACC_PRIVATE | Opcodes.ACC_VOLATILE | Opcodes.ACC_TRANSIENT | Opcodes.ACC_SYNTHETIC, "mchyper$flat", "Ljava/lang/Object;", null, null));
        MethodNode get = add(c, "mchyper$flat", "()Ljava/lang/Object;");
        get.visitVarInsn(Opcodes.ALOAD, 0);
        get.visitFieldInsn(Opcodes.GETFIELD, c.name, "mchyper$flat", "Ljava/lang/Object;");
        get.visitInsn(Opcodes.ARETURN);
        MethodNode set = add(c, "mchyper$flat", "(Ljava/lang/Object;)V");
        set.visitVarInsn(Opcodes.ALOAD, 0);
        set.visitVarInsn(Opcodes.ALOAD, 1);
        set.visitFieldInsn(Opcodes.PUTFIELD, c.name, "mchyper$flat", "Ljava/lang/Object;");
        set.visitInsn(Opcodes.RETURN);

        MethodNode p = new MethodNode();
        Label stock = new Label(), done = new Label();
        p.visitVarInsn(Opcodes.ALOAD, 2);
        p.visitMethodInsn(Opcodes.INVOKESTATIC, TREE, "ready", "(Ljava/lang/Object;)Z", false);
        p.visitJumpInsn(Opcodes.IFEQ, stock);
        p.visitVarInsn(Opcodes.ALOAD, 1);
        p.visitMethodInsn(array.getOpcode(), array.owner, array.name, array.desc, array.itf);
        p.visitVarInsn(Opcodes.ASTORE, 3);
        p.visitVarInsn(Opcodes.ALOAD, 0);
        p.visitFieldInsn(Opcodes.GETFIELD, c.name, last.name, last.desc);
        p.visitMethodInsn(Opcodes.INVOKEVIRTUAL, "java/lang/ThreadLocal", "get", "()Ljava/lang/Object;", false);
        p.visitTypeInsn(Opcodes.CHECKCAST, leaf);
        p.visitVarInsn(Opcodes.ASTORE, 4);
        p.visitVarInsn(Opcodes.ALOAD, 0);
        p.visitVarInsn(Opcodes.ALOAD, 0);
        p.visitFieldInsn(Opcodes.GETFIELD, c.name, root.name, root.desc);
        p.visitVarInsn(Opcodes.ALOAD, 3);
        p.visitVarInsn(Opcodes.ALOAD, 4);
        p.visitVarInsn(Opcodes.ALOAD, 2);
        p.visitMethodInsn(Opcodes.INVOKESTATIC, TREE, "find", "(L" + HOLDER + ";Ljava/lang/Object;[JLjava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", false);
        p.visitVarInsn(Opcodes.ASTORE, 5);
        p.visitVarInsn(Opcodes.ALOAD, 5);
        p.visitJumpInsn(Opcodes.IFNULL, stock);
        p.visitMethodInsn(Opcodes.INVOKESTATIC, TREE, "sample", "()Z", false);
        p.visitJumpInsn(Opcodes.IFEQ, done);
        p.visitVarInsn(Opcodes.ALOAD, 5);
        p.visitVarInsn(Opcodes.ALOAD, 0);
        p.visitFieldInsn(Opcodes.GETFIELD, c.name, root.name, root.desc);
        p.visitVarInsn(Opcodes.ALOAD, 3);
        p.visitVarInsn(Opcodes.ALOAD, 4);
        p.visitVarInsn(Opcodes.ALOAD, 2);
        p.visitMethodInsn(search.getOpcode(), search.owner, search.name, search.desc, search.itf);
        p.visitMethodInsn(Opcodes.INVOKESTATIC, TREE, "check", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", false);
        p.visitVarInsn(Opcodes.ASTORE, 5);
        p.visitLabel(done);
        p.visitFrame(Opcodes.F_NEW, found.length, found, 0, null);
        p.visitVarInsn(Opcodes.ALOAD, 0);
        p.visitFieldInsn(Opcodes.GETFIELD, c.name, last.name, last.desc);
        p.visitVarInsn(Opcodes.ALOAD, 5);
        p.visitMethodInsn(Opcodes.INVOKEVIRTUAL, "java/lang/ThreadLocal", "set", "(Ljava/lang/Object;)V", false);
        p.visitVarInsn(Opcodes.ALOAD, 5);
        p.visitTypeInsn(Opcodes.CHECKCAST, leaf);
        p.visitFieldInsn(Opcodes.GETFIELD, value.owner, value.name, value.desc);
        p.visitInsn(Opcodes.ARETURN);
        p.visitLabel(stock);
        p.visitFrame(Opcodes.F_NEW, entry.length, entry, 0, null);
        m.instructions.insert(p.instructions);
    }

    /** `Node::distance` lambdas: the only metric the kernel may stand in for. */
    private static int metricSites(ClassNode c, boolean rewrite) {
        int n = 0;
        for (MethodNode m : c.methods) for (AbstractInsnNode i : code(m)) {
            if (!(i instanceof InvokeDynamicInsnNode)) continue;
            InvokeDynamicInsnNode d = (InvokeDynamicInsnNode) i;
            if (!d.bsm.getOwner().equals("java/lang/invoke/LambdaMetafactory") || d.bsmArgs.length < 2 || !(d.bsmArgs[1] instanceof Handle)) continue;
            Handle h = (Handle) d.bsmArgs[1];
            if (h.getTag() != Opcodes.H_INVOKEVIRTUAL || !h.getDesc().equals("([J)J") || !d.desc.startsWith("()L")) continue;
            n++;
            if (!rewrite) continue;
            InsnList after = new InsnList();
            after.add(new LdcInsnNode(h.getOwner() + "." + h.getName()));
            after.add(new MethodInsnNode(Opcodes.INVOKESTATIC, TREE, "canon", "(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/Object;", false));
            after.add(new TypeInsnNode(Opcodes.CHECKCAST, Type.getReturnType(d.desc).getInternalName()));
            m.instructions.insert(i, after);
        }
        return n;
    }
}
