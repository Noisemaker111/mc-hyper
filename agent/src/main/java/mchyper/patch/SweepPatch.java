// Family "entity-tick.who-sees-whom": when a player moves, the game's loop over every tracked entity gets only the entities that player starts or
// stops seeing (src/game/.../HyperSweep, blood-dropin/sweep.blood). Everything the answer depends on must be the game's own code, and every write of it seen.
package mchyper.patch;

import java.util.*;
import java.util.concurrent.Callable;
import mchyper.bridge.Sweeps;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class SweepPatch extends FamilyPatch implements Opcodes {
    private static final String LEVEL = "net/minecraft/server/level/", MAP = LEVEL + "ChunkMap", TRACKED = MAP + "$TrackedEntity", PLAYER = LEVEL + "ServerPlayer", VIEW = LEVEL + "ChunkTrackingView",
        ENTITY = "net/minecraft/world/entity/Entity", VEC = "net/minecraft/world/phys/Vec3", CHUNK = "net/minecraft/world/level/ChunkPos", SENDER = "net/minecraft/server/network/PlayerChunkSender",
        BRIDGE = "mchyper/bridge/Sweeps", ON = "mchyper$sweeps";

    /** Class to the methods that must be the game's own: "name descriptor hash...", ";" between them. */
    private static final Map<String, String> SHAPES = new HashMap<String, String>();
    static {
        SHAPES.put(MAP, "isChunkTracked (L" + PLAYER + ";II)Z 3507b2e559d385a2");
        SHAPES.put(TRACKED, "updatePlayer (L" + PLAYER + ";)V 2396f3e0b039c5ba fb3fd5160150afbe;getEffectiveRange ()I 857f0276998881e0;scaledRange (I)I fc6df3b11f3b2efb");
        SHAPES.put(ENTITY, "position ()L" + VEC + "; a271d36470d77ace;chunkPosition ()L" + CHUNK + "; 031ed3eb6062bfc1;broadcastToPlayer (L" + PLAYER + ";)Z 718d38a0687a320a;getPassengers ()Ljava/util/List; fefa454e3d715595;"
            + "getIndirectPassengers ()Ljava/lang/Iterable; d06a02740158fb69;getIndirectPassengersStream ()Ljava/util/stream/Stream; cd6b053ec6e7ac92");
        SHAPES.put(VIEW, "contains (II)Z 59a0300b546ff65c;isWithinDistance (IIIIIZ)Z d2ae6a14cb0cd61a");
        SHAPES.put(VIEW + "$Positioned", "contains (IIZ)Z cabd70d341e76521;center ()L" + CHUNK + "; 29fc01b57f51533e;viewDistance ()I 0eb3998f1efc616c");
        SHAPES.put(VIEW + "$1", "contains (IIZ)Z 4011dcc031b9332b");
        SHAPES.put(SENDER, "isPending (J)Z 2e3c578d7b28d146");
        SHAPES.put(VEC, "");
        SHAPES.put(CHUNK, "");
        Sweeps.needed = SHAPES.size();
        Sweeps.watch = new Callable<String>() {
            @Override public String call() {
                Writes.watch(ENTITY, "position", "chunkPosition", "passengers");
                Writes.watch(VEC, "x", "z");
                for (String f : new String[] {"position", "chunkPosition", "passengers"}) { String w = Writes.foreignWriters(ENTITY, f); if (w != null) return w; }
                for (String f : new String[] {"x", "z"}) { String w = Writes.foreignWriters(VEC, f); if (w != null) return w; }
                return null;
            }
        };
    }

    @Override public String id() { return Sweeps.ID; }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            String how = "";
            for (String one : SHAPES.get(name).split(";(?=[a-zA-Z]+ \\()")) {
                if (one.isEmpty()) continue;
                List<String> p = Arrays.asList(one.split(" "));
                String is = ShapeHash.ofMethod(in, p.get(0), p.get(1));
                if (!p.subList(2, p.size()).contains(is)) throw new Exception(p.get(0) + " is not the code the sweep was ported from (" + is + ")");
            }
            ClassNode c = Hooks.node(in);
            if ((c.version & 0xffff) < V9) throw new Exception("before Java 9");
            if (name.equals(MAP)) how = map(c);
            else if (name.equals(TRACKED)) how = tracked(c);
            else if (name.equals(ENTITY)) how = entity(c);
            else if (name.equals(SENDER)) { open(c, "pendingChunks"); how = "its waiting chunks can be read"; }
            else if (name.equals(VEC)) how = isFinal(c, "x") && isFinal(c, "z") ? "" : TrackPass2.inPlaceCalls(c, VEC, new HashSet<String>(Arrays.asList("x", "z")))[0] + " in-place write(s) of a coordinate reported";
            else for (String f : name.equals(CHUNK) ? new String[] {"x", "z"} : name.endsWith("$Positioned") ? new String[] {"center", "viewDistance"} : new String[0])
                if (!isFinal(c, f)) throw new Exception(f + " is not final");
            Sweeps.proved(name);
            if (how.isEmpty()) return new ZipSwap.Result(in, "shape proved unchanged");
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), how);
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Sweeps.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }

    private static FieldNode field(ClassNode c, String name) throws Exception {
        for (FieldNode f : c.fields) if (f.name.equals(name)) return f;
        throw new Exception("no field " + name);
    }

    private static boolean isFinal(ClassNode c, String name) throws Exception { return (field(c, name).access & ACC_FINAL) != 0; }

    /** Lets the class beside the game's read a field that nothing may replace. */
    private static void open(ClassNode c, String name) throws Exception {
        FieldNode f = field(c, name);
        if ((f.access & ACC_FINAL) == 0) throw new Exception(name + " is not final");
        f.access = f.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC;
    }

    private static void add(ClassNode c, String name, String desc) { c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, name, desc, null, null)); }

    private static String map(ClassNode c) throws Exception {
        open(c, "entityMap");
        MethodNode move = Hooks.method(c, "move", "(L" + PLAYER + ";)V"), init = Hooks.method(c, "<clinit>", "()V");
        if (move == null || init == null) throw new Exception("no move or class initialiser");
        VarInsnNode it = loop(move);
        LabelNode top = (LabelNode) it.getNext();
        InsnList l = new InsnList();
        l.add(new FieldInsnNode(GETSTATIC, MAP, ON, "Z"));
        l.add(new JumpInsnNode(IFEQ, top));
        l.add(new VarInsnNode(ALOAD, it.var));
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new VarInsnNode(ALOAD, 1));
        l.add(new MethodInsnNode(INVOKESTATIC, LEVEL + "HyperSweep", "sweep", "(Ljava/util/Iterator;L" + MAP + ";L" + PLAYER + ";)Ljava/util/Iterator;", false));
        l.add(new VarInsnNode(ASTORE, it.var));
        move.instructions.insert(it, l);
        InsnList d = new InsnList();
        d.add(new MethodInsnNode(INVOKESTATIC, "java/lang/invoke/MethodHandles", "lookup", "()Ljava/lang/invoke/MethodHandles$Lookup;", false));
        d.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "define", "(Ljava/lang/invoke/MethodHandles$Lookup;)Z", false));
        d.add(new FieldInsnNode(PUTSTATIC, MAP, ON, "Z"));
        init.instructions.insert(d);
        c.fields.add(new FieldNode(ACC_PRIVATE | ACC_STATIC | ACC_FINAL | ACC_SYNTHETIC, ON, "Z", null, null));
        add(c, "mchyper$sweep", "Ljava/lang/Object;");
        return "a moving player's loop over the tracked entities gets only those whose answer changes; shadow-verified at run time";
    }

    /** For a loop finder: past the code {@link #map} put between the iterator's store and the loop. */
    static AbstractInsnNode skip(AbstractInsnNode store) {
        AbstractInsnNode p = Sym.real(store.getNext());
        if (p == null || p.getOpcode() != GETSTATIC || !((FieldInsnNode) p).name.equals(ON)) return store;
        while (p.getOpcode() != ASTORE) p = p.getNext();
        return p;
    }

    /**
     * The store of the iterator of {@code for (t : entityMap.values()) if (t.entity == player) t.updatePlayers(..); else t.updatePlayer(player);},
     * the loop's whole body: with anything else in it, an entity left out would miss that.
     */
    private static VarInsnNode loop(MethodNode m) throws Exception {
        List<AbstractInsnNode> code = new ArrayList<AbstractInsnNode>();
        for (AbstractInsnNode i : m.instructions) if (i.getOpcode() >= 0) code.add(i);
        String[] want = {"getfield entityMap", "values", "iterator", "astore I", "aload I", "hasNext", "ifeq", "aload I", "next", "checkcast " + TRACKED, "astore T", "aload T", "getfield entity", "aload 1", "if_acmpne",
            "aload T", "aload 0", "getfield level", "players", "updatePlayers", "goto", "aload T", "aload 1", "updatePlayer", "goto"};
        VarInsnNode found = null;
        for (int s = 0; s + want.length < code.size(); s++) {
            int it = -1, t = -1;
            boolean ok = true;
            for (int k = 0; ok && k < want.length; k++) {
                AbstractInsnNode i = code.get(s + k);
                String w = want[k];
                int op = i.getOpcode();
                if (w.equals("astore I")) { ok = op == ASTORE; if (ok) it = ((VarInsnNode) i).var; }
                else if (w.equals("astore T")) { ok = op == ASTORE; if (ok) t = ((VarInsnNode) i).var; }
                else if (w.startsWith("aload")) ok = op == ALOAD && ((VarInsnNode) i).var == (w.endsWith("I") ? it : w.endsWith("T") ? t : w.charAt(6) - '0');
                else if (w.startsWith("getfield")) ok = op == GETFIELD && ((FieldInsnNode) i).name.equals(w.substring(9));
                else if (w.startsWith("checkcast")) ok = op == CHECKCAST && ((TypeInsnNode) i).desc.equals(w.substring(10));
                else if (w.equals("ifeq")) ok = op == IFEQ && Sym.real(((JumpInsnNode) i).label) == code.get(s + want.length);
                else if (w.equals("if_acmpne")) ok = op == IF_ACMPNE && Sym.real(((JumpInsnNode) i).label) == code.get(s + 21);
                else if (w.equals("goto")) ok = op == GOTO && (Sym.real(((JumpInsnNode) i).label) == code.get(s + 4) || k == 20 && Sym.real(((JumpInsnNode) i).label) == code.get(s + 24));
                else ok = i instanceof MethodInsnNode && ((MethodInsnNode) i).name.equals(w);
            }
            if (!ok) continue;
            if (found != null) throw new Exception("move has two such loops");
            found = (VarInsnNode) code.get(s + 3);
        }
        if (found == null) throw new Exception("move's loop over the tracked entities holds other code");
        if (!(found.getNext() instanceof LabelNode)) throw new Exception("no label at the loop's top");
        return found;
    }

    private static String tracked(ClassNode c) throws Exception {
        if (!isFinal(c, "entity")) throw new Exception("entity is not final");
        open(c, "range");
        open(c, "seenBy");
        add(c, "mchyper$row", "I");
        for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions.toArray()) {
            if (i.getOpcode() != PUTFIELD || !((FieldInsnNode) i).name.equals("seenBy")) continue;
            InsnList l = new InsnList();
            l.add(new MethodInsnNode(INVOKESTATIC, TrackPass2.STORE, "wrapSeen", "(Ljava/lang/Object;)Ljava/lang/Object;", false));
            l.add(new TypeInsnNode(CHECKCAST, "java/util/Set"));
            m.instructions.insertBefore(i, l);
        }
        return "changes of who sees an entity are reported";
    }

    private static String entity(ClassNode c) throws Exception {
        Set<String> fields = new HashSet<String>(Arrays.asList("position", "chunkPosition", "passengers"));
        for (String f : fields) field(c, f);
        add(c, "mchyper$at", "Ljava/lang/Object;");
        add(c, "mchyper$row", "I");
        int n = 0;
        for (MethodNode m : c.methods) {
            if (m.name.equals("<init>")) continue; // no level tracks it yet
            for (AbstractInsnNode i : m.instructions.toArray()) {
                if (i.getOpcode() != PUTFIELD || !((FieldInsnNode) i).owner.equals(ENTITY) || !fields.contains(((FieldInsnNode) i).name)) continue;
                m.instructions.insertBefore(i, new InsnNode(DUP2));
                InsnList l = new InsnList();
                l.add(new InsnNode(POP));
                l.add(new InsnNode(DUP));
                l.add(new FieldInsnNode(GETFIELD, ENTITY, "mchyper$at", "Ljava/lang/Object;"));
                l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "touched", "(Ljava/lang/Object;Ljava/lang/Object;)V", false));
                m.instructions.insert(i, l);
                n++;
            }
        }
        return n + " writes of an entity's position, chunk or riders reported";
    }
}
