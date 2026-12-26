// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level;

import net.minecraft.world.entity.MobCategory;

/** patch/TickPatch makes the private members visible. */
public class LocalMobCapCalculator {
    public final java.util.Map<net.minecraft.server.level.ServerPlayer, MobCounts> playerMobCounts = null;
    public LocalMobCapCalculator(net.minecraft.server.level.ChunkMap m) { }
    public static class MobCounts { public final it.unimi.dsi.fastutil.objects.Object2IntMap<MobCategory> counts = null; }
}
