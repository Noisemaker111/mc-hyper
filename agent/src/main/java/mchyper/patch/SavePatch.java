// Family "world-io-nbt.section-tags": a chunk section's blocks and biomes become tags for a save without going through the game's codecs (src/game/.../HyperSave).
// The game's own code they stand in for: how the two codecs are made, what a container's codec writes, and how NBT collects a list and a record.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Saves;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class SavePatch extends FamilyPatch implements Opcodes {
    private static final String N = "net/minecraft/", C = N + "world/level/chunk/", SAVER = C + "storage/ChunkSerializer", CONTAINER = C + "PalettedContainer", RO = "L" + C + "PalettedContainerRO", OPS = N + "nbt/NbtOps",
        CODEC = "Lcom/mojang/serialization/Codec;", RESULT = "Lcom/mojang/serialization/DataResult;", OBJ = "Ljava/lang/Object;", TAG = "L" + N + "nbt/Tag;", COMPOUND = "L" + N + "nbt/CompoundTag;", MAP = "L" + N + "core/IdMap;", HOW = "L" + CONTAINER + "$Strategy;",
        BIOMES = "(L" + N + "core/Registry;)" + CODEC, START = "(Lcom/mojang/serialization/DynamicOps;" + OBJ + ")" + RESULT, COLLECTOR = OPS + "$ListCollector", LIST = N + "nbt/ListTag", OFFSETS = "([Lit/unimi/dsi/fastutil/shorts/ShortList;)L" + LIST + ";";
    /** "name descriptor hash", the same in Mojang's and NeoForge's builds. */
    private static final Map<String, String> SHAPES = new HashMap<String, String>();
    static {
        SHAPES.put(SAVER, "makeBiomeCodec " + BIOMES + " 74c9c7eb14749059;;packOffsets " + OFFSETS + " 67e8f2ab4ecaf51a");
        SHAPES.put(CONTAINER, "codecRW (" + MAP + CODEC + HOW + OBJ + ")" + CODEC + " 6d102e12fe02cdc5;;codecRO (" + MAP + CODEC + HOW + OBJ + ")" + CODEC + " 6d102e12fe02cdc5"
            + ";;codec (" + MAP + CODEC + HOW + OBJ + RO + "$Unpacker;)" + CODEC + " 33fe311900ce897a;;lambda$codec$5 (" + MAP + HOW + RO + ";)" + RO + "$PackedData; 3333a38811b9413c"
            + ";;lambda$codec$3 (" + CODEC + OBJ + "Lcom/mojang/serialization/codecs/RecordCodecBuilder$Instance;)Lcom/mojang/datafixers/kinds/App; af91cd1f544b4a83");
        SHAPES.put(OPS, "mergeToList (" + TAG + "Ljava/util/List;)" + RESULT + " a46befa1001e4fae;;createCollector (" + TAG + ")Ljava/util/Optional; 7708920b7b0442f7;;createLongList (Ljava/util/stream/LongStream;)" + TAG + " 284a085aa7507205"
            + ";;mapBuilder ()Lcom/mojang/serialization/RecordBuilder; f31dfca0c88d64fb;;lambda$mergeToList$5 (Ljava/util/List;L" + COLLECTOR + ";)" + RESULT + " aa1cbdb2ecd88b81");
        SHAPES.put(LIST, "<init> (Ljava/util/List;B)V 432f15b952defea8;;<init> ()V 7d51e8ad3dff3f02;;add (I" + TAG + ")V facdf6fe8e2ce563;;addTag (I" + TAG + ")Z c7859095f3fcf7c9;;updateType (" + TAG + ")Z 627526197e03c473");
        SHAPES.put(COLLECTOR, "acceptAll (Ljava/lang/Iterable;)L" + COLLECTOR + "; 40829cd5d5690f9e");
        SHAPES.put(OPS + "$InitialListCollector", "accept (" + TAG + ")L" + COLLECTOR + "; fd57857b23638949");
        SHAPES.put(OPS + "$HeterogenousListCollector", "accept (" + TAG + ")L" + COLLECTOR + "; 6f9193690f8b3d67;;wrapIfNeeded (" + TAG + ")" + TAG + " 4633d47b156fa9b3;;isWrapper (" + COMPOUND + ")Z 173503c87ae8af6a;;result ()" + TAG + " eaff078e92e684be");
        SHAPES.put(OPS + "$HomogenousListCollector", "<init> (" + TAG + ")V 6cef07027d6573f3;;accept (" + TAG + ")L" + COLLECTOR + "; 8f1fed1987aa1cf6;;result ()" + TAG + " 5f013104e67ce259");
        SHAPES.put(OPS + "$NbtRecordBuilder", "initBuilder ()" + COMPOUND + " 479636581354eb0f;;append (Ljava/lang/String;" + TAG + COMPOUND + ")" + COMPOUND + " ddd3fdd0c29103bd;;build (" + COMPOUND + TAG + ")" + RESULT + " 3aeddb27d46519e5");
        Saves.PART.needed = SHAPES.size();
    }

    @Override public String id() { return Saves.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            for (String one : SHAPES.get(name).split(";;(?=[\\w<])")) {
                String[] p = one.split(" ");
                String why = Hooks.verified(loader, in, name, p[0], p[1], p[2]);
                if (!why.isEmpty()) throw new Exception(why);
            }
            if (name.equals(LIST)) {
                ClassNode c = Hooks.node(in);
                MethodNode m = Hooks.method(c, "<init>", "(Ljava/util/List;B)V");
                m.access = m.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC;
                Saves.PART.proved(name);
                ClassWriter w = new ClassWriter(0);
                c.accept(w);
                return new ZipSwap.Result(w.toByteArray(), "a list can be made with its tags in it");
            }
            if (!name.equals(SAVER)) { Saves.PART.proved(name); return new ZipSwap.Result(in, "shape proved unchanged"); }
            ClassNode c = Hooks.node(in);
            madeOf(c);
            int calls = 0;
            for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions.toArray()) {
                if (!(i instanceof MethodInsnNode) || !((MethodInsnNode) i).name.equals("encodeStart") || !((MethodInsnNode) i).desc.equals(START)) continue;
                AbstractInsnNode next = Sym.real(i.getNext()); // only where the tag is all that is looked at: an answer of the game's also says how stable it is
                if (!(next instanceof MethodInsnNode) || !((MethodInsnNode) next).name.equals("getOrThrow") || !((MethodInsnNode) next).desc.equals("()" + OBJ)) continue;
                m.instructions.set(i, new MethodInsnNode(INVOKESTATIC, C + "storage/HyperSave", "encodeStart", "(" + CODEC + START.substring(1), false));
                calls++;
            }
            if (calls != 2) throw new Exception("it has " + calls + " containers made into tags, not a section's blocks and biomes");
            for (FieldNode f : c.fields) if (f.name.equals("BLOCK_STATE_CODEC")) f.access = f.access & ~ACC_PRIVATE | ACC_PUBLIC;
            instead(c, "makeBiomeCodec", BIOMES, "biomes");
            instead(c, "packOffsets", OFFSETS, "offsets");
            AroundPatch.define(c, "HyperSave", null);
            Saves.PART.proved(name);
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), "a section's blocks and biomes are written as tags without the codecs; shadow-verified at run time");
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Saves.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }

    /** Has a method of one argument answered by HyperSave while the part is on, and keeps the game's own beside it. */
    private static void instead(ClassNode c, String name, String desc, String by) {
        MethodNode m = Hooks.method(c, name, desc);
        c.methods.add(AroundPatch.copy(m, "mchyper$" + by));
        InsnList l = new InsnList();
        LabelNode go = new LabelNode();
        l.add(new FieldInsnNode(GETSTATIC, "mchyper/bridge/Saves", "PART", "Lmchyper/bridge/Around$Part;"));
        l.add(new MethodInsnNode(INVOKEVIRTUAL, "mchyper/bridge/Around$Part", "on", "()Z", false));
        l.add(new JumpInsnNode(IFEQ, go));
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new MethodInsnNode(INVOKESTATIC, C + "storage/HyperSave", by, desc, false));
        l.add(new InsnNode(ARETURN));
        AroundPatch.first(m, l, go);
    }

    /** The blocks' codec must be made once, of what HyperSave takes it to be made of. The rest of the class's start is a mod's to add to: a field of its own is set there. */
    private static void madeOf(ClassNode c) throws Exception {
        String[] want = { N + "world/level/block/Block.BLOCK_STATE_REGISTRY", N + "world/level/block/state/BlockState.CODEC", CONTAINER + "$Strategy.SECTION_STATES", N + "world/level/block/Blocks.AIR", N + "world/level/block/Block.defaultBlockState", CONTAINER + ".codecRW" };
        int made = 0;
        for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions) {
            if (i.getOpcode() != PUTSTATIC || !((FieldInsnNode) i).name.equals("BLOCK_STATE_CODEC") || !((FieldInsnNode) i).owner.equals(SAVER)) continue;
            AbstractInsnNode p = i;
            for (int k = want.length - 1; k >= 0; k--) {
                do p = p.getPrevious(); while (p != null && p.getOpcode() < 0);
                String is = p instanceof FieldInsnNode && p.getOpcode() == GETSTATIC ? ((FieldInsnNode) p).owner + "." + ((FieldInsnNode) p).name : p instanceof MethodInsnNode ? ((MethodInsnNode) p).owner + "." + ((MethodInsnNode) p).name : "";
                if (!is.equals(want[k])) throw new Exception("its blocks' codec is made another way");
            }
            made++;
        }
        if (made != 1) throw new Exception("its blocks' codec is set " + made + " times");
    }
}
