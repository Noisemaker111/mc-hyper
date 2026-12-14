// Proves, from bytecode alone, that a per-(entity, player) tracking update is a circle range test that does nothing for out-of-range unseen pairs, and generates the accessors the native mask needs.
package mchyper.patch;

import java.util.*;
import mchyper.patch.Sym.Fail;
import mchyper.patch.Sym.Val;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

/**
 * The shape, as 1.18+ {@code ChunkMap.TrackedEntity.updatePlayer} has it (names here only for the reader; nothing matches them):
 * {@code d = P(player) - E(this)} on two double fields, {@code r = (double) Math.min(A, B)},
 * {@code if (dx*dx + dz*dz <= r*r && ...) {add path} else {if (set.remove(key)) {...}}}. The evaluator follows the
 * out-of-range path and requires that its only effect is {@code set.remove(key)} guarding everything else; then for a pair
 * with {@code dx*dx + dz*dz > B*B} (B the player-only bound) and {@code !set.contains(key)} the method provably does nothing
 * and may be skipped. Assumptions the proof cannot see: calls used for their value before the compare are side-effect free,
 * the position type is not subclassed with other arithmetic, and the other range operand A is not negative.
 */
public final class TrackShape implements Opcodes {
    public static final class Spec {
        public String t, u, udesc, p;     // tracker class, its update method, the player type (internal names)
        public Val ex, ez, px, pz;        // positions: p0 = tracker entry, p1 = player
        public Val range;                 // int bound B on the effective range, reading only p1 and {@link #owner}
        public Val owner;                 // the one object B reads through the entry (e.g. its outer instance), or null
        public Val seenSet, seenKey;      // set.remove(key) on the out-of-range path, or null when that path does nothing at all
        public String setOwner;
        public boolean setItf;
        public String summary;
        // pass 2 (TrackStore): ex = pos.fx, ez = pos.fz with pos = ent.getter() or ent.field, ent = p0.field; null p2fail = proved
        public Val ent, pos;
        public String fxOwner, fx, fz;
        public String seenField, seenFieldDesc;
        public String p2fail;
        /**
         * Residual mode: the out-of-range path does more than remove the key (mods' hooks rewrite the range flag after the
         * compare, or add per-pair work). A pair the mask skips then runs {@link #FAR}, the stock update copied into the tracker
         * class with only the proved compare replaced by its out-of-range result, so every hook runs for it exactly as in stock.
         */
        public boolean residual;
        public String residualWhy;         // what on the out-of-range path the strict proof could not cover
        public int cmpAt, cmpOp;           // the compare instruction (ordinal among real instructions of the update) and its opcode
        public Val cmpD, cmpRR;            // the compare's operands as stock computes them: d1 and r*r (for the shadow's inRange)
    }

    /** The residual copy of the update, added to the tracker class as it is defined (see {@link #addFar}). */
    public static final String FAR = "mchyper$far";

    private TrackShape() {}

    /** A failure on the out-of-range path, after the range compare was proved: the residual mode can still cover it. */
    static final class PastCompare extends Fail {
        PastCompare(String m) { super(m); }
    }

    public static Spec analyze(Sym.Classes classes, String t, String u, String udesc) throws Fail {
        try {
            return analyze(classes, t, u, udesc, null);
        } catch (PastCompare f) {
            return analyze(classes, t, u, udesc, f.getMessage());
        }
    }

