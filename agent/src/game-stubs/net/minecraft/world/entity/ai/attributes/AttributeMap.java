// Compile-time shape of the game's class; never packed.
package net.minecraft.world.entity.ai.attributes;

import net.minecraft.core.Holder;

/** The mchyper members are added by patch/HeldPatch, which also opens the two fields. */
public class AttributeMap {
    public final java.util.Map<Holder<?>, AttributeInstance> attributes = null;
    public final AttributeSupplier supplier = null;
    public Object mchyper$held;
    public AttributeInstance mchyper$getInstance(Holder<?> h) { return null; }
    public double mchyper$getValue(Holder<?> h) { return 0; }
}
