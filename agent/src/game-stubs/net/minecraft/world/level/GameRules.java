// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level;

public class GameRules {
    public static final Key<BooleanValue> RULE_DOMOBSPAWNING = null, RULE_WATER_SOURCE_CONVERSION = null;
    public static final Key<IntegerValue> RULE_RANDOMTICKING = null;
    public boolean getBoolean(Key<BooleanValue> k) { return false; }
    public int getInt(Key<IntegerValue> k) { return 0; }
    public static final class Key<T> { }
    public static class BooleanValue { }
    public static class IntegerValue { }
}
