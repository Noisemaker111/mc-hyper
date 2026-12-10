// Symbolic bytecode evaluator: runs one path through a method on expression trees instead of values, so a patch can prove what a method computes and which side effects a path has.
package mchyper.patch;

import java.util.*;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.Type;
import org.objectweb.asm.tree.*;

public final class Sym implements Opcodes {
    /** An expression: a parameter, constant, field read, call, arithmetic, cast, or an object allocated on this path. */
    public static final class Val {
        public enum K { PARAM, CONST, FIELD, SFIELD, CALL, OP, CAST, NEW }
        public final K k;
        public final int index, op;          // PARAM slot index; OP/CALL opcode
        public final Object cst;             // CONST value (Integer, Long, Float, Double, String, null)
        public final String owner, name, desc, type; // FIELD/CALL member; type = JVM descriptor of the value
        public final boolean itf;
        public final Val[] args;             // FIELD: [receiver]; CALL: [receiver?, args...]; OP: operands; CAST: [value]
        final Map<String, Val> fields;       // NEW: fields written by its constructor

        Val(K k, int index, int op, Object cst, String owner, String name, String desc, boolean itf, String type, Val... args) {
            this.k = k; this.index = index; this.op = op; this.cst = cst; this.owner = owner; this.name = name; this.desc = desc;
            this.itf = itf; this.type = type; this.args = args; this.fields = k == K.NEW ? new HashMap<String, Val>() : null;
        }

        public static Val param(int slot, String type) { return new Val(K.PARAM, slot, 0, null, null, null, null, false, type); }
        static Val cst(Object v, String type) { return new Val(K.CONST, 0, 0, v, null, null, null, false, type); }
        static Val op(int op, String type, Val... a) { return new Val(K.OP, 0, op, null, null, null, null, false, type, a); }

        public boolean same(Val o) {
            if (this == o) return true;
            if (o == null || k != o.k || index != o.index || op != o.op || itf != o.itf || k == K.NEW) return false;
            if (!Objects.equals(cst, o.cst) || !Objects.equals(owner, o.owner) || !Objects.equals(name, o.name)
                || !Objects.equals(desc, o.desc) || !Objects.equals(type, o.type) || args.length != o.args.length) return false;
            for (int i = 0; i < args.length; i++) if (!args[i].same(o.args[i])) return false;
            return true;
        }

        /** Parameter slots this expression reads (allocations count as slot -1). */
        public Set<Integer> deps() { Set<Integer> s = new TreeSet<Integer>(); deps(s); return s; }
        private void deps(Set<Integer> s) {
            if (k == K.PARAM) s.add(index);
            if (k == K.NEW) s.add(-1);
            for (Val a : args) a.deps(s);
        }

        @Override public String toString() {
            switch (k) {
                case PARAM: return "p" + index;
                case CONST: return String.valueOf(cst);
                case FIELD: return args[0] + "." + name;
                case SFIELD: return owner.substring(owner.lastIndexOf('/') + 1) + "." + name;
                case CALL: {
                    StringBuilder b = new StringBuilder(op == INVOKESTATIC ? owner.substring(owner.lastIndexOf('/') + 1) : String.valueOf(args[0])).append('.').append(name).append('(');
                    for (int i = op == INVOKESTATIC ? 0 : 1; i < args.length; i++) b.append(i > (op == INVOKESTATIC ? 0 : 1) ? "," : "").append(args[i]);
                    return b.append(')').toString();
                }
                case OP: return args.length == 1 ? OPS[op] + "(" + args[0] + ")" : "(" + args[0] + " " + OPS[op] + " " + args[1] + ")";
                case CAST: return "(" + name + ")" + args[0];
                default: return "new " + owner;
            }
        }
    }

    static final String[] OPS = new String[256];
    static {
        OPS[IADD] = "+"; OPS[LADD] = "+L"; OPS[DADD] = "+D"; OPS[FADD] = "+F"; OPS[ISUB] = "-"; OPS[LSUB] = "-L"; OPS[DSUB] = "-D"; OPS[FSUB] = "-F";
        OPS[IMUL] = "*"; OPS[LMUL] = "*L"; OPS[DMUL] = "*D"; OPS[FMUL] = "*F"; OPS[IDIV] = "/"; OPS[DDIV] = "/D"; OPS[ISHL] = "<<"; OPS[ISHR] = ">>";
        OPS[INEG] = "neg"; OPS[DNEG] = "negD"; OPS[I2D] = "i2d"; OPS[I2L] = "i2l"; OPS[L2D] = "l2d"; OPS[F2D] = "f2d"; OPS[D2I] = "d2i"; OPS[D2F] = "d2f";
        OPS[I2F] = "i2f"; OPS[DCMPG] = "cmpg"; OPS[DCMPL] = "cmpl"; OPS[IAND] = "&"; OPS[IOR] = "|";
    }

