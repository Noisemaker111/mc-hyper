// Family "world-io-nbt.section-pack": a chunk section's packing for a save is done in Blood (src/game/.../HyperPack, blood-dropin/pack.blood).
// All the code it stands in for must be the game's own.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Packs;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class PackPatch extends FamilyPatch implements Opcodes {
    private static final String N = "net/minecraft/", C = N + "world/level/chunk/", CONTAINER = C + "PalettedContainer", HASHED = C + "HashMapPalette", OBJ = "Ljava/lang/Object;",
        PACK = "(L" + N + "core/IdMap;L" + CONTAINER + "$Strategy;)L" + C + "PalettedContainerRO$PackedData;";
    /** "name descriptor hash"; a second hash is NeoForge's build of the same code. */
    private static final Map<String, String> SHAPES = new HashMap<String, String>();
    static {
        SHAPES.put(CONTAINER, "pack " + PACK + " ca0f5204b85943b1,ac24dd2bb095e707;;swapPalette ([ILjava/util/function/IntUnaryOperator;)V 003c6d5f2f5aaf05;;lambda$pack$11 (L" + HASHED + ";I)I fbc711d0c469e482");
        SHAPES.put(HASHED, "idFor (" + OBJ + ")I ff9d3c37b57de880;;getEntries ()Ljava/util/List; 2152802dcf0daabc;;getSize ()I 41b15d88fc9290db");
        SHAPES.put(N + "util/CrudeIncrementalIntIdentityHashBiMap", "add (" + OBJ + ")I 66fc610e9fee1944;;getId (" + OBJ + ")I 41694bdd75a4732b;;iterator ()Ljava/util/Iterator; 524096334e86fb8c");
        SHAPES.put(N + "util/SimpleBitStorage", "<init> (II[I)V bb39fdfdf3d863a1;;unpack ([I)V 9513913aca1ecd63");
        Packs.PART.needed = SHAPES.size();
    }

    @Override public String id() { return Packs.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            ClassNode c = Hooks.node(in);
            for (String one : SHAPES.get(name).split(";;(?=[\\w<])")) {
                String[] p = one.split(" ");
                String why = Hooks.pinned(loader, in, name, p[0], p[1], Arrays.asList(p[2].split(",")));
                if (!why.isEmpty()) {
                    MethodNode m = Hooks.method(c, p[0], p[1]);
                    if (m == null || !Structural.hasNoMixin(c, m)) throw new Exception(why);
                }
            }
            if (!name.equals(CONTAINER)) { Packs.PART.proved(name); return new ZipSwap.Result(in, "shape proved unchanged"); }
            for (FieldNode f : c.fields) if (f.name.equals("data")) f.access = f.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC;
            MethodNode m = Hooks.method(c, "pack", PACK);
            c.methods.add(AroundPatch.copy(m, "mchyper$pack"));
            InsnList l = new InsnList();
            LabelNode go = new LabelNode();
            AroundPatch.args(l, m);
            l.add(new MethodInsnNode(INVOKESTATIC, C + "HyperPack", "pack", "(L" + CONTAINER + ";" + PACK.substring(1), false));
            l.add(new InsnNode(DUP));
            l.add(new JumpInsnNode(IFNULL, go));
            l.add(new InsnNode(ARETURN));
            l.add(go);
            l.add(new FrameNode(F_SAME1, 0, null, 1, new Object[] { C + "PalettedContainerRO$PackedData" }));
            l.add(new InsnNode(POP));
            m.instructions.insert(l);
            AroundPatch.define(c, "HyperPack", null);
            Packs.PART.proved(name);
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), "a section is packed for a save in Blood; shadow-verified at run time");
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Packs.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }
}