    /** residualWhy null: the strict proof (a skipped pair does nothing); else residual mode, for that reason. */
    private static Spec analyze(Sym.Classes classes, String t, String u, String udesc, String residualWhy) throws Fail {
        final boolean residual = residualWhy != null;
        ClassNode tc = classes.get(t);
        if (tc == null) throw new Fail("cannot read " + t);
        final MethodNode m = Sym.find(tc, u, udesc);
        if (m == null || (m.access & ACC_STATIC) != 0) throw new Fail(t + "." + u + udesc + " not found");
        Type[] at = Type.getArgumentTypes(udesc);
        if (at.length != 1 || at[0].getSort() != Type.OBJECT || Type.getReturnType(udesc).getSort() != Type.VOID) throw new Fail("not (Player)V");
        final Val te = Val.param(0, "L" + t + ";"), player = Val.param(1, at[0].getDescriptor());
        final Spec s = new Spec();
        s.t = t; s.u = u; s.udesc = udesc; s.p = at[0].getInternalName();
        s.residual = residual;
        s.residualWhy = residualWhy;
        final Val[] cmp = new Val[2];      // d1, r*r
        final boolean[] out = {false};
        final Sym sym = new Sym(classes);
        Sym.Policy policy = new Sym.Policy() {
            @Override public int branch(Sym y, JumpInsnNode j, Val a, Val b, int depth) throws Fail {
                int op = j.getOpcode();
                if (!out[0] && b == null && a.k == Val.K.OP && (a.op == DCMPG || a.op == DCMPL)) {
                    Val l = a.args[0], r = a.args[1];
                    // the out-of-range side must also be where NaN goes, as the native compare treats NaN as out of range
                    int taken;
                    if (a.op == DCMPG && square(r) && !square(l) && (op == IFGT || op == IFLE)) { cmp[0] = l; cmp[1] = r; taken = op == IFGT ? 1 : 0; }
                    else if (a.op == DCMPL && square(l) && !square(r) && (op == IFLT || op == IFGE)) { cmp[0] = r; cmp[1] = l; taken = op == IFLT ? 1 : 0; }
                    else throw new Fail("range compare " + a + " opcode " + op + " sends NaN or equality to the other side");
                    if (residual) {
                        // the residual copy replaces this very instruction, so it must be the compare the branch tests
                        if (depth != 0) throw new Fail("the range compare is in a callee, so a copy of the update cannot fix it");
                        AbstractInsnNode c = prevReal(j);
                        if (c == null || c.getOpcode() != a.op) throw new Fail("the range compare is not right before its branch");
                        s.cmpAt = ordinal(m, c);
                        s.cmpOp = a.op;
                    }
                    out[0] = true;
                    return taken;
                }
                if (out[0] && b == null && (op == IFEQ || op == IFNE) && a.k == Val.K.CALL && removal(a)) {
                    if (s.seenSet != null) throw new Fail("two removals on the out-of-range path");
                    s.seenSet = a.args[0]; s.seenKey = a.args[1]; s.setOwner = a.owner; s.setItf = a.itf;
                    return op == IFEQ ? 1 : 0; // the key is absent: remove returned false
                }
                // residual mode only looks for the watcher set past the compare (pass 2's bits; never for exactness): a flag a
                // hook returned is followed as false, the path where the hooks left the pair out of range
                if (residual && out[0] && b == null && (op == IFEQ || op == IFNE) && a.k == Val.K.CALL && "Z".equals(a.type)) return op == IFEQ ? 1 : 0;
                return -1;
            }

            @Override public boolean inlineVoid(MethodInsnNode mi, Val[] args, int depth) {
                return out[0] && mi.getOpcode() != INVOKESTATIC && mi.owner.equals(t) && args[0] == te;
            }

            @Override public void valueCall(MethodInsnNode mi, Val[] args, int depth) throws Fail {
                if (out[0] && !residual && !(mi.owner.startsWith("java/util/") && mi.name.equals("remove") && mi.desc.equals("(Ljava/lang/Object;)Z")))
                    throw new Fail("out-of-range path calls " + mi.owner + "." + mi.name + mi.desc);
            }
        };
        try {
            sym.run(t, m, Sym.locals(m, te, player), policy, 0);
        } catch (Fail f) {
            if (!out[0]) throw f;
            if (!residual) throw new PastCompare(f.getMessage());
            // residual mode: the scan for the watcher set ended; what the path does past the compare runs as stock code
        }
        if (!out[0]) throw new Fail("no squared-distance compare on the path");
        if (residual) {
            onlyOnce(m, s.cmpAt);
            s.cmpD = cmp[0];
            s.cmpRR = cmp[1];
        }

        // r*r: r = (double) R; R = Math.min(A, B) or one bound
        Val rInt = cmp[1].args[0].args[0];
        List<Val> cands = new ArrayList<Val>();
        if (rInt.k == Val.K.CALL && rInt.op == INVOKESTATIC && rInt.owner.equals("java/lang/Math") && rInt.name.equals("min") && rInt.desc.equals("(II)I")) {
            cands.add(rInt.args[0]); cands.add(rInt.args[1]);
        } else cands.add(rInt);
        for (Val c : cands) {
            if (!"I".equals(c.type)) continue;
            List<Val> owners = new ArrayList<Val>();
            if (!playerOnly(c, te, owners)) continue;
            for (Val o : owners) if (!o.same(owners.get(0))) { owners = null; break; }
            if (owners == null) continue;
            if (s.range != null) throw new Fail("both range operands read only the player: " + cands);
            s.range = c;
            s.owner = owners.isEmpty() ? null : owners.get(0);
        }
        if (s.range == null) throw new Fail("no range bound that reads only the player: " + rInt);

        // d1 = dx*dx + dz*dz, dx = P - E on one double each
        Val d1 = Sym.normalize(sym.resolve(cmp[0]));
        if (d1.k != Val.K.OP || d1.op != DADD) throw new Fail("distance is not a sum: " + d1);
        Val[] dx = diff(d1.args[0], te, player), dz = diff(d1.args[1], te, player);
        if (dx[0].same(dz[0]) || dx[1].same(dz[1])) throw new Fail("both terms read the same coordinate: " + d1);
        s.px = dx[0]; s.ex = dx[1]; s.pz = dz[0]; s.ez = dz[1];
        pass2(s, te);
        s.summary = "d = " + d1 + " <= (double)" + rInt + "^2; mask bound B = " + s.range
            + (s.residual ? "; out-of-range path does more than a removal (" + s.residualWhy + "), so a skipped pair runs the stock update with only this compare fixed to out of range ("
                + FAR + ", every injected call still runs per pair)" + (s.seenSet != null ? "; watcher set " + s.seenSet + " keyed by " + s.seenKey : "")
              : s.seenSet != null ? "; out-of-range path only " + s.seenSet + ".remove(" + s.seenKey + ")" : "; out-of-range path does nothing");
        return s;
    }