    public static final class Fail extends Exception {
        public Fail(String m) { super(m); }
        @Override public synchronized Throwable fillInStackTrace() { return this; }
    }

    /** Class bytes for following calls into other classes; null when unavailable. */
    public interface Classes { ClassNode get(String internalName); }

    /** Decides branches and calls the generic rules cannot. */
    public interface Policy {
        /** 1 = jump taken, 0 = fall through, -1 = cannot decide (the run fails). */
        int branch(Sym s, JumpInsnNode j, Val a, Val b, int depth) throws Fail;
        /** A call returning void (other than constructors of objects allocated on this path): inline it, or fail. */
        boolean inlineVoid(MethodInsnNode m, Val[] args, int depth);
        /** A call whose value is used: return null to keep it as an opaque CALL, or fail. */
        void valueCall(MethodInsnNode m, Val[] args, int depth) throws Fail;
    }

    public final Classes classes;
    private int steps;

    public Sym(Classes classes) { this.classes = classes; }

    public static MethodNode find(ClassNode c, String name, String desc) {
        if (c != null) for (MethodNode m : c.methods) if (m.name.equals(name) && m.desc.equals(desc)) return m;
        return null;
    }

    public static AbstractInsnNode real(AbstractInsnNode p) {
        while (p != null && p.getOpcode() < 0) p = p.getNext();
        return p;
    }

    /** Initial locals for a method: receiver (when not static) then its parameters, as the given values. */
    public static Val[] locals(MethodNode m, Val... params) throws Fail {
        Val[] loc = new Val[Math.max(m.maxLocals, 1) + 2];
        int slot = 0, i = 0;
        if ((m.access & ACC_STATIC) == 0) loc[slot++] = params[i++];
        for (Type t : Type.getArgumentTypes(m.desc)) {
            if (i >= params.length) throw new Fail("missing argument for " + m.name);
            loc[slot] = params[i++];
            slot += t.getSize();
        }
        return loc;
    }

