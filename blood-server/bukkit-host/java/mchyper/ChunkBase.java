package mchyper;

import org.bukkit.Chunk;
import org.bukkit.World;
import org.bukkit.block.Block;

/** A chunk column by position; {@code CraftChunk} stubs the rest of {@code Chunk}. */
public abstract class ChunkBase implements Chunk {
    private final WorldBase world;
    private final int x;
    private final int z;

    protected ChunkBase(WorldBase world, int x, int z) {
        this.world = world;
        this.x = x;
        this.z = z;
    }

    public int getX() { return x; }
    public int getZ() { return z; }
    public World getWorld() { return world; }
    /** Whether the chunk has been generated, in memory or in the world's region files. */
    public org.bukkit.entity.Entity[] getEntities() {
        return world.getEntities().stream().filter(e -> {
            org.bukkit.Location at = e.getLocation();
            return at.getBlockX() >> 4 == x && at.getBlockZ() >> 4 == z;
        }).toArray(org.bukkit.entity.Entity[]::new);
    }

    public boolean isGenerated() { return world.isChunkGenerated(x, z); }
    public boolean load(boolean generate) { return Bridge.chunk(world.dim, x, z, generate); }
    public boolean load() { return load(true); }
    public Block getBlock(int bx, int y, int bz) { return world.getBlockAt((x << 4) + bx, y, (z << 4) + bz); }

    public boolean equals(Object other) { return other instanceof ChunkBase c && c.world == world && c.x == x && c.z == z; }
    public int hashCode() { return 31 * x + z; }
    public String toString() { return "CraftChunk{x=" + x + ",z=" + z + '}'; }


    public boolean isLoaded() { return getWorld().isChunkLoaded(getX(), getZ()); }
}