    private static AbstractInsnNode prevReal(AbstractInsnNode p) {
        p = p == null ? null : p.getPrevious();
        while (p != null && p.getOpcode() < 0) p = p.getPrevious();
        return p;
    }

    /** Position of a real instruction among the method's real instructions: stable whether frames and debug info were read. */
    static int ordinal(MethodNode m, AbstractInsnNode x) {
        int k = 0;
        for (AbstractInsnNode p = m.instructions.getFirst(); p != null; p = p.getNext()) {
            if (p == x) return k;
            if (p.getOpcode() >= 0) k++;
        }
        return -1;
    }

    /**
     * The compare runs at most once per call, and only at the end of the path the proof walked: no jump, switch or exception
     * handler lands at or before it except forward jumps from before it (which the proof decided: constant, or a guard that
     * returns). A loop around the compare could run it again with other values, which the mask says nothing about.
     */
    static void onlyOnce(MethodNode m, int cmpAt) throws Fail {
        Map<LabelNode, Integer> at = new HashMap<LabelNode, Integer>();
        int k = 0;
        for (AbstractInsnNode p = m.instructions.getFirst(); p != null; p = p.getNext()) {
            if (p instanceof LabelNode) at.put((LabelNode) p, k);
            if (p.getOpcode() >= 0) k++;
        }
        k = 0;
        for (AbstractInsnNode p = m.instructions.getFirst(); p != null; p = p.getNext()) {
            if (p.getOpcode() < 0) continue;
            List<LabelNode> to = new ArrayList<LabelNode>();
            if (p instanceof JumpInsnNode) to.add(((JumpInsnNode) p).label);
            if (p instanceof TableSwitchInsnNode) { to.add(((TableSwitchInsnNode) p).dflt); to.addAll(((TableSwitchInsnNode) p).labels); }
            if (p instanceof LookupSwitchInsnNode) { to.add(((LookupSwitchInsnNode) p).dflt); to.addAll(((LookupSwitchInsnNode) p).labels); }
            for (LabelNode l : to) {
                int target = at.get(l);
                if (target <= cmpAt && target <= k) throw new Fail("a backward jump reaches the range compare, which could run twice");
            }
            k++;
        }
        for (TryCatchBlockNode b : m.tryCatchBlocks)
            if (at.get(b.handler) <= cmpAt) throw new Fail("an exception handler before the range compare could run it again");
    }

