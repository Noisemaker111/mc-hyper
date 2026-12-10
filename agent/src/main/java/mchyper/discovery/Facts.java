// Bytecode facts about one class (super, fields, per-method calls/news/loops/double math/constants) that discovery rules are evaluated over.
package mchyper.discovery;

import java.util.*;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.tree.*;

public final class Facts {
    public final String name, superName;
    public final List<String> interfaces;
    public final int access;
    public final List<Field> fields = new ArrayList<Field>();
    public final List<Method> methods = new ArrayList<Method>();

    public static final class Field {
        public final int access;
        public final String name, desc;
        Field(int access, String name, String desc) { this.access = access; this.name = name; this.desc = desc; }
        public boolean isStatic() { return (access & Opcodes.ACC_STATIC) != 0; }
        public boolean isFinal() { return (access & Opcodes.ACC_FINAL) != 0; }
    }

    public static final class Method {
        public final int access;
        public final String name, desc;
        /** "owner.name" and "owner.name desc" of every invoke. */
        public final Set<String> calls = new HashSet<String>();
        public final Set<String> news = new HashSet<String>();
        public final Set<Long> longs = new HashSet<Long>();
        public final Set<Integer> ints = new HashSet<Integer>();
        public boolean loop;
        public int dcmp, dmul, darith, ownDoubleReads, instructions;
        /** Static no-arg calls returning long: System.nanoTime/currentTimeMillis or a game's own wrapper around them. */
        public int clockCalls;

        Method(int access, String name, String desc) { this.access = access; this.name = name; this.desc = desc; }
        public boolean isStatic() { return (access & Opcodes.ACC_STATIC) != 0; }
        public String id() { return name + desc; }
    }

    private Facts(ClassNode n) {
        name = n.name;
        superName = n.superName;
        interfaces = n.interfaces;
        access = n.access;
        for (FieldNode f : n.fields) fields.add(new Field(f.access, f.name, f.desc));
        for (MethodNode m : n.methods) methods.add(method(n.name, m));
    }

    public static Facts of(byte[] bytes) {
        ClassNode n = new ClassNode();
        new ClassReader(bytes).accept(n, ClassReader.SKIP_FRAMES | ClassReader.SKIP_DEBUG);
        return new Facts(n);
    }

    private static Method method(String owner, MethodNode m) {
        Method f = new Method(m.access, m.name, m.desc);
        if (m.instructions == null) return f;
        Map<LabelNode, Integer> at = new HashMap<LabelNode, Integer>();
        int idx = 0;
        for (AbstractInsnNode i = m.instructions.getFirst(); i != null; i = i.getNext(), idx++)
            if (i instanceof LabelNode) at.put((LabelNode) i, idx);
        idx = 0;
        for (AbstractInsnNode i = m.instructions.getFirst(); i != null; i = i.getNext(), idx++) {
            int op = i.getOpcode();
            if (op >= 0) f.instructions++;
            if (i instanceof MethodInsnNode) {
                MethodInsnNode mi = (MethodInsnNode) i;
                f.calls.add(mi.owner + "." + mi.name);
                f.calls.add(mi.owner + "." + mi.name + mi.desc);
                if (op == Opcodes.INVOKESTATIC && mi.desc.equals("()J")) f.clockCalls++;
            } else if (i instanceof TypeInsnNode && op == Opcodes.NEW) {
                f.news.add(((TypeInsnNode) i).desc);
            } else if (i instanceof JumpInsnNode) {
                Integer target = at.get(((JumpInsnNode) i).label);
                if (target != null && target < idx) f.loop = true;
            } else if (i instanceof FieldInsnNode) {
                FieldInsnNode fi = (FieldInsnNode) i;
                if (op == Opcodes.GETFIELD && fi.owner.equals(owner) && fi.desc.equals("D")) f.ownDoubleReads++;
            } else if (i instanceof LdcInsnNode) {
                Object c = ((LdcInsnNode) i).cst;
                if (c instanceof Long) f.longs.add((Long) c);
                else if (c instanceof Integer) f.ints.add((Integer) c);
            } else if (i instanceof IntInsnNode && (op == Opcodes.SIPUSH || op == Opcodes.BIPUSH)) {
                f.ints.add(((IntInsnNode) i).operand);
            } else if (op >= Opcodes.ICONST_M1 && op <= Opcodes.ICONST_5) {
                f.ints.add(op - Opcodes.ICONST_0);
            } else if (op == Opcodes.LCONST_0 || op == Opcodes.LCONST_1) {
                f.longs.add((long) (op - Opcodes.LCONST_0));
            }
            switch (op) {
                case Opcodes.DCMPL: case Opcodes.DCMPG: f.dcmp++; break;
                case Opcodes.DMUL: f.dmul++; f.darith++; break;
                case Opcodes.DADD: case Opcodes.DSUB: case Opcodes.DDIV: f.darith++; break;
                default:
            }
        }
        return f;
    }

    /** Every class name in the constant pool (CONSTANT_Class), read without parsing code; used for reference counts and prefilters. */
    public static void classRefs(ClassReader r, Collection<String> out) {
        char[] buf = new char[r.getMaxStringLength()];
        for (int k = 1; k < r.getItemCount(); k++) {
            int off = r.getItem(k);
            if (off == 0) continue;
            if (r.readByte(off - 1) == 7) {
                String c = r.readUTF8(off, buf);
                if (c != null) out.add(c);
            }
        }
    }

    /** Every UTF8 constant in the pool (names, descriptors, strings). */
    public static void utf8s(ClassReader r, Collection<String> out) {
        char[] buf = new char[r.getMaxStringLength()];
        for (int k = 1; k < r.getItemCount(); k++) {
            int off = r.getItem(k);
            if (off == 0) continue;
            if (r.readByte(off - 1) == 1) out.add(readUtf(r, off, buf));
        }
    }

    private static String readUtf(ClassReader r, int itemOffset, char[] buf) {
        // readUTF8(offset) expects the offset of a u2 index pointing at a UTF8 entry; for a UTF8 entry itself we decode in place.
        int len = r.readUnsignedShort(itemOffset);
        StringBuilder b = new StringBuilder(len);
        int p = itemOffset + 2, end = p + len;
        while (p < end) {
            int c = r.readByte(p++) & 0xFF;
            if ((c & 0x80) == 0) b.append((char) c);
            else if ((c & 0xE0) == 0xC0) b.append((char) (((c & 0x1F) << 6) | (r.readByte(p++) & 0x3F)));
            else { b.append((char) (((c & 0xF) << 12) | ((r.readByte(p) & 0x3F) << 6) | (r.readByte(p + 1) & 0x3F))); p += 2; }
        }
        return b.toString();
    }
}
