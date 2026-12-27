// Compile-time shape of the game's class; never packed.
package net.minecraft.core.component;

/** patch/StackPatch makes the list visible and adds the mchyper member. */
public interface DataComponentMap {
    class Builder {
        static final class SimpleMap implements DataComponentMap {
            public it.unimi.dsi.fastutil.objects.Reference2ObjectMap<DataComponentType<?>, Object> map;
            public Object mchyper$stack;
        }
    }
}
