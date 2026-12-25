package mchyper;

import java.io.File;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import net.kyori.adventure.text.Component;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.World;
import org.bukkit.block.Block;
import org.bukkit.block.data.BlockData;
import org.bukkit.entity.Player;

/** One dimension of the served world; {@code CraftWorld} stubs the rest of {@code World}. */
public abstract class WorldBase implements World {
    org.bukkit.WorldBorder border;

    public org.bukkit.WorldBorder getWorldBorder() { return border; }

    final int dim;
    private final String name;
    private final long seed;
    private final File folder;

    protected WorldBase(int dim, String name, long seed, File folder) {
        this.dim = dim;
        this.name = name;
        this.seed = seed;
        this.folder = folder;
    }

    public String getName() { return name; }
    public UUID getUID() { return UUID.nameUUIDFromBytes(("mchyper:" + name).getBytes(java.nio.charset.StandardCharsets.UTF_8)); }
    public NamespacedKey getKey() { return NamespacedKey.minecraft(dim == 0 ? "overworld" : dim == 1 ? "the_nether" : "the_end"); }
    public Environment getEnvironment() { return dim == 0 ? Environment.NORMAL : dim == 1 ? Environment.NETHER : Environment.THE_END; }
    public int getMinHeight() { return dim == 0 ? -64 : 0; }
    public int getMaxHeight() { return dim == 0 ? 320 : 256; }
    public int getLogicalHeight() { return dim == 0 ? 384 : dim == 1 ? 128 : 256; }
    public int getSeaLevel() { return dim == 0 ? 63 : dim == 1 ? 32 : 0; }
    public long getSeed() { return seed; }
    public File getWorldFolder() { return folder; }

    public List<Player> getPlayers() {
        ArrayList<Player> here = new ArrayList<>();
        for (Player p : org.bukkit.Bukkit.getServer().getOnlinePlayers()) {
            if (p.getWorld() == this) here.add(p);
        }
        return here;
    }

    public void sendMessage(Component message) {
        for (Player p : getPlayers()) p.sendMessage(message);
    }

    public Block getBlockAt(int x, int y, int z) { return Blocks.at(this, x, y, z); }
    public Block getBlockAt(Location at) { return getBlockAt(at.getBlockX(), at.getBlockY(), at.getBlockZ()); }
    public Material getType(int x, int y, int z) { return getBlockAt(x, y, z).getType(); }
    public Material getType(Location at) { return getBlockAt(at).getType(); }
    public BlockData getBlockData(int x, int y, int z) { return getBlockAt(x, y, z).getBlockData(); }
    public BlockData getBlockData(Location at) { return getBlockAt(at).getBlockData(); }
    public void setType(int x, int y, int z, Material type) { getBlockAt(x, y, z).setType(type); }
    public void setType(Location at, Material type) { getBlockAt(at).setType(type); }
    public void setBlockData(int x, int y, int z, BlockData data) { getBlockAt(x, y, z).setBlockData(data); }
    public void setBlockData(Location at, BlockData data) { getBlockAt(at).setBlockData(data); }

    /** The highest block that is not air, as CraftWorld's heightmap answers. */
    public int getHighestBlockYAt(int x, int z) { return (int) Bridge.ask(Bridge.HIGHEST, dim, x, 0, z, 0); }
    public int getHighestBlockYAt(Location at) { return getHighestBlockYAt(at.getBlockX(), at.getBlockZ()); }
    public Block getHighestBlockAt(int x, int z) { return getBlockAt(x, getHighestBlockYAt(x, z), z); }
    public Block getHighestBlockAt(Location at) { return getHighestBlockAt(at.getBlockX(), at.getBlockZ()); }

    public boolean isChunkGenerated(int x, int z) { return Bridge.chunk(dim, x, z, false); }
    public org.bukkit.Chunk getChunkAt(int x, int z) { return getChunkAt(x, z, true); }
    public org.bukkit.Chunk getChunkAt(Location at) { return getChunkAt(at.getBlockX() >> 4, at.getBlockZ() >> 4); }
    public org.bukkit.Chunk getChunkAt(Block block) { return getChunkAt(block.getX() >> 4, block.getZ() >> 4); }

    public org.bukkit.Chunk getChunkAt(int x, int z, boolean generate) {
        if (generate) Bridge.chunk(dim, x, z, true);
        return Blocks.chunks.apply(this, new int[] {x, z});
    }

    /** Done when asked: the server generates the chunk before the plugin's call returns. */
    public java.util.concurrent.CompletableFuture<org.bukkit.Chunk> getChunkAtAsync(int x, int z, boolean generate, boolean urgent) {
        return java.util.concurrent.CompletableFuture.completedFuture(
                !generate && !isChunkGenerated(x, z) ? null : getChunkAt(x, z, generate));
    }

    public Location getSpawnLocation() {
        return new Location(this, Double.longBitsToDouble(Bridge.ask(Bridge.SPAWN, 0, 0, 0, 0, 0)),
                Double.longBitsToDouble(Bridge.ask(Bridge.SPAWN, 1, 0, 0, 0, 0)),
                Double.longBitsToDouble(Bridge.ask(Bridge.SPAWN, 2, 0, 0, 0, 0)));
    }

    public String toString() { return "CraftWorld{name=" + name + '}'; }
}
