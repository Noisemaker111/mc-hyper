// Patch "worldgen-chunks.terrain": the fill loop of the noise generator takes each block's state from the array Blood made for the chunk. The loop, its block writes and anything mods put in it stay.
package mchyper.patch;

import java.io.*;
import java.util.*;
import mchyper.bridge.Terrain;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class TerrainPatch extends FamilyPatch {
    private static final String LEVELGEN = "net/minecraft/world/level/levelgen/", GENERATOR = LEVELGEN + "NoiseBasedChunkGenerator", CHUNK = LEVELGEN + "NoiseChunk",
        AQUIFER = LEVELGEN + "Aquifer", TERRAIN = "mchyper/bridge/Terrain", ACCESS = "mchyper/bridge/TerrainChunk", FILLER = CHUNK + "$BlockStateFiller", STATE = "net/minecraft/world/level/block/state/BlockState";
    /** The per-block and per-cell work that feeds a block's state; skipped when Blood did it. */
    private static final Set<String> STEPS = new HashSet<String>(Arrays.asList("initializeForFirstCellX()V", "advanceCellX(I)V", "selectCellYZ(II)V", "updateForY(ID)V", "updateForX(ID)V",
        "updateForZ(ID)V", "swapSlices()V", "stopInterpolation()V"));
    /** class -> "name desc hash" of each method Blood repeats (terrain-pins.txt). */
    private static final Map<String, List<String>> PINS = new HashMap<String, List<String>>();

    static {
        try {
            BufferedReader r = new BufferedReader(new InputStreamReader(mchyper.agent.Resources.open("mchyper/terrain-pins.txt"), "UTF-8"));
            for (String l; (l = r.readLine()) != null; ) {
                if (l.isEmpty() || l.startsWith("#")) continue;
                String[] p = l.split(" ", 2);
                if (!PINS.containsKey(p[0])) PINS.put(p[0], new ArrayList<String>());
                PINS.get(p[0]).add(p[1]);
            }
            r.close();
        } catch (Exception e) {
            throw new IllegalStateException("terrain-pins.txt", e);
        }
    }

    @Override public String id() { return Terrain.ID; }

    private static final String CHUNKS = "net/minecraft/world/level/chunk/", FILL = "(L" + LEVELGEN + "blending/Blender;Lnet/minecraft/world/level/StructureManager;L" + LEVELGEN + "RandomState;L" + CHUNKS
        + "ChunkAccess;II)L" + CHUNKS + "ChunkAccess;";

    @Override public boolean wants(String name, byte[] bytes) { return PINS.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] bytes) {
        String why = "";
        byte[] jar = null;
        ClassNode stock = null, now = null;
        for (String p : PINS.get(name)) {
            String[] m = p.split(" ");
            String h = ShapeHash.ofMethod(bytes, m[0], m[1]);
            if (m[2].equals(h)) continue;
            if (jar == null) {
                jar = Hooks.original(loader, name);
                if (jar == null) { why = m[0] + " differs and the original is not at hand"; break; }
                stock = Hooks.node(jar); now = Hooks.node(bytes);
            }
            if (!m[2].equals(ShapeHash.ofMethod(jar, m[0], m[1]))) { why = m[0] + " differs (" + h + ")"; break; }
            // getInterpolatedState itself still runs, on Blood's block, so whatever mods hook into it keeps working
            String more = Hooks.check(bytes, now, stock, m[0], m[1], m[0].equals("getInterpolatedState"));
            if (!more.isEmpty() && !why.contains(more)) why = why.isEmpty() ? more : why + "; " + more;
        }
        Terrain.pin(name.replace('/', '.'), why);
        if (!why.isEmpty()) return new ZipSwap.Result(null, "not the code Blood repeats, terrain stays stock: " + why);
        if (name.equals(CHUNK)) {
            // a height query never comes to this method, so what mods put into it must be known to be nothing to such a query
            String more = Hooks.verified(loader, bytes, name, "getInterpolatedState", "()L" + STATE + ";", "4416127597182364");
            if (!more.isEmpty()) Terrain.refuseHeights(more);
            Terrain.rule(!"4416127597182364".equals(ShapeHash.ofMethod(bytes, "getInterpolatedState", "()L" + STATE + ";")));
            ZipSwap.Result r = chunk(bytes);
            if (r.bytes == null) Terrain.pin(name.replace('/', '.'), r.detail);
            return r;
        }
        return name.equals(GENERATOR) ? heights(loader, name, bytes, loop(bytes, Hooks.verified(loader, bytes, name, "doFill", FILL, "1331cfbdc8edaa77"))) : new ZipSwap.Result(null, "checked: the code Blood repeats; nothing to rewrite here");
    }

    /** NoiseChunk: its block rule asks the chunk's Terrain first, and the position can be moved without interpolating. */
    private static ZipSwap.Result chunk(byte[] bytes) {
        ClassNode c = new ClassNode();
        new ClassReader(bytes).accept(c, ClassReader.EXPAND_FRAMES);
        MethodNode state = Hooks.method(c, "getInterpolatedState", "()L" + STATE + ";");
        MethodInsnNode rule = null;
        for (AbstractInsnNode i : state.instructions) if (i instanceof MethodInsnNode && ((MethodInsnNode) i).owner.equals(FILLER)) {
            if (rule != null) return new ZipSwap.Result(null, "getInterpolatedState asks the block rule twice");
            rule = (MethodInsnNode) i;
        }
        if (rule == null) return new ZipSwap.Result(null, "getInterpolatedState does not ask the block rule");
        c.interfaces.add(ACCESS);
        c.fields.add(new FieldNode(Opcodes.ACC_PRIVATE | Opcodes.ACC_SYNTHETIC, "mchyper$terrain", "L" + TERRAIN + ";", null, null));
        String desc = "(L" + FILLER + ";" + rule.desc.substring(1, rule.desc.indexOf(')')) + "L" + CHUNK + ";)L" + STATE + ";";
        MethodNode h = new MethodNode(Opcodes.ASM9, Opcodes.ACC_PRIVATE | Opcodes.ACC_STATIC | Opcodes.ACC_SYNTHETIC, "mchyper$state", desc, null, null);
        Object[] locals = {FILLER, LEVELGEN + "DensityFunction$FunctionContext", CHUNK};
        Label call = new Label();
        h.visitVarInsn(Opcodes.ALOAD, 2);
        h.visitFieldInsn(Opcodes.GETFIELD, CHUNK, "mchyper$terrain", "L" + TERRAIN + ";");
        h.visitJumpInsn(Opcodes.IFNULL, call);
        h.visitVarInsn(Opcodes.ALOAD, 2);
        h.visitFieldInsn(Opcodes.GETFIELD, CHUNK, "mchyper$terrain", "L" + TERRAIN + ";");
        h.visitFieldInsn(Opcodes.GETFIELD, TERRAIN, "live", "Z");
        h.visitJumpInsn(Opcodes.IFEQ, call);
        h.visitVarInsn(Opcodes.ALOAD, 2);
        h.visitFieldInsn(Opcodes.GETFIELD, CHUNK, "mchyper$terrain", "L" + TERRAIN + ";");
        h.visitMethodInsn(Opcodes.INVOKEVIRTUAL, TERRAIN, "next", "()Ljava/lang/Object;", false);
        h.visitTypeInsn(Opcodes.CHECKCAST, STATE);
        h.visitInsn(Opcodes.ARETURN);
        h.visitLabel(call);
        h.visitFrame(Opcodes.F_NEW, 3, locals, 0, new Object[0]);
        h.visitVarInsn(Opcodes.ALOAD, 0);
        h.visitVarInsn(Opcodes.ALOAD, 1);
        h.visitMethodInsn(Opcodes.INVOKEINTERFACE, rule.owner, rule.name, rule.desc, true);
        h.visitVarInsn(Opcodes.ALOAD, 2);
        h.visitFieldInsn(Opcodes.GETFIELD, CHUNK, "mchyper$terrain", "L" + TERRAIN + ";");
        h.visitMethodInsn(Opcodes.INVOKESTATIC, TERRAIN, "seen", "(Ljava/lang/Object;L" + TERRAIN + ";)Ljava/lang/Object;", false);
        h.visitTypeInsn(Opcodes.CHECKCAST, STATE);
        h.visitInsn(Opcodes.ARETURN);
        h.visitMaxs(2, 3);
        c.methods.add(h);
        state.instructions.insertBefore(rule, new VarInsnNode(Opcodes.ALOAD, 0));
        state.instructions.set(rule, new MethodInsnNode(Opcodes.INVOKESTATIC, CHUNK, h.name, desc, false));
        state.maxStack += 1;

        MethodNode m = access(c, "mchyper$terrain", "(L" + TERRAIN + ";)V");
        m.visitVarInsn(Opcodes.ALOAD, 0); m.visitVarInsn(Opcodes.ALOAD, 1);
        m.visitFieldInsn(Opcodes.PUTFIELD, CHUNK, "mchyper$terrain", "L" + TERRAIN + ";");
        m.visitInsn(Opcodes.RETURN);
        start(access(c, "mchyper$cellX", "(I)V"), 1, "firstCellX", "cellWidth", "cellStartBlockX").visitInsn(Opcodes.RETURN);
        m = start(access(c, "mchyper$cellYZ", "(II)V"), 1, "cellNoiseMinY", "cellHeight", "cellStartBlockY");
        start(m, 2, "firstCellZ", "cellWidth", "cellStartBlockZ").visitInsn(Opcodes.RETURN);
        for (String axis : new String[]{"X", "Y", "Z"}) {
            m = access(c, "mchyper$" + axis.toLowerCase(Locale.ROOT), "(I)V");
            m.visitVarInsn(Opcodes.ALOAD, 0); m.visitVarInsn(Opcodes.ILOAD, 1); m.visitVarInsn(Opcodes.ALOAD, 0);
            m.visitFieldInsn(Opcodes.GETFIELD, CHUNK, "cellStartBlock" + axis, "I");
            m.visitInsn(Opcodes.ISUB);
            m.visitFieldInsn(Opcodes.PUTFIELD, CHUNK, "inCell" + axis, "I");
            m.visitInsn(Opcodes.RETURN);
        }
        ClassWriter w = new ClassWriter(0);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), "the block rule takes its answer from Blood while the fill loop runs; hooks of mods into it stay");
    }

    private static MethodNode access(ClassNode c, String name, String desc) {
        MethodNode m = new MethodNode(Opcodes.ASM9, Opcodes.ACC_PUBLIC | Opcodes.ACC_SYNTHETIC, name, desc, null, null);
        m.visitMaxs(3, 3);
        c.methods.add(m);
        return m;
    }

    /** to = (first + argument) * size */
    private static MethodNode start(MethodNode m, int argument, String first, String size, String to) {
        m.visitVarInsn(Opcodes.ALOAD, 0); m.visitVarInsn(Opcodes.ALOAD, 0);
        m.visitFieldInsn(Opcodes.GETFIELD, CHUNK, first, "I");
        m.visitVarInsn(Opcodes.ILOAD, argument);
        m.visitInsn(Opcodes.IADD);
        m.visitVarInsn(Opcodes.ALOAD, 0);
        m.visitFieldInsn(Opcodes.GETFIELD, CHUNK, size, "I");
        m.visitInsn(Opcodes.IMUL);
        m.visitFieldInsn(Opcodes.PUTFIELD, CHUNK, to, "I");
        return m;
    }

    /** getBaseHeight asks Terrain before it builds a column. */
    private static ZipSwap.Result heights(ClassLoader loader, String name, byte[] bytes, ZipSwap.Result loop) {
        if (loop.bytes == null) return loop;
        String random = "L" + LEVELGEN + "RandomState;", access = "Lnet/minecraft/world/level/LevelHeightAccessor;", optional = "Ljava/util/OptionalInt;", test = "Ljava/util/function/Predicate;",
            base = "(IIL" + LEVELGEN + "Heightmap$Types;" + access + random + ")I", column = "(" + access + random + "IILorg/apache/commons/lang3/mutable/MutableObject;" + test + ")" + optional;
        String why = Hooks.verified(loader, bytes, name, "getBaseHeight", base, "4953bdc424d27f2d");
        if (why.isEmpty()) why = Hooks.verified(loader, bytes, name, "iterateNoiseColumn", column, "3ac6fed59ad6fbfd");
        if (!why.isEmpty()) { Terrain.refuseHeights(why); return loop; }
        ClassNode c = new ClassNode();
        new ClassReader(loop.bytes).accept(c, ClassReader.EXPAND_FRAMES);
        MethodInsnNode at = null;
        for (AbstractInsnNode i : Hooks.method(c, "getBaseHeight", base).instructions) if (i instanceof MethodInsnNode && ((MethodInsnNode) i).name.equals("iterateNoiseColumn")) at = (MethodInsnNode) i;
        if (at == null) { Terrain.refuseHeights("getBaseHeight sends its search through a mod"); return loop; }
        String desc = "(L" + name + ";" + column.substring(1), object = "Ljava/lang/Object;";
        MethodNode h = new MethodNode(Opcodes.ASM9, Opcodes.ACC_PRIVATE | Opcodes.ACC_STATIC | Opcodes.ACC_SYNTHETIC, "mchyper$height", desc, null, null);
        int[] loads = {Opcodes.ALOAD, Opcodes.ALOAD, Opcodes.ALOAD, Opcodes.ILOAD, Opcodes.ILOAD, Opcodes.ALOAD, Opcodes.ALOAD};
        for (int i = 0; i < 7; i++) if (i != 5) h.visitVarInsn(loads[i], i);
        h.visitMethodInsn(Opcodes.INVOKESTATIC, TERRAIN, "height", "(" + object + object + object + "II" + object + ")" + optional, false);
        h.visitInsn(Opcodes.DUP);
        Label game = new Label();
        h.visitJumpInsn(Opcodes.IFNULL, game);
        h.visitInsn(Opcodes.ARETURN);
        h.visitLabel(game);
        h.visitFrame(Opcodes.F_NEW, 7, new Object[] {name, access.substring(1, access.length() - 1), random.substring(1, random.length() - 1), Opcodes.INTEGER, Opcodes.INTEGER,
            "org/apache/commons/lang3/mutable/MutableObject", "java/util/function/Predicate"}, 1, new Object[] {"java/util/OptionalInt"});
        h.visitInsn(Opcodes.POP);
        for (int i = 0; i < 7; i++) h.visitVarInsn(loads[i], i);
        h.visitMethodInsn(at.getOpcode(), at.owner, at.name, at.desc, at.itf);
        h.visitVarInsn(Opcodes.ILOAD, 3);
        h.visitVarInsn(Opcodes.ILOAD, 4);
        h.visitMethodInsn(Opcodes.INVOKESTATIC, TERRAIN, "seenHeight", "(" + optional + "II)" + optional, false);
        h.visitInsn(Opcodes.ARETURN);
        h.visitMaxs(8, 7);
        c.methods.add(h);
        Hooks.method(c, "getBaseHeight", base).instructions.set(at, new MethodInsnNode(Opcodes.INVOKESTATIC, name, h.name, desc, false));
        ClassWriter w = new ClassWriter(0);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), loop.detail + "; structures' height queries ask Blood first");
    }

    private static ZipSwap.Result loop(byte[] bytes, String other) {
        ClassNode c = new ClassNode();
        new ClassReader(bytes).accept(c, ClassReader.EXPAND_FRAMES);
        MethodNode fill = null;
        for (MethodNode m : c.methods) {
            int state = 0, end = 0;
            for (AbstractInsnNode i : m.instructions) if (i instanceof MethodInsnNode && ((MethodInsnNode) i).owner.equals(CHUNK)) {
                if (((MethodInsnNode) i).name.equals("getInterpolatedState")) state++;
                if (((MethodInsnNode) i).name.equals("stopInterpolation")) end++;
            }
            if (state == 1 && end == 1 && m.desc.contains("L" + LEVELGEN + "RandomState;") && m.desc.endsWith("II)Lnet/minecraft/world/level/chunk/ChunkAccess;")) {
                if (fill != null) return new ZipSwap.Result(null, "two fill loops");
                fill = m;
            }
        }
        if (fill == null) return new ZipSwap.Result(null, "no fill loop of the known shape");
        Type[] args = Type.getArgumentTypes(fill.desc);
        int random = -1, slot = 1, minY = -1, count = -1;
        for (int i = 0; i < args.length; i++) {
            if (args[i].getInternalName() != null && args[i].getInternalName().equals(LEVELGEN + "RandomState")) random = slot;
            if (i == args.length - 2) minY = slot;
            if (i == args.length - 1) count = slot;
            slot += args[i].getSize();
        }
        AbstractInsnNode init = null;
        int steps = 0, states = 0, flags = 0;
        for (AbstractInsnNode i : fill.instructions) if (i instanceof MethodInsnNode) {
            MethodInsnNode m = (MethodInsnNode) i;
            if (m.owner.equals(CHUNK) && m.name.equals("initializeForFirstCellX")) init = init == null ? i : fill.instructions.getFirst();
        }
        if (init == null || !(init.getPrevious() instanceof VarInsnNode)) return new ZipSwap.Result(null, "the fill loop starts in an unknown way");
        AbstractInsnNode start = init.getPrevious();
        int run = fill.maxLocals, noise = ((VarInsnNode) start).var;
        fill.maxLocals += 1;
        fill.maxStack += 6;
        for (AbstractInsnNode i : fill.instructions.toArray()) {
            if (!(i instanceof MethodInsnNode)) continue;
            MethodInsnNode m = (MethodInsnNode) i;
            if (m.owner.equals(CHUNK) && STEPS.contains(m.name + m.desc)) {
                helper(c, fill, m, run, null, null, m.name.equals("stopInterpolation") ? "end" : null, "(L" + TERRAIN + ";)V");
                steps++;
            } else if (m.owner.equals(CHUNK) && m.name.equals("getInterpolatedState")) {
                states++;
            } else if (m.owner.equals(AQUIFER) && m.name.equals("shouldScheduleFluidUpdate")) {
                helper(c, fill, m, run, "update", "()Z", "seenUpdate", "(ZL" + TERRAIN + ";)Z");
                flags++;
            }
        }
        if (steps != STEPS.size() || states != 1 || flags != 1) return new ZipSwap.Result(null, "the fill loop has " + steps + " steps, " + states + " states, " + flags + " flags");
        InsnList a = new InsnList();
        a.add(new VarInsnNode(Opcodes.ALOAD, noise));
        a.add(new VarInsnNode(Opcodes.ALOAD, 0));
        a.add(new VarInsnNode(Opcodes.ALOAD, random));
        a.add(new VarInsnNode(Opcodes.ILOAD, minY));
        a.add(new VarInsnNode(Opcodes.ILOAD, count));
        a.add(new MethodInsnNode(Opcodes.INVOKESTATIC, TERRAIN, "begin", "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;II)L" + TERRAIN + ";", false));
        a.add(new VarInsnNode(Opcodes.ASTORE, run));
        AbstractInsnNode last = fill.instructions.getLast();
        while (last.getOpcode() != Opcodes.ARETURN) last = last.getPrevious();
        AbstractInsnNode chunk = last.getPrevious();
        // the whole chunk at once, where the loop is the game's own: its frame is then known too
        boolean whole = other.isEmpty() && chunk.getOpcode() == Opcodes.ALOAD && noise == 7 && run >= 14;
        if (whole) {
            LabelNode go = new LabelNode();
            whole(a, run, noise, ((VarInsnNode) chunk).var, "whole", "Z");
            a.add(new JumpInsnNode(Opcodes.IFEQ, go));
            a.add(new VarInsnNode(Opcodes.ALOAD, ((VarInsnNode) chunk).var));
            a.add(new InsnNode(Opcodes.ARETURN));
            a.add(go);
            List<Object> at = new ArrayList<Object>();
            at.add(c.name);
            for (Type t : args) at.add(t.getSort() == Type.INT ? Opcodes.INTEGER : t.getInternalName());
            at.addAll(Arrays.<Object>asList(CHUNK, LEVELGEN + "Heightmap", LEVELGEN + "Heightmap", "net/minecraft/world/level/ChunkPos", Opcodes.INTEGER, Opcodes.INTEGER, AQUIFER));
            while (at.size() < run) at.add(Opcodes.TOP);
            at.add(TERRAIN);
            a.add(new FrameNode(Opcodes.F_NEW, at.size(), at.toArray(), 0, new Object[0]));
            InsnList e = new InsnList();
            whole(e, run, noise, ((VarInsnNode) chunk).var, "check", "V");
            fill.instructions.insertBefore(chunk, e);
            MethodNode clinit = Hooks.method(c, "<clinit>", "()V");
            if (clinit == null) {
                clinit = new MethodNode(Opcodes.ACC_STATIC, "<clinit>", "()V", null, null);
                clinit.instructions.add(new InsnNode(Opcodes.RETURN));
                c.methods.add(clinit);
            }
            InsnList d = new InsnList();
            d.add(new MethodInsnNode(Opcodes.INVOKESTATIC, "java/lang/invoke/MethodHandles", "lookup", "()Ljava/lang/invoke/MethodHandles$Lookup;", false));
            d.add(new MethodInsnNode(Opcodes.INVOKESTATIC, TERRAIN, "define", "(Ljava/lang/invoke/MethodHandles$Lookup;)V", false));
            clinit.instructions.insert(d);
            clinit.maxStack = Math.max(clinit.maxStack, 1);
        }
        Terrain.writes(GENERATOR, whole ? "" : "the fill loop is another: " + other);
        AbstractInsnNode from = a.getLast();
        fill.instructions.insertBefore(start, a);
        // every stack map after that point also holds the new local
        for (AbstractInsnNode i = from.getNext(); i != null; i = i.getNext()) if (i instanceof FrameNode) {
            FrameNode f = (FrameNode) i;
            List<Object> locals = new ArrayList<Object>(f.local);
            int size = 0;
            for (Object o : locals) size += o == Opcodes.LONG || o == Opcodes.DOUBLE ? 2 : 1;
            for (; size < run; size++) locals.add(Opcodes.TOP);
            locals.add(TERRAIN);
            f.local = locals;
        }
        ClassWriter w = new ClassWriter(0);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), "the fill loop takes its blocks from Blood; the first chunks and one in 64 also run stock and are compared block by block" + (whole ? "; its sections are written whole" : "; written block by block: " + other));
    }

    private static void whole(InsnList a, int run, int noise, int chunk, String name, String answer) {
        for (int v : new int[] { run, noise, chunk }) a.add(new VarInsnNode(Opcodes.ALOAD, v));
        a.add(new MethodInsnNode(Opcodes.INVOKESTATIC, TERRAIN, name, "(L" + TERRAIN + ";" + "Ljava/lang/Object;Ljava/lang/Object;)" + answer, false));
    }

    /**
     * Replaces the call `m` with a private static method of the generator that takes the same operands and the chunk's Terrain: when Blood
     * did the chunk it returns `ours` (or nothing), otherwise it makes the game's call and passes the answer through `check`.
     */
    private static void helper(ClassNode c, MethodNode fill, MethodInsnNode m, int run, String ours, String oursDesc, String check, String checkDesc) {
        Type[] args = Type.getArgumentTypes(m.desc);
        Type ret = Type.getReturnType(m.desc);
        StringBuilder d = new StringBuilder("(L" + m.owner + ";");
        for (Type t : args) d.append(t.getDescriptor());
        String desc = d + "L" + TERRAIN + ";)" + ret.getDescriptor(), name = "mchyper$" + m.name;
        List<Object> locals = new ArrayList<Object>();
        locals.add(m.owner);
        int terrain = 1;
        for (Type t : args) { locals.add(t.getSort() == Type.DOUBLE ? Opcodes.DOUBLE : Opcodes.INTEGER); terrain += t.getSize(); }
        locals.add(TERRAIN);
        MethodNode h = new MethodNode(Opcodes.ASM9, Opcodes.ACC_PRIVATE | Opcodes.ACC_STATIC | Opcodes.ACC_SYNTHETIC, name, desc, null, null);
        boolean end = "end".equals(check);
        Label call = new Label();
        h.visitVarInsn(Opcodes.ALOAD, terrain);
        h.visitJumpInsn(Opcodes.IFNULL, call);
        h.visitVarInsn(Opcodes.ALOAD, terrain);
        h.visitFieldInsn(Opcodes.GETFIELD, TERRAIN, "live", "Z");
        h.visitJumpInsn(Opcodes.IFEQ, call);
        if (end) { h.visitVarInsn(Opcodes.ALOAD, terrain); h.visitMethodInsn(Opcodes.INVOKESTATIC, TERRAIN, check, checkDesc, false); }
        // the position moves on without the interpolation: hooks of mods into the block rule read it
        String move = m.name.equals("advanceCellX") ? "cellX" : m.name.equals("selectCellYZ") ? "cellYZ" : m.name.startsWith("updateFor") ? m.name.substring(9).toLowerCase(Locale.ROOT) : null;
        if (move != null) {
            h.visitVarInsn(Opcodes.ALOAD, 0);
            h.visitVarInsn(Opcodes.ILOAD, 1);
            if (move.equals("cellYZ")) h.visitVarInsn(Opcodes.ILOAD, 2);
            h.visitMethodInsn(Opcodes.INVOKEINTERFACE, ACCESS, "mchyper$" + move, move.equals("cellYZ") ? "(II)V" : "(I)V", true);
        }
        if (ours != null) { h.visitVarInsn(Opcodes.ALOAD, terrain); h.visitMethodInsn(Opcodes.INVOKEVIRTUAL, TERRAIN, ours, oursDesc, false); }
        leave(h, ret);
        h.visitLabel(call);
        h.visitFrame(Opcodes.F_NEW, locals.size(), locals.toArray(), 0, new Object[0]);
        h.visitVarInsn(Opcodes.ALOAD, 0);
        int at = 1;
        for (Type t : args) { h.visitVarInsn(t.getOpcode(Opcodes.ILOAD), at); at += t.getSize(); }
        h.visitMethodInsn(m.getOpcode(), m.owner, m.name, m.desc, m.itf);
        if (check != null) { h.visitVarInsn(Opcodes.ALOAD, terrain); h.visitMethodInsn(Opcodes.INVOKESTATIC, TERRAIN, check, checkDesc, false); }
        leave(h, ret);
        h.visitMaxs(at + 3, terrain + 1);
        c.methods.add(h);
        fill.instructions.insertBefore(m, new VarInsnNode(Opcodes.ALOAD, run));
        fill.instructions.set(m, new MethodInsnNode(Opcodes.INVOKESTATIC, c.name, name, desc, false));
    }

    private static void leave(MethodNode h, Type ret) {
        if (ret.getSort() == Type.OBJECT) h.visitTypeInsn(Opcodes.CHECKCAST, ret.getInternalName());
        h.visitInsn(ret.getOpcode(Opcodes.IRETURN));
    }
}
