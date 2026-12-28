// Writes ../../blood-rules/shapes_1211.blood: what every 1.21.1 block state means to the blocks beside
// it, answered by calling Mojang's own connection methods on the real bytecode.
//   java -cp <mojang-named 1.21.1 jar>:<server libraries>:<server-1.21.1.jar> Connections.java <server-1.21.1.jar> <out.blood>
// The server jar supplies the language file and the data/minecraft/tags/block files.
import com.google.gson.JsonElement;
import com.google.gson.JsonParser;
import java.io.InputStreamReader;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;
import java.util.zip.ZipFile;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.Bootstrap;
import net.minecraft.tags.TagKey;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.shapes.VoxelShape;

public class Connections {
    static final Direction[] SIDES = { Direction.NORTH, Direction.SOUTH, Direction.WEST, Direction.EAST };
    static final Map<String, Set<String>> TAGS = new HashMap<>();
    static final Map<String, List<String>> RAW = new HashMap<>();

    static Set<String> tag(String name) {
        Set<String> done = TAGS.get(name);
        if (done != null) return done;
        Set<String> out = new TreeSet<>();
        TAGS.put(name, out);
        List<String> values = RAW.get(name);
        if (values == null) throw new IllegalStateException("no block tag " + name);
        for (String v : values) {
            if (v.startsWith("#")) out.addAll(tag(v.substring(1))); else out.add(v);
        }
        return out;
    }

    static void bindTags(String jar) throws Exception {
        String prefix = "data/minecraft/tags/block/";
        try (ZipFile zip = new ZipFile(jar)) {
            for (var entry : Collections.list(zip.entries())) {
                String path = entry.getName();
                if (!path.startsWith(prefix) || !path.endsWith(".json")) continue;
                var json = JsonParser.parseReader(new InputStreamReader(zip.getInputStream(entry))).getAsJsonObject();
                List<String> values = new ArrayList<>();
                for (JsonElement e : json.getAsJsonArray("values")) {
                    values.add(e.isJsonObject() ? e.getAsJsonObject().get("id").getAsString() : e.getAsString());
                }
                RAW.put("minecraft:" + path.substring(prefix.length(), path.length() - 5), values);
            }
        }
        if (RAW.isEmpty()) throw new IllegalStateException(jar + " holds no block tags");
        Map<TagKey<Block>, List<Holder<Block>>> bound = new HashMap<>();
        for (String name : RAW.keySet()) {
            List<Holder<Block>> holders = new ArrayList<>();
            for (String id : tag(name)) {
                Block block = BuiltInRegistries.BLOCK.get(ResourceLocation.parse(id));
                holders.add(block.builtInRegistryHolder());
            }
            bound.put(TagKey.create(Registries.BLOCK, ResourceLocation.parse(name)), holders);
        }
        BuiltInRegistries.BLOCK.bindTags(bound);
        Block.BLOCK_STATE_REGISTRY.forEach(BlockState::initCache);
    }

    static Method method(Class<?> owner, String name, Class<?>... args) throws Exception {
        Method m = owner.getDeclaredMethod(name, args);
        m.setAccessible(true);
        return m;
    }

    static Object field(Class<?> owner, String name) throws Exception {
        Field f = owner.getDeclaredField(name);
        f.setAccessible(true);
        return f.get(null);
    }

    static int kind(BlockState s) {
        Block b = s.getBlock();
        if (b instanceof FenceBlock) return s.is(net.minecraft.tags.BlockTags.WOODEN_FENCES) ? 1 : 2;
        if (b instanceof IronBarsBlock) return 3;
        if (b instanceof WallBlock) return 4;
        if (b instanceof StairBlock) return 5;
        if (b instanceof RedStoneWireBlock) return 6;
        if (b instanceof ChestBlock) return 7;
        if (b instanceof DoorBlock) return 8;
        if (b instanceof FenceGateBlock) return 9;
        if (b instanceof DoublePlantBlock) return 10;
        if (b instanceof BedBlock) return 11;
        if (b == Blocks.FLOWER_POT) return 12;
        return 0;
    }

