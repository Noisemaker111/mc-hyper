package mchyper;

import org.bukkit.Material;
import org.bukkit.block.data.BlockData;

/** A block state by its 1.21.1 id; {@code CraftBlockData} stubs the material-specific parts. */
public abstract class DataBase implements BlockData {
    final int state;

    protected DataBase(int state) { this.state = state; }

    /** The 1.21.1 block state id. */
    public final int getStateId() { return state; }

    public Material getMaterial() { return BlockTable.at(state).material; }
    public String getAsString() { return BlockTable.text(state); }
    public String getAsString(boolean hideUnspecified) { return BlockTable.text(state); }
    public boolean matches(BlockData other) { return other instanceof DataBase d && d.state == state; }
    public BlockData clone() { return Blocks.data(state); }

    @Override
    public boolean equals(Object other) { return other instanceof DataBase d && d.state == state; }

    @Override
    public int hashCode() { return state; }

    @Override
    public String toString() { return "CraftBlockData{" + getAsString() + '}'; }
}