    /** Runs {@code m} from its first instruction; returns the returned value, or null for void. */
    public Val run(String owner, MethodNode m, Val[] loc, Policy p, int depth) throws Fail {
        if (depth > 6) throw new Fail("call depth over 6 in " + owner + "." + m.name);
        if ((m.access & (ACC_ABSTRACT | ACC_NATIVE)) != 0 || m.instructions.size() == 0) throw new Fail(owner + "." + m.name + " has no body");
        Deque<Val> st = new ArrayDeque<Val>();
        AbstractInsnNode at = m.instructions.getFirst();
        while (true) {
            at = real(at);
            if (at == null) throw new Fail("fell off the end of " + m.name);
            if (++steps > 20000) throw new Fail("path longer than 20000 instructions (loop?)");
            int op = at.getOpcode();
            AbstractInsnNode next = at.getNext();
            switch (op) {
                case NOP: break;
                case ACONST_NULL: st.push(Val.cst(null, "Ljava/lang/Object;")); break;
                case ICONST_M1: case ICONST_0: case ICONST_1: case ICONST_2: case ICONST_3: case ICONST_4: case ICONST_5:
                    st.push(Val.cst(op - ICONST_0, "I")); break;
                case LCONST_0: case LCONST_1: st.push(Val.cst((long) (op - LCONST_0), "J")); break;
                case FCONST_0: case FCONST_1: case FCONST_2: st.push(Val.cst((float) (op - FCONST_0), "F")); break;
                case DCONST_0: case DCONST_1: st.push(Val.cst((double) (op - DCONST_0), "D")); break;
                case BIPUSH: case SIPUSH: st.push(Val.cst(((IntInsnNode) at).operand, "I")); break;
                case LDC: {
                    Object c = ((LdcInsnNode) at).cst;
                    String t = c instanceof Integer ? "I" : c instanceof Long ? "J" : c instanceof Float ? "F" : c instanceof Double ? "D" : c instanceof String ? "Ljava/lang/String;" : null;
                    if (t == null) throw new Fail("ldc of " + c.getClass().getSimpleName());
                    st.push(Val.cst(c, t));
                    break;
                }
                case ILOAD: case LLOAD: case FLOAD: case DLOAD: case ALOAD: {
                    Val v = loc[((VarInsnNode) at).var];
                    if (v == null) throw new Fail("read of unset local " + ((VarInsnNode) at).var);
                    st.push(v);
                    break;
                }
                case ISTORE: case LSTORE: case FSTORE: case DSTORE: case ASTORE: loc[((VarInsnNode) at).var] = pop(st); break;
                case POP: {
                    Val v = pop(st);
                    if (v.k == Val.K.CALL) throw new Fail("result of " + v.name + " discarded (called for its side effect)");
                    break;
                }
                case DUP: st.push(st.peek()); break;
                case GETFIELD: {
                    FieldInsnNode f = (FieldInsnNode) at;
                    Val r = pop(st);
                    Val w = r.k == Val.K.NEW ? r.fields.get(f.name) : null;
                    st.push(w != null ? w : new Val(Val.K.FIELD, 0, op, null, f.owner, f.name, f.desc, false, f.desc, r));
                    break;
                }
                case GETSTATIC: {
                    FieldInsnNode f = (FieldInsnNode) at;
                    st.push(new Val(Val.K.SFIELD, 0, op, null, f.owner, f.name, f.desc, false, f.desc));
                    break;
                }
                case PUTFIELD: {
                    FieldInsnNode f = (FieldInsnNode) at;
                    Val v = pop(st), r = pop(st);
                    throw new Fail("writes field " + f.owner + "." + f.name + " of " + r);
                }
                case PUTSTATIC: case IASTORE: case LASTORE: case FASTORE: case DASTORE: case AASTORE: case BASTORE: case CASTORE: case SASTORE:
                case MONITORENTER: case MONITOREXIT: case ATHROW: case INVOKEDYNAMIC: case NEWARRAY: case ANEWARRAY: case MULTIANEWARRAY:
                    throw new Fail("opcode " + op + " on the path");
                case CHECKCAST: {
                    Val v = pop(st);
                    String t = ((TypeInsnNode) at).desc;
                    st.push(new Val(Val.K.CAST, 0, op, null, null, t, null, false, t.startsWith("[") ? t : "L" + t + ";", v));
                    break;
                }
                case NEW: st.push(new Val(Val.K.NEW, 0, op, null, ((TypeInsnNode) at).desc, null, null, false, "L" + ((TypeInsnNode) at).desc + ";")); break;
                case IADD: case ISUB: case IMUL: case IAND: case IOR: case ISHL: case ISHR: bin(st, op, "I"); break;
                case LADD: case LSUB: case LMUL: bin(st, op, "J"); break;
                case DADD: case DSUB: case DMUL: case DDIV: bin(st, op, "D"); break;
                case FADD: case FSUB: case FMUL: bin(st, op, "F"); break;
                case DCMPG: case DCMPL: bin(st, op, "I"); break;
                case INEG: st.push(Val.op(op, "I", pop(st))); break;
                case DNEG: st.push(Val.op(op, "D", pop(st))); break;
                case I2D: case L2D: case F2D: st.push(Val.op(op, "D", pop(st))); break;
                case I2L: st.push(Val.op(op, "J", pop(st))); break;
                case I2F: case D2F: st.push(Val.op(op, "F", pop(st))); break;
                case D2I: st.push(Val.op(op, "I", pop(st))); break;
                case GOTO: next = ((JumpInsnNode) at).label; break;
                case IFEQ: case IFNE: case IFLT: case IFGE: case IFGT: case IFLE: case IFNULL: case IFNONNULL:
                case IF_ICMPEQ: case IF_ICMPNE: case IF_ICMPLT: case IF_ICMPGE: case IF_ICMPGT: case IF_ICMPLE: case IF_ACMPEQ: case IF_ACMPNE: {
                    JumpInsnNode j = (JumpInsnNode) at;
                    boolean two = op >= IF_ICMPEQ && op <= IF_ACMPNE;
                    Val b = two ? pop(st) : null, a = pop(st);
                    int d = constBranch(op, a, b);
                    if (d < 0) d = p.branch(this, j, a, b, depth);
                    if (d < 0) {
                        // a guard with an immediate return on one side: that side does nothing, so following the other is sound
                        boolean retJump = isReturn(j.label), retFall = isReturn(next);
                        if (retJump != retFall) d = retJump ? 0 : 1;
                    }
                    if (d < 0) throw new Fail("cannot decide branch " + op + " on " + a + (b != null ? ", " + b : ""));
                    if (d == 1) next = j.label;
                    break;
                }
                case INVOKEVIRTUAL: case INVOKESPECIAL: case INVOKESTATIC: case INVOKEINTERFACE: {
                    MethodInsnNode mi = (MethodInsnNode) at;
                    Type[] at2 = Type.getArgumentTypes(mi.desc);
                    int n = at2.length + (op == INVOKESTATIC ? 0 : 1);
                    Val[] args = new Val[n];
                    for (int i = n - 1; i >= 0; i--) args[i] = pop(st);
                    Type ret = Type.getReturnType(mi.desc);
                    if (mi.name.equals("<init>")) {
                        if (args[0].k != Val.K.NEW) throw new Fail("constructor call on " + args[0]);
                        if (mi.owner.equals("java/lang/Object")) break;
                        ClassNode cn = classes.get(mi.owner);
                        MethodNode ctor = find(cn, mi.name, mi.desc);
                        if (ctor == null) throw new Fail("constructor " + mi.owner + mi.desc + " unavailable");
                        Sym.Val[] cl = locals(ctor, args);
                        ctorRun(mi.owner, ctor, cl, args[0], depth + 1);
                        break;
                    }
                    if (ret.getSort() == Type.VOID) {
                        if (!p.inlineVoid(mi, args, depth)) throw new Fail("void call " + mi.owner + "." + mi.name + mi.desc + " (a side effect)");
                        ClassNode cn = classes.get(mi.owner);
                        MethodNode callee = find(cn, mi.name, mi.desc);
                        if (callee == null) throw new Fail("cannot read " + mi.owner + "." + mi.name);
                        run(mi.owner, callee, locals(callee, args), p, depth + 1);
                        break;
                    }
                    p.valueCall(mi, args, depth);
                    st.push(new Val(Val.K.CALL, 0, op, null, mi.owner, mi.name, mi.desc, mi.itf, ret.getDescriptor(), args));
                    break;
                }
                case RETURN: return null;
                case IRETURN: case LRETURN: case FRETURN: case DRETURN: case ARETURN: return pop(st);
                default: throw new Fail("unsupported opcode " + op);
            }
            at = next;
        }
    }

