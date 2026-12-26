package mchyper;

import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.World;
import org.bukkit.block.Block;
import org.bukkit.block.data.BlockData;

/** What a block was when asked; {@code CraftBlockState} stubs the rest of {@code BlockState}. */
public abstract class StateBase implements org.bukkit.block.BlockState {
    private final BlockBase block;
    private int state;

    protected StateBase(BlockBase block, int state) {
        this.block = block;
        this.state = state;
    }

    public final int getStateId() { return state; }

    /** Where a state that stands nowhere says it is, as item metadata gives it one. */
    private int[] unplaced;

    protected final void unplaced(int x, int y, int z) { unplaced = new int[] {x, y, z}; }

    public Block getBlock() { return block; }
    public int getX() { return block == null ? unplaced[0] : block.getX(); }
    public int getY() { return block == null ? unplaced[1] : block.getY(); }
    public int getZ() { return block == null ? unplaced[2] : block.getZ(); }
    /** A state from item metadata stands nowhere. */
    public World getWorld() { return block == null ? null : block.getWorld(); }
    public Location getLocation() { return block.getLocation(); }
    public Material getType() { return BlockTable.at(state).material; }
    public BlockData getBlockData() { return Blocks.data(state); }
    public void setType(Material type) { state = Blocks.state(type); changed(); }
    public void setBlockData(BlockData data) { state = Blocks.state(data); changed(); }
    /** For what {@code CraftBlockState} keeps beside the state id. */
    protected void changed() { }
    public boolean isPlaced() { return block != null; }
    public boolean update() { return update(false, true); }
    public boolean update(boolean force) { return update(force, true); }

    public boolean update(boolean force, boolean physics) {
        if (!force && block.getType() != getType()) return false;
        block.setBlockData(getBlockData());
        return true;
    }


    public Location getLocation(Location into) {
        if (into == null) return null;
        Location at = getLocation();
        into.setWorld(at.getWorld());
        into.setX(at.getX());
        into.setY(at.getY());
        into.setZ(at.getZ());
        into.setYaw(0);
        into.setPitch(0);
        return into;
    }
    public org.bukkit.Chunk getChunk() { return getBlock().getChunk(); }
}
