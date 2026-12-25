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

    public Block getBlock() { return block; }
    public int getX() { return block.getX(); }
    public int getY() { return block.getY(); }
    public int getZ() { return block.getZ(); }
    /** A state from item metadata stands nowhere. */
    public World getWorld() { return block == null ? null : block.getWorld(); }
    public Location getLocation() { return block.getLocation(); }
    public Material getType() { return BlockTable.at(state).material; }
    public BlockData getBlockData() { return Blocks.data(state); }
    public void setType(Material type) { state = Blocks.state(type); }
    public void setBlockData(BlockData data) { state = Blocks.state(data); }
    public boolean isPlaced() { return block != null; }
    public boolean update() { return update(false, true); }
    public boolean update(boolean force) { return update(force, true); }

    public boolean update(boolean force, boolean physics) {
        if (!force && block.getType() != getType()) return false;
        block.setBlockData(getBlockData());
        return true;
    }
}