    /**
     * Adds {@link #FAR} to the tracker class as it is defined: the proved update copied instruction for instruction (frames,
     * handlers and line numbers kept), except the range compare, which becomes its out-of-range result. The stack shape at
     * every instruction is the stock one, so the stock frames stay valid. False when the bytes are not the ones proved.
     */
    public static boolean addFar(ClassNode cn, Spec s) {
        MethodNode m = Sym.find(cn, s.u, s.udesc);
        if (m == null || Sym.find(cn, FAR, s.udesc) != null || !s.residual) return false;
        MethodNode f = new MethodNode(ACC_PUBLIC | ACC_SYNTHETIC | (m.access & ACC_STRICT), FAR, m.desc, m.signature,
            m.exceptions == null ? null : m.exceptions.toArray(new String[0]));
        Map<LabelNode, LabelNode> map = new HashMap<LabelNode, LabelNode>();
        for (AbstractInsnNode p = m.instructions.getFirst(); p != null; p = p.getNext()) if (p instanceof LabelNode) map.put((LabelNode) p, new LabelNode());
        int k = 0;
        boolean replaced = false;
        for (AbstractInsnNode p = m.instructions.getFirst(); p != null; p = p.getNext()) {
            if (p.getOpcode() >= 0 && k++ == s.cmpAt) {
                if (p.getOpcode() != s.cmpOp) return false;
                // d and r*r are dropped and the compare's result for d > r*r (or NaN) is pushed: 1 for dcmpg, -1 for dcmpl
                f.instructions.add(new InsnNode(POP2));
                f.instructions.add(new InsnNode(POP2));
                f.instructions.add(new InsnNode(s.cmpOp == DCMPG ? ICONST_1 : ICONST_M1));
                replaced = true;
                continue;
            }
            f.instructions.add(p.clone(map));
        }
        if (!replaced) return false;
        for (TryCatchBlockNode b : m.tryCatchBlocks) f.tryCatchBlocks.add(new TryCatchBlockNode(map.get(b.start), map.get(b.end), map.get(b.handler), b.type));
        f.maxLocals = m.maxLocals;
        f.maxStack = m.maxStack;
        cn.methods.add(f);
        return true;
    }

    /** The shape pass 2 needs: both coordinates are fields of one position object read through a direct field of the entry,
     *  and the watcher set is a field of the entry called through an interface with a key that reads only the player. */
    private static void pass2(Spec s, Val te) {
        try {
            if (s.ex.k != Val.K.FIELD || s.ez.k != Val.K.FIELD || !s.ex.args[0].same(s.ez.args[0]) || !s.ex.owner.equals(s.ez.owner))
                throw new Fail("entity x and z are not two fields of one position object");
            Val pos = s.ex.args[0];
            boolean getter = pos.k == Val.K.CALL && pos.op == INVOKEVIRTUAL && pos.args.length == 1 && pos.desc.startsWith("()L");
            if (!getter && !(pos.k == Val.K.FIELD && pos.type.startsWith("L"))) throw new Fail("the position is not read by a getter or a field: " + pos);
            Val ent = pos.args[0];
            if (ent.k != Val.K.FIELD || ent.args[0] != te || !ent.type.startsWith("L")) throw new Fail("the entity is not a field of the entry: " + ent);
            if (s.seenSet == null) throw new Fail("no watcher set on the out-of-range path");
            if (s.seenSet.k != Val.K.FIELD || s.seenSet.args[0] != te || !s.setItf) throw new Fail("the watcher set is not an interface-typed field of the entry: " + s.seenSet);
            if (!s.seenKey.deps().equals(Collections.singleton(1))) throw new Fail("the watcher key reads more than the player: " + s.seenKey);
            s.pos = pos; s.ent = ent;
            s.fxOwner = s.ex.owner; s.fx = s.ex.name; s.fz = s.ez.name;
            s.seenField = s.seenSet.name; s.seenFieldDesc = s.seenSet.desc;
        } catch (Fail f) {
            s.p2fail = f.getMessage();
        }
    }

