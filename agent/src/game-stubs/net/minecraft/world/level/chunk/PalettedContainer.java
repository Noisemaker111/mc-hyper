// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.chunk;

/** The mchyper members are added by patch/CollidePatch and patch/TickPatch. */
public class PalettedContainer<T> {
    public int mchyper$slot, mchyper$tick;
    public net.minecraft.util.BitStorage mchyper$storage() { return null; }
    public Palette<T> mchyper$palette() { return null; }
}
