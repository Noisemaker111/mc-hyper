// Compile-time shape of the game's or Netty's class; never packed.
package net.minecraft.network.codec;

public interface StreamEncoder<O, T> { void encode(O out, T value); }
