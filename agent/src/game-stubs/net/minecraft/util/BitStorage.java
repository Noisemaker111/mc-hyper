// Compile-time shape of the game's class; never packed.
package net.minecraft.util;

public interface BitStorage { long[] getRaw(); int getBits(); int getSize(); int get(int at); }
