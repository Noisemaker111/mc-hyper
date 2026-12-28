// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.chunk;

/** The mchyper members are added by patch/CollidePatch, patch/TickPatch and patch/SurfacePatch. */
public class PalettedContainer<T> implements PalettedContainerRO<T> {
    public PalettedContainer<T> recreate() { return null; }
    public int onResize(int bits, T t) { return 0; }
    public T get(int x, int y, int z) { return null; }
    public PalettedContainer(net.minecraft.core.IdMap<T> ids, T all, Strategy s) { }
    public int mchyper$slot, mchyper$tick;
    public net.minecraft.util.BitStorage mchyper$storage() { return null; }
    public Palette<T> mchyper$palette() { return null; }
    public net.minecraft.util.BitStorage mchyper$bits() { return null; }
    public Palette<T> mchyper$list() { return null; }
    public Data<T> data;
    public boolean maybeHas(java.util.function.Predicate<T> p) { return false; }
    public void acquire() {}
    public void release() {}
    public PalettedContainerRO.PackedData<T> mchyper$pack(net.minecraft.core.IdMap<T> ids, Strategy s) { return null; }
    static final class Data<T> {
        public net.minecraft.util.BitStorage storage() { return null; }
        public Palette<T> palette() { return null; }
    }
    public static abstract class Strategy {
        public static final Strategy SECTION_STATES = null, SECTION_BIOMES = null;
        public int size() { return 0; }
        <A> int calculateBitsForSerialization(net.minecraft.core.IdMap<A> ids, int n) { return 0; }
    }
}
