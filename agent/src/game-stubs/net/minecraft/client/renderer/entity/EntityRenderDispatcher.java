// Compile-time shape of the game's class; never packed. The mchyper member is added by patch/CullPatch.
package net.minecraft.client.renderer.entity;

public class EntityRenderDispatcher {
    public <T extends net.minecraft.world.entity.Entity> EntityRenderer<? super T> getRenderer(T e) { return null; }
    public <E extends net.minecraft.world.entity.Entity> boolean mchyper$shows(E e, net.minecraft.client.renderer.culling.Frustum f, double x, double y, double z) { return false; }
}