    private void ctorRun(String owner, MethodNode m, Val[] loc, Val obj, int depth) throws Fail {
        // same as run(), except PUTFIELD on the receiver records into obj's fields
        Deque<Val> st = new ArrayDeque<Val>();
        loc[0] = obj;
        for (AbstractInsnNode at = real(m.instructions.getFirst()); ; at = real(at.getNext())) {
            if (at == null || ++steps > 20000) throw new Fail("bad constructor " + owner);
            int op = at.getOpcode();
            switch (op) {
                case ILOAD: case LLOAD: case FLOAD: case DLOAD: case ALOAD: st.push(loc[((VarInsnNode) at).var]); break;
                case INVOKESPECIAL: {
                    MethodInsnNode mi = (MethodInsnNode) at;
                    if (!mi.name.equals("<init>") || !mi.owner.equals("java/lang/Object") || pop(st) != obj) throw new Fail("constructor " + owner + " calls " + mi.owner + "." + mi.name);
                    break;
                }
                case PUTFIELD: {
                    FieldInsnNode f = (FieldInsnNode) at;
                    Val v = pop(st), r = pop(st);
                    if (r != obj || !f.owner.equals(owner)) throw new Fail("constructor " + owner + " writes " + f.owner + "." + f.name);
                    obj.fields.put(f.name, v);
                    break;
                }
                case RETURN: return;
                default: throw new Fail("constructor " + owner + " does more than store its arguments (opcode " + op + ")");
            }
        }
    }

    /**
     * The value of field {@code name} of {@code v}: when v is a call, follows the callee (and the calls it returns) into its
     * class until an allocation whose constructor stored that field. Unresolvable reads stay opaque FIELD nodes.
     */
    public Val field(Val v, String owner, String name, String desc, int depth) throws Fail {
        if (v.k == Val.K.NEW) {
            Val f = v.fields.get(name);
            if (f == null) throw new Fail("new " + v.owner + " never sets " + name);
            return f;
        }
        if (v.k == Val.K.CALL && v.op != INVOKESTATIC && depth < 6) {
            ClassNode cn = classes.get(v.owner);
            MethodNode m = find(cn, v.name, v.desc);
            if (m != null && (m.access & (ACC_ABSTRACT | ACC_NATIVE)) == 0 && m.instructions.size() < 200 && returnsFresh(cn, m)) {
                Policy pure = new Policy() {
                    @Override public int branch(Sym s, JumpInsnNode j, Val a, Val b, int d) { return -1; }
                    @Override public boolean inlineVoid(MethodInsnNode mi, Val[] args, int d) { return false; }
                    @Override public void valueCall(MethodInsnNode mi, Val[] args, int d) {}
                };
                Val r = run(v.owner, m, locals(m, v.args), pure, depth + 1);
                if (r != null) return field(r, owner, name, desc, depth + 1);
            }
        }
        return new Val(Val.K.FIELD, 0, GETFIELD, null, owner, name, desc, false, desc, v);
    }

