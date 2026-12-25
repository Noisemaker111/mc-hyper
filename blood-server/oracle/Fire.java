// Writes ../mc-world/fire_1211.blood: what fire, lava and flowing fluids read of every 1.21.1
// block state (how readily it catches and burns away, what holds a flame, what a flow enters and
// what stands in water), asked of Mojang's own blocks, and the state id of fire at every age with
// every set of burning sides.
//   java -cp <mojang-named 1.21.1 jar>:<server libraries>:<unbundled server jar> Fire.java <out.blood>
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.DoorBlock;
import net.minecraft.world.level.block.FireBlock;
import net.minecraft.world.level.block.LiquidBlock;
import net.minecraft.world.level.block.LiquidBlockContainer;
import net.minecraft.world.level.block.PipeBlock;
import net.minecraft.world.level.block.SignBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.material.Fluids;

public class Fire {
    static String rows(String name, String type, List<String> values, int perLine) {
        var out = new StringBuilder("const " + name + ": [" + type + "; " + values.size() + "] = [\n");
        for (int i = 0; i < values.size(); i += perLine) {
            out.append("    ").append(String.join(", ", values.subList(i, Math.min(values.size(), i + perLine)))).append(",\n");
        }
        return out.append("]\n").toString();
    }

    static List<String> words(long[] bits) {
        return Arrays.stream(bits).mapToObj(w -> "0x" + Long.toHexString(w) + "u64").toList();
    }

    static int odds(Method m, BlockState state) throws Exception {
        return (Integer) m.invoke(Blocks.FIRE, state);
    }

    // FlowingFluid.canHoldFluid for flowing water and lava (the same for both). Signs are asked by
    // class: tags are not loaded here.
    static boolean holdsFlow(BlockState state) {
        Block block = state.getBlock();
        if (block instanceof LiquidBlockContainer c) {
            return c.canPlaceLiquid(null, EmptyBlockGetter.INSTANCE, BlockPos.ZERO, state, Fluids.FLOWING_WATER);
        }
        if (block instanceof DoorBlock || block instanceof SignBlock || block == Blocks.LADDER
                || block == Blocks.SUGAR_CANE || block == Blocks.BUBBLE_COLUMN) return false;
        return block != Blocks.NETHER_PORTAL && block != Blocks.END_PORTAL && block != Blocks.END_GATEWAY
                && block != Blocks.STRUCTURE_VOID && !state.blocksMotion();
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        Method ignite = FireBlock.class.getDeclaredMethod("getIgniteOdds", BlockState.class);
        Method burn = FireBlock.class.getDeclaredMethod("getBurnOdds", BlockState.class);
        ignite.setAccessible(true);
        burn.setAccessible(true);
        var starts = new ArrayList<String>();
        var facts = new ArrayList<String>();
        long last = -1;
        int count = Block.BLOCK_STATE_REGISTRY.size();
        long[] holds = new long[(count + 63) >> 6], stands = new long[(count + 63) >> 6];
        for (int id = 0; id < count; id++) {
            BlockState state = Block.BLOCK_STATE_REGISTRY.byId(id);
            Block block = state.getBlock();
            long value = odds(ignite, state)
                    | (long) odds(burn, state) << 8
                    | (state.ignitedByLava() ? 1L << 16 : 0)
                    | (state.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, Direction.UP) ? 1L << 17 : 0)
                    | (state.blocksMotion() ? 1L << 18 : 0)
                    | (block == Blocks.SOUL_SAND || block == Blocks.SOUL_SOIL ? 1L << 19 : 0)
                    | (block == Blocks.NETHERRACK || block == Blocks.MAGMA_BLOCK ? 1L << 20 : 0)
                    | (block == Blocks.BEDROCK ? 1L << 21 : 0)
                    | (block == Blocks.TNT ? 1L << 22 : 0);
            if (holdsFlow(state)) holds[id >> 6] |= 1L << id;
            if (!(block instanceof LiquidBlock) && state.getFluidState().getType() == Fluids.WATER) stands[id >> 6] |= 1L << id;
            if (value != last) {
                starts.add(id + "u16");
                facts.add(value + "u32");
                last = value;
            }
        }
        var fire = new ArrayList<String>();
        int first = Block.getId(Blocks.FIRE.getStateDefinition().getPossibleStates().get(0));
        for (int age = 0; age < 16; age++) {
            for (int sides = 0; sides < 32; sides++) {
                BlockState s = Blocks.FIRE.defaultBlockState().setValue(FireBlock.AGE, age);
                Direction[] order = {Direction.EAST, Direction.NORTH, Direction.SOUTH, Direction.UP, Direction.WEST};
                for (int bit = 0; bit < 5; bit++) {
                    s = s.setValue(PipeBlock.PROPERTY_BY_DIRECTION.get(order[bit]), (sides >> bit & 1) != 0);
                }
                int id = Block.getId(s);
                if ((id - first) / 32 != age) throw new IllegalStateException("fire states are not 32 per age");
                fire.add(id + "u16");
            }
        }
        String text = "/// @generated by ../oracle/Fire.java from the 1.21.1 bytecode. Do not edit.\n///\n"
                + "/// Runs of block state ids with the same fire facts: catch odds in bits 0..7, burn odds in\n"
                + "/// 8..15, then lava can light it, top is sturdy, blocks motion, soul fire base, burns for\n"
                + "/// ever, burns for ever in the End, and TNT (bits 16..22). Then what flows enter and what\n"
                + "/// stands in water, one bit a state.\n///\n"
                + "/// @derived net/minecraft/world/level/block/FireBlock.bootStrap\n"
                + "namespace mc_world\n\n"
                + "/// @derived net/minecraft/world/level/block/SoulFireBlock\n"
                + "pub const SOUL_FIRE_STATE: u16 = " + Block.getId(Blocks.SOUL_FIRE.defaultBlockState()) + "u16\n"
                + "/// @derived net/minecraft/world/level/block/FireBlock.AGE\n"
                + "pub const FIRE_FIRST_STATE: u16 = " + first + "u16\n\n"
                + "/// Fire by `age * 32 + sides` (bit 0 east, north, south, up, west).\n///\n"
                + "/// @derived net/minecraft/world/level/block/FireBlock.getStateForPlacement\n"
                + "priv " + rows("FIRE_STATES", "u16", fire, 16)
                + "\n/// @derived net/minecraft/world/level/block/Block.BLOCK_STATE_REGISTRY\n"
                + "priv " + rows("FIRE_RUN_START", "u16", starts, 16)
                + "\n/// @derived net/minecraft/world/level/block/FireBlock.setFlammable\n"
                + "priv " + rows("FIRE_RUN_FACTS", "u32", facts, 12)
                + "\n/// One bit a state: flowing water or lava may flow into it.\n///\n"
                + "/// @derived net/minecraft/world/level/material/FlowingFluid.canHoldFluid\n"
                + "priv " + rows("HOLDS_FLOW", "u64", words(holds), 6)
                + "\n/// One bit a state: not water itself, but it stands in a water source.\n///\n"
                + "/// @derived net/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase.getFluidState\n"
                + "priv " + rows("STANDS_IN_WATER", "u64", words(stands), 6);
        Files.writeString(Path.of(args[0]), text);
        System.out.println(count + " states, " + starts.size() + " runs, fire from " + first);
    }
}
