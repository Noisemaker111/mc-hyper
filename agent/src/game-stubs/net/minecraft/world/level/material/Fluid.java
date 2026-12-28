// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.material;

public abstract class Fluid { public boolean isSame(Fluid f) { return false; }
    public boolean is(net.minecraft.tags.TagKey<Fluid> t) { return false; }
    public final FluidState defaultFluidState() { return null; }
}
