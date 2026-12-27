// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.block.state;

import net.minecraft.world.level.block.state.properties.Property;

public abstract class StateHolder<O, S> {
    public <T extends Comparable<T>> boolean hasProperty(Property<T> p) { return false; }
    public <T extends Comparable<T>> T getValue(Property<T> p) { return null; }
    public <T extends Comparable<T>, V extends T> S setValue(Property<T> p, V v) { return null; }
}
