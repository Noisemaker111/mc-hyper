// Compile-time shape of the game's or Netty's class; never packed.
package net.minecraft.network.protocol;

public interface Packet<T> { boolean isTerminal(); }
