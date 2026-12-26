package mchyper;

import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.World;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.block.data.BlockData;

/** One block position; every read asks the server. {@code CraftBlock} stubs the rest of {@code Block}. */
public abstract class BlockBase implements Block {
    private final WorldBase world;
    private final int x;
    private final int y;
    private final int z;

    protected BlockBase(WorldBase world, int x, int y, int z) {
        this.world = world;
        this.x = x;
        this.y = y;
        this.z = z;
    }

    private int state() { return y < world.getMinHeight() || y >= world.getMaxHeight() ? 0 : Bridge.block(world.dim, x, y, z); }

    public int getX() { return x; }
    public int getY() { return y; }
    public int getZ() { return z; }
    public World getWorld() { return world; }
    public Location getLocation() { return new Location(world, x, y, z); }

    public Location getLocation(Location into) {
        if (into != null) {
            into.setWorld(world);
            into.setX(x);
            into.setY(y);
            into.setZ(z);
        }
        return into;
    }

    public Material getType() { return BlockTable.at(state()).material; }
    public BlockData getBlockData() { return Blocks.data(state()); }
    public org.bukkit.block.BlockState getState() { return Blocks.snapshot(this, state()); }
    public org.bukkit.block.BlockState getState(boolean snapshot) { return getState(); }
    public boolean isEmpty() { return getType().isAir(); }
    public boolean isLiquid() {
        Material type = getType();
        return type == Material.WATER || type == Material.LAVA;
    }

    private void set(int state) {
        if (y >= world.getMinHeight() && y < world.getMaxHeight()) Bridge.setBlock(world.dim, x, y, z, state);
    }

    public void setType(Material type) { set(Blocks.state(type)); }
    public void setType(Material type, boolean physics) { setType(type); }
    public void setBlockData(BlockData data) { set(Blocks.state(data)); }
    public void setBlockData(BlockData data, boolean physics) { setBlockData(data); }

    private long light() { return Bridge.ask(Bridge.WORLD, 18, world.dim, x, y, z); }
    public byte getLightFromBlocks() { return (byte) light(); }
    public byte getLightFromSky() { return (byte) (light() >>> 8); }
    public Block getRelative(int dx, int dy, int dz) { return world.getBlockAt(x + dx, y + dy, z + dz); }
    public Block getRelative(BlockFace face) { return getRelative(face.getModX(), face.getModY(), face.getModZ()); }
    public Block getRelative(BlockFace face, int distance) {
        return getRelative(face.getModX() * distance, face.getModY() * distance, face.getModZ() * distance);
    }

    public BlockFace getFace(Block other) {
        for (BlockFace face : BlockFace.values()) {
            if (x + face.getModX() == other.getX() && y + face.getModY() == other.getY() && z + face.getModZ() == other.getZ()) return face;
        }
        return null;
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof BlockBase b && b.world == world && b.x == x && b.y == y && b.z == z;
    }

    @Override
    public int hashCode() { return (y * 31 + z) * 31 + x ^ world.getUID().hashCode(); }

    @Override
    public boolean breakNaturally() { return breakWith(-1); }

    public boolean breakNaturally(org.bukkit.inventory.ItemStack tool) {
        if (tool == null) return breakWith(-1);
        return breakWith(net.minecraft.core.registries.BuiltInRegistries.ITEM.getId(
                org.bukkit.craftbukkit.inventory.CraftItemStack.asNMSCopy(tool).getItem()));
    }

    private boolean breakWith(int tool) {
        return Bridge.ask(Bridge.ITEM, world.dim | (tool + 1) << 8, 13, x, y, z) != 0;
    }

    public org.bukkit.Chunk getChunk() { return world.getChunkAt(x >> 4, z >> 4, false); }

    public String toString() { return "CraftBlock{pos=BlockPos{x=" + x + ", y=" + y + ", z=" + z + "},type=" + getType() + '}'; }
}
