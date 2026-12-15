// Server Map F1 bytecode rewrite: swaps a verified `new ArrayList(...)` / `new LinkedList(...)` allocation site
// (checked by post-mixin shapeHash and exact bytecode pc) to mchyper.bridge.IndexedArrayList / IndexedLinkedList,
// preserving stack map frames without classloading (COMPUTE_MAXS only) and failing closed on any ambiguity.
package mchyper.map;

import java.util.*;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class F1Patch {
    static final String ARRAY_LIST = "java/util/ArrayList";
    static final String LINKED_LIST = "java/util/LinkedList";
    static final String IDX_ARRAY_LIST = "mchyper/bridge/IndexedArrayList";
    static final String IDX_LINKED_LIST = "mchyper/bridge/IndexedLinkedList";

    private static final Set<String> ARRAY_CTORS = new HashSet<String>(Arrays.asList("()V", "(I)V", "(Ljava/util/Collection;)V"));
    private static final Set<String> LINKED_CTORS = new HashSet<String>(Arrays.asList("()V", "(Ljava/util/Collection;)V"));

    private F1Patch() {}

    public static final class Outcome {
        public final byte[] bytes;
        public final List<String> applied;
        public final List<String> skipped;

        Outcome(byte[] bytes, List<String> applied, List<String> skipped) {
            this.bytes = bytes;
            this.applied = applied;
            this.skipped = skipped;
        }
    }

    private static final class Site {
        final ServerMap.Entry entry;
        final String fromOwner;
        final String toOwner;
        final TypeInsnNode newInsn;
        final MethodInsnNode initInsn;

        Site(ServerMap.Entry entry, String fromOwner, String toOwner, TypeInsnNode newInsn, MethodInsnNode initInsn) {
            this.entry = entry;
            this.fromOwner = fromOwner;
            this.toOwner = toOwner;
            this.newInsn = newInsn;
            this.initInsn = initInsn;
        }
    }

    public static Outcome apply(byte[] classBytes, List<ServerMap.Entry> entries) {
        List<String> applied = new ArrayList<String>();
        List<String> skipped = new ArrayList<String>();
        if (entries == null || entries.isEmpty()) return new Outcome(null, applied, skipped);

        // Step 1: check post-mixin shapeHash per distinct target method BEFORE parsing with ASM.
        Map<String, List<ServerMap.Entry>> byMethod = new LinkedHashMap<String, List<ServerMap.Entry>>();
        Map<String, String> hashes = new HashMap<String, String>();
        for (ServerMap.Entry e : entries) {
            String key = e.allocMethod + e.allocDesc;
            String actual = hashes.get(key);
            if (!hashes.containsKey(key)) {
                actual = ShapeHash.ofMethod(classBytes, e.allocMethod, e.allocDesc);
                hashes.put(key, actual);
            }
            if (actual == null) {
                skipped.add(e.id + ": method not found or abstract");
                continue;
            }
            if (!e.allocShapeHash.equals(actual)) {
                skipped.add(e.id + ": shapeHash mismatch (expected " + e.allocShapeHash + ", post-mixin " + actual + ")");
                continue;
            }
            List<ServerMap.Entry> list = byMethod.get(key);
            if (list == null) { list = new ArrayList<ServerMap.Entry>(); byMethod.put(key, list); }
            list.add(e);
        }
        if (byMethod.isEmpty()) return new Outcome(null, applied, skipped);

        // Step 2: compute exact bytecode offsets per instruction for each matched method (read from raw Code bytes).
        Map<String, Map<Integer, Integer>> pcToInsnIdx = readPcToIndex(classBytes, byMethod.keySet());

        // Step 3: parse into ClassNode (keeping frames intact!) and locate exact NEW + matched <init> pairs.
        ClassReader cr = new ClassReader(classBytes);
        ClassNode cn = new ClassNode();
        cr.accept(cn, 0);

        int rewritten = 0;
        for (MethodNode mn : cn.methods) {
            String key = mn.name + mn.desc;
            List<ServerMap.Entry> methodEntries = byMethod.get(key);
            if (methodEntries == null) continue;
            Map<Integer, Integer> pcMap = pcToInsnIdx.get(key);
            if (pcMap == null) {
                for (ServerMap.Entry e : methodEntries) skipped.add(e.id + ": could not map bytecode pcs");
                continue;
            }
            List<AbstractInsnNode> realInsns = realInstructions(mn.instructions);
            List<Site> sites = new ArrayList<Site>();
            for (ServerMap.Entry e : methodEntries) {
                String fromOwner = "ArrayList".equals(e.listKind) ? ARRAY_LIST : "LinkedList".equals(e.listKind) ? LINKED_LIST : null;
                String toOwner = "ArrayList".equals(e.listKind) ? IDX_ARRAY_LIST : "LinkedList".equals(e.listKind) ? IDX_LINKED_LIST : null;
                if (fromOwner == null) {
                    skipped.add(e.id + ": unsupported list kind " + e.listKind);
                    continue;
                }
                Integer idx = pcMap.get(Integer.valueOf(e.allocPc));
                if (idx == null || idx.intValue() < 0 || idx.intValue() >= realInsns.size()) {
                    skipped.add(e.id + ": alloc pc " + e.allocPc + " out of range");
                    continue;
                }
                AbstractInsnNode insn = realInsns.get(idx.intValue());
                if (!(insn instanceof TypeInsnNode) || insn.getOpcode() != Opcodes.NEW || !fromOwner.equals(((TypeInsnNode) insn).desc)) {
                    skipped.add(e.id + ": instruction at pc " + e.allocPc + " is not NEW " + fromOwner);
                    continue;
                }
                MethodInsnNode init = findMatchingInit(realInsns, idx.intValue(), fromOwner);
                if (init == null) {
                    skipped.add(e.id + ": could not prove unique matching <init> for NEW at pc " + e.allocPc);
                    continue;
                }
                Set<String> allowed = ARRAY_LIST.equals(fromOwner) ? ARRAY_CTORS : LINKED_CTORS;
                if (!allowed.contains(init.desc)) {
                    skipped.add(e.id + ": unsupported constructor " + fromOwner + init.desc);
                    continue;
                }
                sites.add(new Site(e, fromOwner, toOwner, (TypeInsnNode) insn, init));
            }
            // Apply all verified sites in this method
            for (Site s : sites) {
                s.newInsn.desc = s.toOwner;
                s.initInsn.owner = s.toOwner;
                s.initInsn.desc = appendStringArg(s.initInsn.desc);
                mn.instructions.insertBefore(s.initInsn, new LdcInsnNode(s.entry.id));
                applied.add(s.entry.id + " (" + s.entry.listKind + " -> " + s.toOwner.substring(s.toOwner.lastIndexOf('/') + 1) + ")");
                rewritten++;
            }
        }
        if (rewritten == 0) return new Outcome(null, applied, skipped);

        // COMPUTE_MAXS adjusts maxStack for the inserted LDC without recomputing stack map frames or loading superclasses.
        ClassWriter cw = new ClassWriter(cr, ClassWriter.COMPUTE_MAXS);
        cn.accept(cw);
        return new Outcome(cw.toByteArray(), applied, skipped);
    }

    private static String appendStringArg(String desc) {
        int close = desc.indexOf(')');
        return desc.substring(0, close) + "Ljava/lang/String;" + desc.substring(close);
    }

    /** Returns only real bytecode instructions (excluding ASM LabelNode, LineNumberNode, FrameNode). */
    private static List<AbstractInsnNode> realInstructions(InsnList list) {
        List<AbstractInsnNode> out = new ArrayList<AbstractInsnNode>();
        for (AbstractInsnNode n = list.getFirst(); n != null; n = n.getNext()) {
            if (n.getOpcode() >= 0) out.add(n);
        }
        return out;
    }

    /**
     * Finds the unique matching INVOKESPECIAL owner.<init> for NEW owner at realInsns[newIdx] in straight-line
     * nested allocation order (tracks nesting depth of NEW owner ... INVOKESPECIAL owner.<init>, bailing on jumps).
     */
    private static MethodInsnNode findMatchingInit(List<AbstractInsnNode> realInsns, int newIdx, String owner) {
        int depth = 1;
        for (int i = newIdx + 1; i < realInsns.size(); i++) {
            AbstractInsnNode n = realInsns.get(i);
            int op = n.getOpcode();
            if (n instanceof JumpInsnNode || n instanceof TableSwitchInsnNode || n instanceof LookupSwitchInsnNode
                || op == Opcodes.ATHROW || (op >= Opcodes.IRETURN && op <= Opcodes.RETURN)) {
                return null; // control flow between NEW and <init>: stay conservative, fail closed
            }
            if (op == Opcodes.NEW && owner.equals(((TypeInsnNode) n).desc)) {
                depth++;
            } else if (op == Opcodes.INVOKESPECIAL) {
                MethodInsnNode m = (MethodInsnNode) n;
                if (owner.equals(m.owner) && "<init>".equals(m.name)) {
                    depth--;
                    if (depth == 0) return m;
                }
            }
        }
        return null;
    }

    /** Maps bytecode pc -> 0-based real instruction index for the requested method keys. */
    private static Map<String, Map<Integer, Integer>> readPcToIndex(byte[] b, Set<String> keys) {
        Map<String, Map<Integer, Integer>> out = new HashMap<String, Map<Integer, Integer>>();
        if (b == null || b.length < 10) return out;
        int cpCount = u16(b, 8);
        int[] off = new int[cpCount];
        int p = 10;
        for (int i = 1; i < cpCount; i++) {
            int tag = b[p++] & 0xFF;
            off[i] = p;
            switch (tag) {
                case 1: p += 2 + u16(b, p); break;
                case 7: case 8: case 16: case 19: case 20: p += 2; break;
                case 15: p += 3; break;
                case 3: case 4: case 9: case 10: case 11: case 12: case 17: case 18: p += 4; break;
                case 5: case 6: p += 8; i++; break;
                default: return out;
            }
        }
        p += 6;
        p += 2 + 2 * u16(b, p);
        int fields = u16(b, p);
        p += 2;
        for (int i = 0; i < fields; i++) {
            p += 6;
            int attrs = u16(b, p);
            p += 2;
            for (int a = 0; a < attrs; a++) { p += 2; p += 4 + i32(b, p); }
        }
        int methods = u16(b, p);
        p += 2;
        for (int i = 0; i < methods; i++) {
            String key = utf8(b, off[u16(b, p + 2)]) + utf8(b, off[u16(b, p + 4)]);
            boolean want = keys.contains(key);
            p += 6;
            int attrs = u16(b, p);
            p += 2;
            for (int a = 0; a < attrs; a++) {
                String attrName = utf8(b, off[u16(b, p)]);
                int attrLen = i32(b, p + 2);
                int body = p + 6;
                if (want && "Code".equals(attrName)) {
                    int codeLen = i32(b, body + 4);
                    out.put(key, mapPcs(b, body + 8, codeLen));
                }
                p = body + attrLen;
            }
        }
        return out;
    }

    private static Map<Integer, Integer> mapPcs(byte[] b, int start, int len) {
        Map<Integer, Integer> m = new HashMap<Integer, Integer>();
        int pc = 0, idx = 0;
        while (pc < len) {
            m.put(Integer.valueOf(pc), Integer.valueOf(idx++));
            pc += insnLen(b, start, pc);
        }
        return m;
    }

    private static int insnLen(byte[] b, int start, int pc) {
        int op = b[start + pc] & 0xFF;
        if (op == 170) { int p = (pc + 4) & ~3; return p - pc + 12 + 4 * (i32(b, start + p + 8) - i32(b, start + p + 4) + 1); }
        if (op == 171) { int p = (pc + 4) & ~3; return p - pc + 8 + 8 * i32(b, start + p + 4); }
        if (op == 196) return (b[start + pc + 1] & 0xFF) == 132 ? 6 : 4;
        switch (op) {
            case 16: case 18: case 21: case 22: case 23: case 24: case 25:
            case 54: case 55: case 56: case 57: case 58: case 169: case 188: return 2;
            case 17: case 19: case 20: case 132: case 178: case 179: case 180: case 181:
            case 182: case 183: case 184: case 187: case 189: case 192: case 193:
            case 198: case 199: case 168: case 167: return 3;
            case 197: return 4;
            case 185: case 186: case 200: case 201: return 5;
            default: return (op >= 153 && op <= 166) ? 3 : 1;
        }
    }

    private static String utf8(byte[] b, int o) {
        int len = u16(b, o), start = o + 2, end = start + len;
        StringBuilder sb = new StringBuilder(len);
        for (int i = start; i < end;) {
            int c = b[i] & 0xFF;
            if (c < 0x80) { sb.append((char) c); i++; }
            else if ((c & 0xE0) == 0xC0) { sb.append((char) (((c & 0x1F) << 6) | (b[i + 1] & 0x3F))); i += 2; }
            else { sb.append((char) (((c & 0x0F) << 12) | ((b[i + 1] & 0x3F) << 6) | (b[i + 2] & 0x3F))); i += 3; }
        }
        return sb.toString();
    }

    private static int u16(byte[] b, int o) { return ((b[o] & 0xFF) << 8) | (b[o + 1] & 0xFF); }
    private static int i32(byte[] b, int o) {
        return ((b[o] & 0xFF) << 24) | ((b[o + 1] & 0xFF) << 16) | ((b[o + 2] & 0xFF) << 8) | (b[o + 3] & 0xFF);
    }
}
