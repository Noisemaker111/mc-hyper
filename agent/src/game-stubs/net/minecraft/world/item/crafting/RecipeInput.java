// Compile-time shape of the game's class; never packed.
package net.minecraft.world.item.crafting;

public interface RecipeInput {
    int size();
    net.minecraft.world.item.ItemStack getItem(int slot);
}
