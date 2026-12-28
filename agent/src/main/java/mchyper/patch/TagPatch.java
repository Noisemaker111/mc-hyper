// Family "game-objects.tag-check": "is this block, item, fluid or creature in that tag?" (Holder.Reference.is) is answered from two bits a tag kept beside the tags
// themselves (src/game/.../HyperTags). The game hashes a record and compares it with another for every question, whoever asks: leaves, fire, fluids, creatures, mods.
// No Blood: the whole answer is one look in memory Java already holds.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Tags;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class TagPatch extends FamilyPatch implements Opcodes {
    private static final String CORE = "net/minecraft/core/", REFERENCE = CORE + "Holder$Reference", TAG = "net/minecraft/tags/TagKey", ASK = "(L" + TAG + ";)Z";

    static { Tags.PART.needed = 2; }

    @Override public String id() { return Tags.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return name.equals(REFERENCE) || name.equals(TAG); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            ClassNode c = Hooks.node(in);
            if (name.equals(TAG)) { // which tag it is, as a number, given out when it is first asked about
                for (String[] p : new String[][] { { "hashCode", "()I", "17589074692d9be7" }, { "equals", "(Ljava/lang/Object;)Z", "4e91c04604147664" } })
                    if (!p[2].equals(ShapeHash.ofMethod(in, p[0], p[1]))) throw new Exception(p[0] + " is not the code it was written for");
                c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, "mchyper$number", "I", null, null));
            } else {
                for (String[] p : new String[][] { { "is", ASK, "618e7d2b6270ea9e" }, { "bindTags", "(Ljava/util/Collection;)V", "a9a76a188ec78323" } })
                    if (!p[2].equals(ShapeHash.ofMethod(in, p[0], p[1]))) throw new Exception(p[0] + " is not the code it was written for");
                for (FieldNode f : c.fields) if (f.name.equals("tags")) f.access = f.access & ~ACC_PRIVATE | ACC_PUBLIC;
                c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, "mchyper$known", "Ljava/lang/Object;", null, null));
                MethodNode m = Hooks.method(c, "is", ASK);
                InsnList l = new InsnList();
                AroundPatch.args(l, m);
                l.add(new MethodInsnNode(INVOKESTATIC, CORE + "HyperTags", "is", "(L" + REFERENCE + ";L" + TAG + ";)Z", false));
                l.add(new InsnNode(IRETURN));
                m.instructions = l;
                m.tryCatchBlocks.clear();
                m.localVariables = null;
                AroundPatch.define(c, "HyperTags", null);
            }
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            Tags.PART.proved(name);
            return new ZipSwap.Result(w.toByteArray(), "a tag asked about before is answered from memory; shadow-verified at run time");
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Tags.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }
}
