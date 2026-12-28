// Compile-time shape of the game's class; never packed.
package net.minecraft.world.entity;

/** The mchyper members are added by patch/SweepPatch, patch/MovePatch, patch/NearPatch and patch/AroundPatch. */
public abstract class Entity {
    public Object mchyper$at;
    public int mchyper$row;
    public Object mchyper$solidIn;
    public Object mchyper$near;
    public Object mchyper$look;
    public int mchyper$seatRow;
    public boolean noCulling;
    public final net.minecraft.world.phys.Vec3 mchyper$collide(net.minecraft.world.phys.Vec3 v) { return null; }
    public net.minecraft.world.level.Level level() { return null; }
    public final net.minecraft.world.phys.AABB getBoundingBox() { return null; }
    public boolean touchingUnloadedChunk() { return false; }
    public float getBbWidth() { return 0; }
    public float getBbHeight() { return 0; }
    public int getMaxFallDistance() { return 0; }
    public double getX() { return 0; }
    public double getY() { return 0; }
    public double getZ() { return 0; }
    public double getEyeY() { return 0; }
    public net.minecraft.core.BlockPos blockPosition() { return null; }
    public float maxUpStep() { return 0; }
    public boolean isAlive() { return false; }
    public boolean onGround() { return false; }
    public net.minecraft.world.phys.Vec3 position() { return null; }
    public net.minecraft.world.level.ChunkPos chunkPosition() { return null; }
    public java.util.List<Entity> getPassengers() { return null; }
}