    /** Only methods that build their result (new, or a call on their own class) are followed, never ones returning stored state. */
    private static boolean returnsFresh(ClassNode cn, MethodNode m) {
        for (AbstractInsnNode p = m.instructions.getFirst(); p != null; p = p.getNext()) {
            if (p.getOpcode() == ARETURN) {
                AbstractInsnNode q = p.getPrevious();
                while (q != null && q.getOpcode() < 0) q = q.getPrevious();
                if (q == null) return false;
                if (q.getOpcode() == INVOKESPECIAL && ((MethodInsnNode) q).name.equals("<init>")) continue;
                if (q instanceof MethodInsnNode && ((MethodInsnNode) q).owner.equals(cn.name)) continue;
                return false;
            }
        }
        return true;
    }

    /** a + (-b) and (-b) + a become a - b (IEEE 754 defines subtraction that way, so the value is identical). */
    public static Val normalize(Val v) {
        if (v.args.length == 0) return v;
        Val[] a = new Val[v.args.length];
        boolean changed = false;
        for (int i = 0; i < a.length; i++) { a[i] = normalize(v.args[i]); changed |= a[i] != v.args[i]; }
        if (v.k == Val.K.OP && v.op == DADD) {
            if (a[1].k == Val.K.OP && a[1].op == DNEG) return Val.op(DSUB, "D", a[0], a[1].args[0]);
            if (a[0].k == Val.K.OP && a[0].op == DNEG) return Val.op(DSUB, "D", a[1], a[0].args[0]);
        }
        if (!changed) return v;
        return new Val(v.k, v.index, v.op, v.cst, v.owner, v.name, v.desc, v.itf, v.type, a);
    }

    /** Replaces every FIELD read of a call result by what {@link #field} resolves it to. */
    public Val resolve(Val v) throws Fail {
        if (v.args.length == 0) return v;
        Val[] a = new Val[v.args.length];
        for (int i = 0; i < a.length; i++) a[i] = resolve(v.args[i]);
        if (v.k == Val.K.FIELD && a[0].k == Val.K.CALL) return field(a[0], v.owner, v.name, v.desc, 0);
        return new Val(v.k, v.index, v.op, v.cst, v.owner, v.name, v.desc, v.itf, v.type, a);
    }

    private static Val pop(Deque<Val> st) throws Fail {
        Val v = st.poll();
        if (v == null) throw new Fail("stack underflow");
        return v;
    }

    private static void bin(Deque<Val> st, int op, String type) throws Fail {
        Val b = pop(st), a = pop(st);
        st.push(Val.op(op, type, a, b));
    }

    private static boolean isReturn(AbstractInsnNode p) {
        p = real(p);
        return p != null && p.getOpcode() == RETURN;
    }

    private static int constBranch(int op, Val a, Val b) {
        if (a.k != Val.K.CONST || (b != null && b.k != Val.K.CONST)) return -1;
        if (op == IFNULL) return a.cst == null ? 1 : 0;
        if (op == IFNONNULL) return a.cst != null ? 1 : 0;
        if (!(a.cst instanceof Integer) || (b != null && !(b.cst instanceof Integer))) return -1;
        int x = (Integer) a.cst, y = b == null ? 0 : (Integer) b.cst;
        switch (op) {
            case IFEQ: case IF_ICMPEQ: return x == y ? 1 : 0;
            case IFNE: case IF_ICMPNE: return x != y ? 1 : 0;
            case IFLT: case IF_ICMPLT: return x < y ? 1 : 0;
            case IFGE: case IF_ICMPGE: return x >= y ? 1 : 0;
            case IFGT: case IF_ICMPGT: return x > y ? 1 : 0;
            case IFLE: case IF_ICMPLE: return x <= y ? 1 : 0;
            default: return -1;
        }
    }
}
