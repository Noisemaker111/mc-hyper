// Compile-time shape of the game's class; never packed.
package net.minecraft.core;

public enum Direction {
    DOWN, UP, NORTH, SOUTH, WEST, EAST;
    public Axis getAxis() { return null; }
    public Direction getOpposite() { return null; }
    public int getStepX() { return 0; }
    public int getStepY() { return 0; }
    public int getStepZ() { return 0; }
    public enum Axis { X, Y, Z }
}
