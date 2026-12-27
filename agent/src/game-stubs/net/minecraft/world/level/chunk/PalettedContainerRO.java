// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.chunk;

public interface PalettedContainerRO<T> {
    final class PackedData<T> {
        public PackedData(java.util.List<T> entries, java.util.Optional<java.util.stream.LongStream> storage) {}
        public java.util.List<T> paletteEntries() { return null; }
        public java.util.Optional<java.util.stream.LongStream> storage() { return null; }
    }
}
