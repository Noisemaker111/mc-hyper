// Family "entity-tick.attribute-lookup": a creature's attribute is found once for each name it is asked by (src/game/.../HyperHeld).
// No Blood: the answer is one of the game's own objects, and what is left is one look in a table. Nothing may take an attribute out of the game's map again, a mod's code included.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Held;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class HeldPatch extends FamilyPatch implements Opcodes {
    private static final String A = "net/minecraft/world/entity/ai/attributes/", MAP = A + "AttributeMap", SUPPLIER = A + "AttributeSupplier", IS = "L" + A + "AttributeInstance;", NAME = "(Lnet/minecraft/core/Holder;)";
    private static final Map<String, String> SHAPES = new HashMap<String, String>();
    static {
        SHAPES.put(MAP, "getInstance " + NAME + IS + " e12da2c94757544c;;getValue " + NAME + "D 8538c75ecea9a264;;lambda$getInstance$1 " + NAME + IS + " fcdc86b94f0eb411");
        SHAPES.put(SUPPLIER, "getAttributeInstance " + NAME + IS + " 71d065dc03ce0c92;;getValue " + NAME + "D b0eb482aad18258d;;createInstance (Ljava/util/function/Consumer;Lnet/minecraft/core/Holder;)" + IS + " 2dad1262bd5fba6d");
        Held.PART.needed = SHAPES.size();
    }

    @Override public String id() { return Held.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            for (String one : SHAPES.get(name).split(";;")) {
                String[] p = one.split(" ");
                String why = Hooks.pinned(loader, in, name, p[0], p[1], p[2]);
                if (!why.isEmpty()) throw new Exception(why);
            }
            ClassNode c = Hooks.node(in);
            kept(c, name.equals(MAP) ? "attributes" : "instances");
            if (name.equals(SUPPLIER)) open(c);
            else {
                for (FieldNode f : c.fields) if (f.name.equals("attributes") || f.name.equals("supplier")) f.access = f.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC;
                c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, "mchyper$held", "Ljava/lang/Object;", null, null));
                through(c, "getInstance", NAME + IS, "instance", ARETURN);
                through(c, "getValue", NAME + "D", "value", DRETURN);
                AroundPatch.define(c, "HyperHeld", null);
            }
            Held.PART.proved(name);
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), "a creature's attribute is found once for each name; shadow-verified at run time");
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Held.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }

    /** The method's own code gets another name; under this one the class beside it is asked. */
    private static void through(ClassNode c, String name, String desc, String to, int back) {
        MethodNode m = Hooks.method(c, name, desc);
        c.methods.add(AroundPatch.copy(m, "mchyper$" + name));
        m.instructions.clear();
        m.tryCatchBlocks.clear();
        m.localVariables = null;
        m.visibleLocalVariableAnnotations = m.invisibleLocalVariableAnnotations = null;
        AroundPatch.args(m.instructions, m);
        m.instructions.add(new MethodInsnNode(INVOKESTATIC, A + "HyperHeld", to, "(L" + MAP + ";" + desc.substring(1), false));
        m.instructions.add(new InsnNode(back));
    }

    private static void open(ClassNode c) {
        MethodNode m = Hooks.method(c, "getAttributeInstance", NAME + IS);
        m.access = m.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC | ACC_FINAL;
        for (MethodNode o : c.methods) for (AbstractInsnNode i : o.instructions) if (i.getOpcode() == INVOKESPECIAL && ((MethodInsnNode) i).name.equals("getAttributeInstance")) ((MethodInsnNode) i).setOpcode(INVOKEVIRTUAL);
    }

    private static final Set<String> TAKES = new HashSet<String>(Arrays.asList("put", "putAll", "putIfAbsent", "remove", "clear", "compute", "computeIfPresent", "merge", "replace", "replaceAll", "keySet", "entrySet"));

    /** Throws when code of this class, a mod's included, could change what a map of its own holds other than by making what is asked for, or hands the map out. */
    private static void kept(ClassNode c, String field) throws Exception {
        for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions) {
            if (i instanceof MethodInsnNode && ((MethodInsnNode) i).owner.equals("java/util/Map") && TAKES.contains(((MethodInsnNode) i).name)) throw new Exception(m.name + " does " + ((MethodInsnNode) i).name + " to a map");
            if (!(i instanceof FieldInsnNode) || !((FieldInsnNode) i).name.equals(field) || !((FieldInsnNode) i).owner.equals(c.name)) continue;
            AbstractInsnNode next = Sym.real(i.getNext());
            if (c.name.equals(MAP) && i.getOpcode() == PUTFIELD && !m.name.equals("<init>")) throw new Exception(m.name + " replaces its " + field);
            if (i.getOpcode() == GETFIELD && next != null && next.getOpcode() == ARETURN) throw new Exception(m.name + " hands out its " + field);
        }
    }
}