    private static boolean square(Val v) {
        return v.k == Val.K.OP && v.op == DMUL && v.args[0].same(v.args[1]) && v.args[0].k == Val.K.OP && v.args[0].op == I2D;
    }

    private static boolean removal(Val a) {
        return a.owner.startsWith("java/util/") && a.name.equals("remove") && a.desc.equals("(Ljava/lang/Object;)Z");
    }

    /** True when v reads the player, constants, and the entry only through direct object fields of it (collected in owners). */
    private static boolean playerOnly(Val v, Val te, List<Val> owners) {
        if (v.k == Val.K.FIELD && v.args[0] == te && v.type.startsWith("L")) { owners.add(v); return true; }
        if (v == te || v.k == Val.K.NEW) return false;
        if (v.k == Val.K.PARAM) return true;
        for (Val a : v.args) if (!playerOnly(a, te, owners)) return false;
        return true;
    }

    /** m = s*s with s = P - E (or E - P; the square is the same): returns {P, E}. */
    private static Val[] diff(Val m, Val te, Val player) throws Fail {
        if (m.k != Val.K.OP || m.op != DMUL || !m.args[0].same(m.args[1])) throw new Fail("not a square: " + m);
        Val s = m.args[0];
        if (s.k != Val.K.OP || s.op != DSUB) throw new Fail("not a difference: " + s);
        Set<Integer> a = s.args[0].deps(), b = s.args[1].deps();
        Set<Integer> p = Collections.singleton(1), e = Collections.singleton(0);
        if (a.equals(p) && b.equals(e)) return new Val[] {s.args[0], s.args[1]};
        if (a.equals(e) && b.equals(p)) return new Val[] {s.args[1], s.args[0]};
        throw new Fail("difference does not split into player and entity: " + s);
    }

    // ---- accessor class -------------------------------------------------------------------------------------------

    static final String OPS = "mchyper/bridge/TrackOps";

