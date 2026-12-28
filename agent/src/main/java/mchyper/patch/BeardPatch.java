// Part of "worldgen-chunks.terrain": the game's structure density can be asked for one block directly, and only where a structure reaches (bridge/Terrain.beard).
package mchyper.patch;

import java.io.*;
import java.util.*;
import mchyper.bridge.Terrain;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class BeardPatch extends FamilyPatch {
    private static final String LEVELGEN = "net/minecraft/world/level/levelgen/", BEARD = LEVELGEN + "Beardifier", CONTEXT = LEVELGEN + "DensityFunction$FunctionContext", POINT = LEVELGEN + "DensityFunction$SinglePointContext",
        COMPUTE = "(L" + CONTEXT + ";)D", ASK = "mchyper/bridge/Beard";
    /** The formula: past 12 blocks from every piece and junction it is exactly 0. NeoForge ships its own build of one of them, with the same sums. */
    private static final String[][] PINS = {{"compute", COMPUTE, "8987955dbbcd656c"}, {"getBuryContribution", "(DDD)D", "23c33656f96e67ad"}, {"getBeardContribution", "(IIII)D", "e5e8f621c177b93e 7365eba47c193a19"}, {"isInKernelRange", "(I)Z", "68184edf432dcf10"}};

    /** Classes of mods that add to the formula -> "name desc hash" of the methods that were read (structure-terms.txt). */
    private static final Map<String, List<String>> TERMS = new HashMap<String, List<String>>();

    static {
        try {
            BufferedReader r = new BufferedReader(new InputStreamReader(mchyper.agent.Resources.open("mchyper/structure-terms.txt"), "UTF-8"));
            for (String l; (l = r.readLine()) != null; ) {
                if (l.isEmpty() || l.startsWith("#")) continue;
                String[] p = l.split(" ", 2);
                if (p[0].equals("piece")) {
                    String[] all = p[1].replace('/', '.').split(" ");
                    Terrain.term(all[0], Arrays.copyOfRange(all, 1, all.length));
                    continue;
                }
                if (!TERMS.containsKey(p[0])) TERMS.put(p[0], new ArrayList<String>());
                TERMS.get(p[0]).add(p[1]);
            }
            r.close();
        } catch (Exception e) {
            throw new IllegalStateException("structure-terms.txt", e);
        }
    }

    @Override public String id() { return Terrain.ID; }

    @Override public boolean wants(String name, byte[] bytes) { return name.equals(BEARD) || TERMS.containsKey(name); }

    @Override public boolean leansOn(String name) { return TERMS.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] bytes) {
        if (TERMS.containsKey(name)) {
            String other = "";
            for (String t : TERMS.get(name)) {
                String[] m = t.split(" ");
                String h = String.valueOf(ShapeHash.ofMethod(bytes, m[0], m[1]));
                if (!m[2].equals(h)) other += (other.isEmpty() ? "" : "; ") + m[0] + " differs (" + h + ")";
            }
            Terrain.read(name.replace('/', '.'), other.isEmpty());
            return new ZipSwap.Result(null, other.isEmpty() ? "checked: how far a mod's structures press is known; nothing to rewrite here" : "chunks with this mod's structures stay stock: " + other);
        }
        byte[] jar = Hooks.original(loader, name);
        if (jar == null) return new ZipSwap.Result(null, "every block is asked: the original is not at hand");
        ClassNode stock = Hooks.node(jar), now = Hooks.node(bytes);
        String why = Hooks.reached(bytes, now, "compute", COMPUTE);
        // a mod that wraps the method leaves the game's own under another name
        MethodNode own = null;
        for (MethodNode m : now.methods) if (m.desc.equals(COMPUTE) && (m.name.equals("compute") || m.name.startsWith("compute$mixinextras$wrapped$")))
            for (AbstractInsnNode i : m.instructions) if (i instanceof FieldInsnNode && ((FieldInsnNode) i).name.equals("junctionIterator")) { own = m; break; }
        if (own == null) return new ZipSwap.Result(null, "every block is asked: compute is not the game's");
        for (Iterator<MethodNode> it = now.methods.iterator(); it.hasNext(); ) { MethodNode m = it.next(); if (m != own && m.name.equals("compute") && m.desc.equals(COMPUTE)) it.remove(); }
        own.name = "compute";
        for (String[] p : PINS) {
            String h = String.valueOf(ShapeHash.ofMethod(jar, p[0], p[1])), more = p[2].contains(h) ? Hooks.check(bytes, now, stock, p[0], p[1], false) : p[0] + " differs (" + h + ")";
            if (!more.isEmpty() && !why.contains(more)) why += (why.isEmpty() ? "" : "; ") + more;
        }
        if (!why.isEmpty()) return new ZipSwap.Result(null, "every block is asked: " + why);
        ClassNode c = new ClassNode();
        new ClassReader(bytes).accept(c, 0);
        c.interfaces.add(ASK);
        MethodNode m = new MethodNode(Opcodes.ASM9, Opcodes.ACC_PUBLIC | Opcodes.ACC_SYNTHETIC, "mchyper$at", "(III)D", null, null);
        m.visitVarInsn(Opcodes.ALOAD, 0);
        m.visitTypeInsn(Opcodes.NEW, POINT);
        m.visitInsn(Opcodes.DUP);
        for (int i = 1; i < 4; i++) m.visitVarInsn(Opcodes.ILOAD, i);
        m.visitMethodInsn(Opcodes.INVOKESPECIAL, POINT, "<init>", "(III)V", false);
        m.visitMethodInsn(Opcodes.INVOKEVIRTUAL, BEARD, "compute", COMPUTE, false);
        m.visitInsn(Opcodes.DRETURN);
        m.visitMaxs(6, 4);
        c.methods.add(m);
        ClassWriter w = new ClassWriter(0);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), "only blocks within a structure's reach are asked how much it presses on them");
    }
}
