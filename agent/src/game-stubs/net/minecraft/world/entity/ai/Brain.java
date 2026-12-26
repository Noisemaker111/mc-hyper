// Compile-time shape of the game's class; never packed.
package net.minecraft.world.entity.ai;

import java.util.*;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.ai.behavior.BehaviorControl;
import net.minecraft.world.entity.ai.memory.*;
import net.minecraft.world.entity.schedule.Activity;

/** patch/MindPatch makes the maps visible and adds the fields with a dollar. */
public class Brain<E extends LivingEntity> {
    public Map<MemoryModuleType<?>, Optional<? extends ExpirableValue<?>>> memories;
    public Map<Integer, Map<Activity, Set<BehaviorControl<? super E>>>> availableBehaviorsByPriority;
    public Set<Activity> activeActivities;
    public Object mchyper$mind;
    public int mchyper$open;
    public boolean mchyper$turned, mchyper$built;
    public <U> void eraseMemory(MemoryModuleType<U> t) { }
    public boolean checkMemory(MemoryModuleType<?> t, MemoryStatus s) { return false; }
}