    /** The hidden accessor class (same package and nest as t). With spec == null only update() works. */
    public static byte[] generate(String t, String u, String udesc, Spec s, String name) throws Fail {
        String p = Type.getArgumentTypes(udesc)[0].getInternalName();
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        w.visit(V15, ACC_PUBLIC | ACC_FINAL | ACC_SUPER, name, null, "java/lang/Object", new String[] {OPS});
        MethodVisitor c = w.visitMethod(ACC_PUBLIC, "<init>", "()V", null, null);
        c.visitCode(); c.visitVarInsn(ALOAD, 0); c.visitMethodInsn(INVOKESPECIAL, "java/lang/Object", "<init>", "()V", false); c.visitInsn(RETURN);
        c.visitMaxs(0, 0); c.visitEnd();

        MethodVisitor up = w.visitMethod(ACC_PUBLIC, "update", "(Ljava/lang/Object;Ljava/lang/Object;)V", null, null);
        up.visitCode();
        up.visitVarInsn(ALOAD, 1); up.visitTypeInsn(CHECKCAST, t); up.visitVarInsn(ALOAD, 2); up.visitTypeInsn(CHECKCAST, p);
        up.visitMethodInsn(INVOKEVIRTUAL, t, u, udesc, false); up.visitInsn(RETURN); up.visitMaxs(0, 0); up.visitEnd();

        method(w, "ex", "(Ljava/lang/Object;)D", s == null ? null : s.ex, t, p, true);
        method(w, "ez", "(Ljava/lang/Object;)D", s == null ? null : s.ez, t, p, true);
        method(w, "px", "(Ljava/lang/Object;)D", s == null ? null : s.px, t, p, false);
        method(w, "pz", "(Ljava/lang/Object;)D", s == null ? null : s.pz, t, p, false);
        method(w, "range", "(Ljava/lang/Object;Ljava/lang/Object;)I", s == null ? null : s.range, t, p, true);
        MethodVisitor o = w.visitMethod(ACC_PUBLIC, "owner", "(Ljava/lang/Object;)Ljava/lang/Object;", null, null);
        o.visitCode();
        if (s != null && s.owner != null) emit(o, s.owner, t, p, 1, 0); else o.visitInsn(ACONST_NULL);
        o.visitInsn(ARETURN); o.visitMaxs(0, 0); o.visitEnd();
        MethodVisitor sn = w.visitMethod(ACC_PUBLIC, "seen", "(Ljava/lang/Object;Ljava/lang/Object;)Z", null, null);
        sn.visitCode();
        if (s != null && s.seenSet != null) {
            emit(sn, s.seenSet, t, p, 1, 2);
            emit(sn, s.seenKey, t, p, 1, 2);
            sn.visitMethodInsn(s.setItf ? INVOKEINTERFACE : INVOKEVIRTUAL, s.setOwner, "contains", "(Ljava/lang/Object;)Z", s.setItf);
        } else sn.visitInsn(ICONST_0);
        sn.visitInsn(IRETURN); sn.visitMaxs(0, 0); sn.visitEnd();
        boolean p2 = s != null && s.p2fail == null;
        method(w, "entity", "(Ljava/lang/Object;)Ljava/lang/Object;", p2 ? s.ent : null, t, p, true);
        method(w, "seenSet", "(Ljava/lang/Object;)Ljava/lang/Object;", p2 ? s.seenSet : null, t, p, true);
        method(w, "seenKey", "(Ljava/lang/Object;)Ljava/lang/Object;", p2 ? s.seenKey : null, t, p, false);
        for (String[] vc : new String[][] {{"vx", p2 ? s.fx : null}, {"vz", p2 ? s.fz : null}}) {
            MethodVisitor v = w.visitMethod(ACC_PUBLIC, vc[0], "(Ljava/lang/Object;)D", null, null);
            v.visitCode();
            if (vc[1] == null) {
                v.visitTypeInsn(NEW, "java/lang/IllegalStateException"); v.visitInsn(DUP);
                v.visitMethodInsn(INVOKESPECIAL, "java/lang/IllegalStateException", "<init>", "()V", false); v.visitInsn(ATHROW);
            } else {
                v.visitVarInsn(ALOAD, 1); v.visitTypeInsn(CHECKCAST, s.fxOwner); v.visitFieldInsn(GETFIELD, s.fxOwner, vc[1], "D"); v.visitInsn(DRETURN);
            }
            v.visitMaxs(0, 0); v.visitEnd();
        }
        boolean res = s != null && s.residual;
        MethodVisitor rv = w.visitMethod(ACC_PUBLIC, "residual", "()Z", null, null);
        rv.visitCode(); rv.visitInsn(res ? ICONST_1 : ICONST_0); rv.visitInsn(IRETURN); rv.visitMaxs(0, 0); rv.visitEnd();
        MethodVisitor fv = w.visitMethod(ACC_PUBLIC, "far", "(Ljava/lang/Object;Ljava/lang/Object;)V", null, null);
        fv.visitCode();
        if (res) {
            fv.visitVarInsn(ALOAD, 1); fv.visitTypeInsn(CHECKCAST, t); fv.visitVarInsn(ALOAD, 2); fv.visitTypeInsn(CHECKCAST, p);
            fv.visitMethodInsn(INVOKEVIRTUAL, t, FAR, udesc, false); fv.visitInsn(RETURN);
        } else {
            fv.visitTypeInsn(NEW, "java/lang/IllegalStateException"); fv.visitInsn(DUP);
            fv.visitMethodInsn(INVOKESPECIAL, "java/lang/IllegalStateException", "<init>", "()V", false); fv.visitInsn(ATHROW);
        }
        fv.visitMaxs(0, 0); fv.visitEnd();
        // stock's compare on its own operands: in range iff (d1 dcmpg r*r) <= 0, as (cmp - 1) >>> 31 (no branch, so no frames)
        MethodVisitor iv = w.visitMethod(ACC_PUBLIC, "inRange", "(Ljava/lang/Object;Ljava/lang/Object;)Z", null, null);
        iv.visitCode();
        if (res) {
            emit(iv, s.cmpD, t, p, 1, 2);
            emit(iv, s.cmpRR, t, p, 1, 2);
            iv.visitInsn(DCMPG); iv.visitInsn(ICONST_1); iv.visitInsn(ISUB); iv.visitIntInsn(BIPUSH, 31); iv.visitInsn(IUSHR); iv.visitInsn(IRETURN);
        } else {
            iv.visitTypeInsn(NEW, "java/lang/IllegalStateException"); iv.visitInsn(DUP);
            iv.visitMethodInsn(INVOKESPECIAL, "java/lang/IllegalStateException", "<init>", "()V", false); iv.visitInsn(ATHROW);
        }
        iv.visitMaxs(0, 0); iv.visitEnd();
        w.visitEnd();
        return w.toByteArray();
    }

