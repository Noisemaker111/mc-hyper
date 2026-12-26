package mchyper;

import net.minecraft.core.BlockPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.block.state.BlockState;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.block.data.CraftBlockData;

/**
 * A world as Minecraft's own code asks about one: {@code CraftWorld.getHandle()}. It answers for its blocks and
 * registries from the server. It is made without {@code ServerLevel}'s constructor, which starts a whole
 * Minecraft server, so whatever else is asked of it fails at that call.
 */
public final class HostLevel extends ServerLevel {
    private CraftWorld world;

    private HostLevel() { super(null, null, null, null, null, null, null, false, 0L, null, false, null, null, null, null); }

    private static final java.util.Map<CraftWorld, HostLevel> levels = new java.util.HashMap<>();

    public static ServerLevel of(CraftWorld world) {
        return levels.computeIfAbsent(world, w -> {
            try {
                var field = Class.forName("sun.misc.Unsafe").getDeclaredField("theUnsafe");
                field.setAccessible(true);
                HostLevel level = (HostLevel) ((sun.misc.Unsafe) field.get(null)).allocateInstance(HostLevel.class);
                level.world = w;
                return level;
            } catch (ReflectiveOperationException e) {
                throw new IllegalStateException(e);
            }
        });
    }

    @Override public BlockState getBlockState(BlockPos at) {
        return ((CraftBlockData) world.getBlockAt(at.getX(), at.getY(), at.getZ()).getBlockData()).getState();
    }
    @Override public CraftWorld getWorld() { return world; }
    @Override public RegistryAccess registryAccess() { return org.bukkit.craftbukkit.CraftRegistry.getMinecraftRegistry(); }
}
