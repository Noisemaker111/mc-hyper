// Compile-time shape of the game's class; never packed.
package net.minecraft.world.item.crafting;

public final class Ingredient {
    public interface Value { java.util.Collection<net.minecraft.world.item.ItemStack> getItems(); }
    public native Value[] getValues();
    public native boolean isCustom();
}
