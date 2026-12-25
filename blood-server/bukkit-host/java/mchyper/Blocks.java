package mchyper;

import java.util.function.BiFunction;
import org.bukkit.Material;
import org.bukkit.block.data.BlockData;

/** Makes the generated block classes, which the hand-written bases cannot name. */
public final class Blocks {
    static BiFunction<Integer, int[], org.bukkit.block.Block> blocks;
    static java.util.function.IntFunction<BlockData> data;
    static BiFunction<WorldBase, int[], org.bukkit.Chunk> chunks;
    static BiFunction<BlockBase, Integer, org.bukkit.block.BlockState> snapshots;

    static org.bukkit.block.Block at(WorldBase world, int x, int y, int z) {
        return blocks.apply(world.dim, new int[] {x, y, z});
    }

    public static BlockData data(int state) { return data.apply(state); }

    static org.bukkit.block.BlockState snapshot(BlockBase block, int state) { return snapshots.apply(block, state); }

    static int state(BlockData of) {
        if (of instanceof DataBase ours) return ours.state;
        throw new IllegalArgumentException("block data MC Hyper did not make: " + of);
    }

    static int state(Material type) {
        BlockTable.Entry entry = BlockTable.of(type);
        return entry.first + entry.fallback;
    }
}