    static void array(StringBuilder out, String name, String type, List<String> values) {
        out.append("/// @derived net/minecraft/world/level/block/Block.BLOCK_STATE_REGISTRY\n");
        out.append("const ").append(name).append(": [").append(type).append("; ").append(values.size()).append("] = [\n");
        for (int i = 0; i < values.size(); i += 16) {
            out.append("    ").append(String.join(", ", values.subList(i, Math.min(i + 16, values.size())))).append(",\n");
        }
        out.append("]\n\n");
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        bindTags(args[0]);
        var level = EmptyBlockGetter.INSTANCE;
        var at = BlockPos.ZERO;
        FenceBlock oak = (FenceBlock) Blocks.OAK_FENCE;
        FenceBlock nether = (FenceBlock) Blocks.NETHER_BRICK_FENCE;
        IronBarsBlock bars = (IronBarsBlock) Blocks.IRON_BARS;
        Block wall = Blocks.COBBLESTONE_WALL;
        Method wallConnects = method(WallBlock.class, "connectsTo", BlockState.class, boolean.class, Direction.class);
        Method covered = method(WallBlock.class, "isCovered", VoxelShape.class, VoxelShape.class);
        Method wireConnects = method(RedStoneWireBlock.class, "shouldConnectTo", BlockState.class, Direction.class);
        Method wireStands = method(RedStoneWireBlock.class, "canSurviveOn", net.minecraft.world.level.BlockGetter.class, BlockPos.class, BlockState.class);
        VoxelShape[] tests = new VoxelShape[5];
        String[] names = { "POST_TEST", "NORTH_TEST", "SOUTH_TEST", "WEST_TEST", "EAST_TEST" };
        for (int i = 0; i < 5; i++) tests[i] = (VoxelShape) field(WallBlock.class, names[i]);

        int states = Block.BLOCK_STATE_REGISTRY.size();
        long[] facts = new long[states];
        for (int id = 0; id < states; id++) {
            BlockState s = Block.BLOCK_STATE_REGISTRY.byId(id);
            long f = 0;
            for (Direction d : Direction.values()) if (s.isFaceSturdy(level, at, d)) f |= 1L << d.ordinal();
            for (int i = 0; i < 4; i++) {
                Direction toward = SIDES[i];
                Direction back = toward.getOpposite();
                boolean sturdy = s.isFaceSturdy(level, at, back);
                if (oak.connectsTo(s, sturdy, back)) f |= 1L << (6 + i);
                if (nether.connectsTo(s, sturdy, back)) f |= 1L << (10 + i);
                if (bars.attachsTo(s, sturdy)) f |= 1L << (14 + i);
                if ((boolean) wallConnects.invoke(wall, s, sturdy, back)) f |= 1L << (18 + i);
                if ((boolean) wireConnects.invoke(null, s, toward)) f |= 1L << (22 + i);
            }
            if (s.isRedstoneConductor(level, at)) f |= 1L << 26;
            if ((boolean) wireStands.invoke(Blocks.REDSTONE_WIRE, level, at, s)) f |= 1L << 27;
            VoxelShape under = s.getCollisionShape(level, at).getFaceShape(Direction.DOWN);
            for (int i = 0; i < 5; i++) if ((boolean) covered.invoke(null, under, tests[i])) f |= 1L << (28 + i);
            if (s.isCollisionShapeFullBlock(level, at)) f |= 1L << 33;
            if (s.is(net.minecraft.tags.BlockTags.WALLS)) f |= 1L << 34;
            if (s.is(net.minecraft.tags.BlockTags.WALL_POST_OVERRIDE)) f |= 1L << 35;
            if (s.getBlock() instanceof TrapDoorBlock) f |= 1L << 36;
            if ((boolean) wireConnects.invoke(null, s, null)) f |= 1L << 37;
            f |= (long) kind(s) << 38;
            Block block = s.getBlock();
            if (block instanceof FenceGateBlock
                || block instanceof DoorBlock door && door.type().canOpenByHand()
                || block instanceof TrapDoorBlock && block != Blocks.IRON_TRAPDOOR) f |= 1L << 42;
            facts[id] = f;
        }

        List<String> starts = new ArrayList<>();
        List<String> words = new ArrayList<>();
        for (int i = 0; i < states; i++) {
            if (i > 0 && facts[i - 1] == facts[i]) continue;
            starts.add(i + "u16");
            words.add(facts[i] + "u64");
        }
        StringBuilder out = new StringBuilder();
        out.append("/// GENERATED by ../blood-server/oracle/Connections.java from the 1.21.1 bytecode. Do not edit.\n///\n");
        out.append("/// Runs of block state ids that share a fact word; the bits are named in `connections.blood`.\n///\n");
        out.append("/// @derived net/minecraft/world/level/block/state/BlockBehaviour.updateShape\nnamespace mc_rules\n\n");
        array(out, "SHAPE_RUN_START", "u16", starts);
        array(out, "SHAPE_RUN_FACTS", "u64", words);
        out.append("/// @derived net/minecraft/world/level/block/Block.BLOCK_STATE_REGISTRY\n");
        out.append("pub fn shape_facts_1211(state: u16) -> u64 {\n");
        out.append("    let lo: u64 = 0u64\n    let hi: u64 = ").append(starts.size()).append("u64\n");
        out.append("    while lo + 1u64 < hi {\n        let mid: u64 = (lo + hi) / 2u64\n");
        out.append("        if SHAPE_RUN_START[mid] <= state { lo = mid } else { hi = mid }\n    }\n");
        out.append("    SHAPE_RUN_FACTS[lo]\n}\n");
        Files.writeString(Path.of(args[1]), out.toString());
        System.out.println(states + " states, " + starts.size() + " runs");
    }
}