    /** Emits a method returning tree v; the tracker entry is local 1, the player local 1 (one-argument getters) or 2. */
    private static void method(ClassWriter w, String name, String desc, Val v, String t, String p, boolean entryFirst) throws Fail {
        MethodVisitor mv = w.visitMethod(ACC_PUBLIC, name, desc, null, null);
        mv.visitCode();
        Type ret = Type.getReturnType(desc);
        if (v == null) {
            mv.visitTypeInsn(NEW, "java/lang/IllegalStateException"); mv.visitInsn(DUP);
            mv.visitMethodInsn(INVOKESPECIAL, "java/lang/IllegalStateException", "<init>", "()V", false); mv.visitInsn(ATHROW);
        } else {
            boolean ref = ret.getSort() == Type.OBJECT && (v.type.startsWith("L") || v.type.startsWith("["));
            if (!ret.getDescriptor().equals(v.type) && !ref) throw new Fail(name + " is " + v.type + ", needs " + ret.getDescriptor());
            boolean two = Type.getArgumentTypes(desc).length == 2;
            emit(mv, v, t, p, entryFirst ? 1 : 0, two ? 2 : 1);
            mv.visitInsn(ret.getOpcode(IRETURN));
        }
        mv.visitMaxs(0, 0); mv.visitEnd();
    }

    private static void emit(MethodVisitor mv, Val v, String t, String p, int teSlot, int pSlot) throws Fail {
        switch (v.k) {
            case PARAM: {
                int slot = v.index == 0 ? teSlot : pSlot;
                if (slot == 0) throw new Fail("accessor needs p" + v.index);
                mv.visitVarInsn(ALOAD, slot);
                mv.visitTypeInsn(CHECKCAST, v.index == 0 ? t : p);
                return;
            }
            case CONST:
                if (v.cst == null) mv.visitInsn(ACONST_NULL); else mv.visitLdcInsn(v.cst);
                return;
            case FIELD: emit(mv, v.args[0], t, p, teSlot, pSlot); mv.visitFieldInsn(GETFIELD, v.owner, v.name, v.desc); return;
            case SFIELD: mv.visitFieldInsn(GETSTATIC, v.owner, v.name, v.desc); return;
            case CALL:
                for (Val a : v.args) emit(mv, a, t, p, teSlot, pSlot);
                mv.visitMethodInsn(v.op == INVOKESPECIAL ? INVOKEVIRTUAL : v.op, v.owner, v.name, v.desc, v.itf);
                return;
            case OP:
                for (Val a : v.args) emit(mv, a, t, p, teSlot, pSlot);
                mv.visitInsn(v.op);
                return;
            case CAST: emit(mv, v.args[0], t, p, teSlot, pSlot); mv.visitTypeInsn(CHECKCAST, v.name); return;
            default: throw new Fail("cannot re-emit " + v);
        }
    }
}
