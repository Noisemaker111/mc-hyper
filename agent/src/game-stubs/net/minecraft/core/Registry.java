// Compile-time shape of the game's class; never packed.
package net.minecraft.core;

public interface Registry<T> {
    com.mojang.serialization.Codec<Holder<T>> holderByNameCodec();
    IdMap<Holder<T>> asHolderIdMap();
}
