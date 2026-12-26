// Compile-time shape of the game's class; never packed.
package net.minecraft.world.item.crafting;

public interface Recipe<T extends RecipeInput> {
    boolean matches(T input, net.minecraft.world.level.Level level);
    net.minecraft.core.NonNullList<Ingredient> getIngredients();
}
