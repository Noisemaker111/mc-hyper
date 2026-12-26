// Before the game asks an entity whether it can be seen: one Blood call a frame has looked at every entity's box (blood-dropin/visible.blood), and one that is
// surely off screen is passed over. Every other entity is judged by the game's own code, mods' hooks included.
package net.minecraft.client.renderer.culling;

import java.util.HashMap;
import mchyper.bridge.Culls;
import net.minecraft.client.renderer.entity.*;
import net.minecraft.world.entity.*;
import net.minecraft.world.level.entity.HyperNear;

public final class HyperCull {
    /**
     * The game widens a box by half a block, and by another half for a head that is a dragon's; the rest is far more than its smaller numbers can be off by.
     * So a box this much wider that is wholly behind a plane is behind it for the game too.
     */
    private static final double GROW = 1.01;
    private static final double[] planes = new double[24];
    /** By entity class and renderer class: whether both leave the question to the game's own code. */
    private static final HashMap<Class<?>, HashMap<Class<?>, Boolean>> plain = new HashMap<>();

    /** This view is one of those where the game is asked about every entity passed over. */
    private static boolean check;

    private HyperCull() {}

    /** Whether the game would surely not draw this entity. */
    public static boolean hidden(EntityRenderDispatcher d, Entity e, Frustum f, double x, double y, double z) {
        if (!Culls.PART.on() || !(e.mchyper$near instanceof HyperNear) || f.getClass() != Frustum.class) return false;
        HyperNear n = (HyperNear) e.mchyper$near;
        if (n.looks(f, f.camX, f.camY, f.camZ)) {
            check = Culls.PART.sample();
            if (!n.look(f, planes(f.matrix), f.camX, f.camY, f.camZ, GROW)) return false;
        }
        if (!n.hides(e)) return false;
        // drawn from anywhere, or for the sake of who holds its lead
        if (e.noCulling || e instanceof Leashable && ((Leashable) e).getLeashData() != null) return false;
        int fit = n.fit(e);
        if (fit == 0) n.fits(e, fit = plain(e, d.getRenderer(e)) ? 1 : 2);
        if (fit == 2) return false;
        if (check) {
            Culls.PART.verified();
            if (d.mchyper$shows(e, f, x, y, z)) {
                Culls.PART.mismatch("the game draws " + e.getClass().getName());
                return false;
            }
        }
        return true;
    }

    private static boolean plain(Entity e, EntityRenderer<?> r) {
        if (r == null) return false;
        return plain.computeIfAbsent(e.getClass(), k -> new HashMap<>()).computeIfAbsent(r.getClass(), k -> {
            try {
                Class<?> box = e.getClass().getMethod("getBoundingBoxForCulling").getDeclaringClass();
                return (box == Entity.class || box == LivingEntity.class)
                    && k.getMethod("shouldRender", Entity.class, Frustum.class, double.class, double.class, double.class).getDeclaringClass() == EntityRenderer.class;
            } catch (NoSuchMethodException | LinkageError t) { return false; }
        });
    }

    /** @derived org/joml/FrustumIntersection.set: the same planes, not brought to length one. */
    private static double[] planes(org.joml.Matrix4f m) {
        double[][] row = { { m.m00(), m.m10(), m.m20(), m.m30() }, { m.m01(), m.m11(), m.m21(), m.m31() }, { m.m02(), m.m12(), m.m22(), m.m32() }, { m.m03(), m.m13(), m.m23(), m.m33() } };
        for (int p = 0; p < 6; p++) {
            double size = 0;
            for (int k = 0; k < 4; k++) {
                double v = row[3][k] + (p % 2 == 0 ? row[p / 2][k] : -row[p / 2][k]);
                planes[p * 4 + k] = v;
                if (k < 3) size += v * v;
            }
            if (size > 1e-12) continue;
            planes[p * 4] = planes[p * 4 + 1] = planes[p * 4 + 2] = 0; // no plane at all hides nothing
            planes[p * 4 + 3] = 1;
        }
        return planes;
    }
}
