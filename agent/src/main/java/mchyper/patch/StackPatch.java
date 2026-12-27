// Family "game-objects.stack-size": how high an item stacks is kept beside the item's components (src/game/.../HyperStacks). Every slot a hopper, chest, pipe or player passes asks it.
// No Blood: the whole answer is one look in memory Java already holds.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Stacks;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class StackPatch extends FamilyPatch implements Opcodes {
    private static final String C = "net/minecraft/core/component/", MAP = C + "DataComponentMap$Builder$SimpleMap", ASK = "(L" + C + "DataComponentType;)Ljava/lang/Object;";

    static { Stacks.PART.needed = 1; }

    @Override public String id() { return Stacks.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return name.equals(MAP); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            for (String[] p : new String[][] { { "get", ASK, "200706d702cb4467" }, { "<init>", "(Lit/unimi/dsi/fastutil/objects/Reference2ObjectMap;)V", "fca3c5787d283528" } })
                if (!p[2].equals(ShapeHash.ofMethod(in, p[0], p[1]))) throw new Exception(p[0] + " is not the code it was written for");
            ClassNode c = Hooks.node(in);
            for (FieldNode f : c.fields) f.access = f.access & ~ACC_PRIVATE | ACC_PUBLIC;
            c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, "mchyper$stack", "Ljava/lang/Object;", null, null));
            MethodNode m = Hooks.method(c, "get", ASK);
            m.instructions.clear();
            AroundPatch.args(m.instructions, m);
            m.instructions.add(new MethodInsnNode(INVOKESTATIC, C + "HyperStacks", "get", "(L" + MAP + ";" + ASK.substring(1), false));
            m.instructions.add(new InsnNode(ARETURN));
            m.localVariables = null;
            AroundPatch.define(c, "HyperStacks", null);
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            Stacks.PART.proved(name);
            return new ZipSwap.Result(w.toByteArray(), "how high an item stacks is answered from memory; shadow-verified at run time");
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Stacks.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }
}
