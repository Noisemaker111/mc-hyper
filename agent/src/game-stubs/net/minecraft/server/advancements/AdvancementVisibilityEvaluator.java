// Compile-time shape of the game's class; never packed.
package net.minecraft.server.advancements;

import net.minecraft.advancements.AdvancementNode;

public class AdvancementVisibilityEvaluator {
    public interface Output { void accept(AdvancementNode n, boolean seen); }
    public static void evaluateVisibility(AdvancementNode n, java.util.function.Predicate<AdvancementNode> done, Output out) { }
}
