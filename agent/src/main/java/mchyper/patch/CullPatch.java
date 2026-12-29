// Family "client-frame.entity-visibility": an entity that is surely off screen is passed over without waking it: one Blood call a frame looks at every
// entity's box (src/game/.../HyperCull, blood-dropin/visible.blood). The boxes are those the nearby search keeps (patch/NearPatch).
package mchyper.patch;

import java.util.*;
import mchyper.bridge.*;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class CullPatch extends FamilyPatch implements Opcodes {
    private static final String R = "net/minecraft/client/renderer/", W = "net/minecraft/world/entity/", DISPATCH = R + "entity/EntityRenderDispatcher", RENDERER = R + "entity/EntityRenderer", FRUSTUM = R + "culling/Frustum",
        BOX = "Lnet/minecraft/world/phys/AABB;", ASK = "(L" + W + "Entity;L" + FRUSTUM + ";DDD)Z", M = "Lorg/joml/Matrix4f;";

    /** Class to the methods that must be the game's own: "name descriptor hash|hash", ";;" between them. A second hash is NeoForge's. */
    private static final Map<String, String> SHAPES = new HashMap<String, String>();
    static {
        SHAPES.put(DISPATCH, "shouldRender " + ASK + " e453b94db0c2c5a2");
        SHAPES.put(RENDERER, "shouldRender " + ASK + " 11f39695f7438d33");
        SHAPES.put(FRUSTUM, "isVisible (" + BOX + ")Z f98d361900dd0389|3ba0977d63ce9638;;cubeInFrustum (DDDDDD)Z fe9a837f2715d644;;calculateFrustum (" + M + M + ")V 0784e584104e65de;;prepare (DDD)V 96075e18639b0799");
        SHAPES.put(W + "Entity", "getBoundingBoxForCulling ()" + BOX + " 7ee3a0fe6bd328bc");
        SHAPES.put(W + "LivingEntity", "getBoundingBoxForCulling ()" + BOX + " f8ac6ef28ebad218|53b588ea0a5fb26b");
        Culls.PART.needed = SHAPES.size();
    }

    @Override public String id() { return Culls.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            for (String one : SHAPES.get(name).split(";;")) {
                String[] p = one.split(" ");
                if (name.startsWith(W) && mchyper.map.ShapeHash.ofMethod(in, p[0], p[1]) == null) return null; // a server's build: nothing is drawn
                String why = Hooks.verified(loader, in, name, p[0], p[1], Arrays.asList(p[2].split("\\|")));
                if (!why.isEmpty()) throw new Exception(why);
            }
            Culls.PART.proved(name);
            if (!name.equals(DISPATCH) && !name.equals(FRUSTUM)) return new ZipSwap.Result(in, "shape proved unchanged");
            ClassNode c = Hooks.node(in);
            if (name.equals(FRUSTUM)) {
                for (FieldNode f : c.fields) if (Arrays.asList("matrix", "camX", "camY", "camZ").contains(f.name)) f.access = f.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC;
                AroundPatch.define(c, "HyperCull", null);
            } else {
                MethodNode m = Hooks.method(c, "shouldRender", ASK);
                c.methods.add(AroundPatch.copy(m, "mchyper$shows"));
                InsnList l = new InsnList();
                LabelNode go = new LabelNode();
                AroundPatch.args(l, m);
                l.add(new MethodInsnNode(INVOKESTATIC, R + "culling/HyperCull", "hidden", "(L" + DISPATCH + ";" + ASK.substring(1), false));
                l.add(new JumpInsnNode(IFEQ, go));
                l.add(new InsnNode(ICONST_0));
                l.add(new InsnNode(IRETURN));
                AroundPatch.first(m, l, go);
            }
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), name.equals(FRUSTUM) ? "its planes can be read" : "entities surely off screen are found by one Blood call a frame; shadow-verified at run time");
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Culls.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }
}
