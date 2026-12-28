// Writes ../../blood-rules/support_1211.blood: what every 1.21.1 block state needs beside it to stay, asked
// of Mojang's own `canSurvive` on the real bytecode, one neighbour at a time.
//   java -cp <mojang-named 1.21.1 jar>:<server libraries>:<unbundled server jar> Support.java <unbundled server jar> <out.blood> <use-states.json>
// `use-states.json` lists, for use.cjs, the states of every block that reacts to a bare right-click.
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.LevelAccessor;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;

public class Support {
    static final BlockPos AT = new BlockPos(0, 64, 0);
    static BlockState AIR;
    /** What stands on each side of the cell under test. */
    static final BlockState[] around = new BlockState[6];

    static final LevelAccessor LEVEL = (LevelAccessor) Proxy.newProxyInstance(Support.class.getClassLoader(),
        new Class<?>[] { LevelAccessor.class }, new InvocationHandler() {
            public Object invoke(Object proxy, Method method, Object[] args) throws Throwable {
                switch (method.getName()) {
                    case "getBlockState": return at((BlockPos) args[0]);
                    case "getFluidState": return at((BlockPos) args[0]).getFluidState();
                    case "getRawBrightness", "getMaxLocalRawBrightness", "getBrightness": return 8;
                    case "canSeeSky": return false;
                    case "getBlockEntity": return null;
                    case "getHeight": if (args == null) return 384; break;
                    case "getMinBuildHeight": return -64;
                    case "scheduleTick": return null;
                    case "isClientSide": return false;
                    case "registryAccess": return RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
                    case "getRandom": return net.minecraft.util.RandomSource.create(0L);
                    default:
                }
                if (method.isDefault()) return InvocationHandler.invokeDefault(proxy, method, args);
                throw new UnsupportedOperationException(method.getName());
            }
        });

    static BlockState at(BlockPos pos) {
        for (Direction d : Direction.values()) if (pos.equals(AT.relative(d))) return around[d.ordinal()];
        return AIR;
    }

    static boolean survives(BlockState s) {
        return s.canSurvive(LEVEL, AT);
    }

    /** Rules that read further than the six cells beside them; `support_reach.blood` holds those. */
    static boolean beyondOneCell(Block b) {
        return b instanceof SugarCaneBlock || b instanceof ChorusPlantBlock || b instanceof ChorusFlowerBlock
            || b instanceof PointedDripstoneBlock || b instanceof ScaffoldingBlock;
    }

    static void fill(BlockState s) {
        Arrays.fill(around, s);
    }

    /** The sides a state needs and, for each, the neighbour states that will do. */
    static List<int[]> rules(BlockState s, List<BlockState> all, List<BlockState> probes, Map<BitSet, Integer> sets) {
        List<int[]> out = new ArrayList<>();
        fill(AIR);
        if (survives(s)) return out;
        BlockState stone = Blocks.STONE.defaultBlockState();
        fill(stone);
        List<Direction> needed = new ArrayList<>();
        BlockState rest = stone;
        if (survives(s)) {
            for (Direction d : Direction.values()) {
                around[d.ordinal()] = AIR;
                if (!survives(s)) needed.add(d);
                around[d.ordinal()] = stone;
            }
        } else {
            // Stone will not do (soil, sand, the block's own other half): try one neighbour at a time.
            rest = AIR;
            fill(AIR);
            search:
            for (Direction d : Direction.values()) {
                for (BlockState n : probes) {
                    around[d.ordinal()] = n;
                    boolean ok = survives(s);
                    around[d.ordinal()] = AIR;
                    if (ok) { needed.add(d); break search; }
                }
            }
        }
        for (Direction d : needed) {
            fill(rest);
            BitSet set = new BitSet();
            for (int id = 0; id < all.size(); id++) {
                around[d.ordinal()] = all.get(id);
                if (survives(s)) set.set(id);
            }
            out.add(new int[] { d.ordinal(), sets.computeIfAbsent(set, k -> sets.size()) });
        }
        return out;
    }

    /** The sides whose change takes a state away at once when nothing holds it, as bits in stock's order. */
    static int goes(BlockState s) {
        fill(AIR);
        if (beyondOneCell(s.getBlock()) || survives(s)) return 0;
        int out = 0;
        for (Direction d : Direction.values())
            if (s.updateShape(d, AIR, LEVEL, AT, AT.relative(d)).isAir()) out |= 1 << d.ordinal();
        return out;
    }

    static boolean reactsToClick(Block b) throws Exception {
        for (Class<?> c = b.getClass(); c != BlockBehaviour.class && c != Block.class; c = c.getSuperclass()) {
            for (Method m : c.getDeclaredMethods()) if (m.getName().equals("useWithoutItem")) return true;
        }
        return false;
    }

    static void array(StringBuilder out, String name, String type, List<Integer> values) {
        List<String> words = new ArrayList<>();
        for (int v : values) words.add(v + type);
        Connections.array(out, name, type, words);
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        Connections.bindTags(args[0]);
        AIR = Blocks.AIR.defaultBlockState();
        List<BlockState> all = new ArrayList<>();
        for (int id = 0; id < Block.BLOCK_STATE_REGISTRY.size(); id++) all.add(Block.BLOCK_STATE_REGISTRY.byId(id));
        List<BlockState> probes = new ArrayList<>();
        for (Block b : BuiltInRegistries.BLOCK) probes.addAll(b.getStateDefinition().getPossibleStates());

        Map<BitSet, Integer> sets = new LinkedHashMap<>();
        Map<String, Integer> kinds = new LinkedHashMap<>();
        kinds.put("", 0);
        int[] rule = new int[all.size()], goes = new int[all.size()];
        Set<String> skipped = new TreeSet<>();
        for (int id = 0; id < all.size(); id++) {
            BlockState s = all.get(id);
            if (beyondOneCell(s.getBlock())) { skipped.add(BuiltInRegistries.BLOCK.getKey(s.getBlock()).getPath()); continue; }
            StringBuilder key = new StringBuilder();
            for (int[] r : rules(s, all, probes, sets)) key.append(key.length() == 0 ? "" : ",").append(r[0]).append(':').append(r[1]);
            rule[id] = kinds.computeIfAbsent(key.toString(), k -> kinds.size());
            goes[id] = goes(s);
        }

        List<Integer> starts = new ArrayList<>(), ofRun = new ArrayList<>(), goesOf = new ArrayList<>();
        for (int i = 0; i < rule.length; i++) {
            if (i > 0 && rule[i - 1] == rule[i] && goes[i - 1] == goes[i]) continue;
            starts.add(i);
            ofRun.add(rule[i]);
            goesOf.add(goes[i]);
        }
        List<Integer> ruleAt = new ArrayList<>(), sides = new ArrayList<>(), setOf = new ArrayList<>();
        for (String k : kinds.keySet()) {
            ruleAt.add(sides.size());
            if (k.isEmpty()) continue;
            for (String part : k.split(",")) {
                sides.add(Integer.parseInt(part.split(":")[0]));
                setOf.add(Integer.parseInt(part.split(":")[1]));
            }
        }
        ruleAt.add(sides.size());
        // A set is the ascending ids where membership flips, starting outside.
        List<Integer> setAt = new ArrayList<>(), flips = new ArrayList<>();
        for (BitSet set : sets.keySet()) {
            setAt.add(flips.size());
            boolean in = false;
            for (int i = 0; i < all.size(); i++) {
                if (set.get(i) == in) continue;
                in = !in;
                flips.add(i);
            }
        }
        setAt.add(flips.size());

        StringBuilder out = new StringBuilder();
        out.append("/// GENERATED by ../blood-server/oracle/Support.java from the 1.21.1 bytecode. Do not edit. @generated\n///\n");
        out.append("/// Runs of block state ids that share a support rule, each rule's needed sides (stock's order)\n");
        out.append("/// and each side's set of neighbour states; `support.blood` reads them.\n///\n");
        out.append("/// @derived net/minecraft/world/level/block/state/BlockBehaviour.canSurvive\nnamespace mc_rules\n\n");
        array(out, "SUPPORT_START", "u16", starts);
        array(out, "SUPPORT_RULE", "u16", ofRun);
        array(out, "SUPPORT_GOES", "u8", goesOf);
        array(out, "SUPPORT_RULE_AT", "u16", ruleAt);
        array(out, "SUPPORT_SIDE", "u8", sides);
        array(out, "SUPPORT_SET", "u16", setOf);
        array(out, "SUPPORT_SET_AT", "u16", setAt);
        array(out, "SUPPORT_FLIPS", "u16", flips);
        List<Integer> open = new ArrayList<>();
        boolean passing = false;
        for (int i = 0; i < all.size(); i++) {
            if (all.get(i).getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO).isEmpty() == passing) continue;
            passing = !passing;
            open.add(i);
        }
        array(out, "PASSABLE_FLIPS", "u16", open);
        out.append("""
/// Whether a block in `state` has no collision box.
///
/// @derived net/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase.getCollisionShape
pub fn passable_1211(state: u16) -> bool {
    let lo: u64 = 0u64
    let hi: u64 = %du64
    while lo < hi {
        let mid: u64 = (lo + hi) / 2u64
        if PASSABLE_FLIPS[mid] <= state { lo = mid + 1u64 } else { hi = mid }
    }
    lo %% 2u64 == 1u64
}

/// The rule of a block state: its sides are `support_part_1211` `first..end`.
///
/// @derived net/minecraft/world/level/block/state/BlockBehaviour.canSurvive
pub fn support_rule_1211(state: u16) -> (u64, u64) {
    let rule: u64 = SUPPORT_RULE[support_run(state)].to_u64()
    (SUPPORT_RULE_AT[rule].to_u64(), SUPPORT_RULE_AT[rule + 1u64].to_u64())
}

/// Whether a state nothing holds goes at once when the neighbour on `side` changes.
///
/// @derived net/minecraft/world/level/block/state/BlockBehaviour.updateShape
pub fn support_goes_1211(state: u16, side: u64) -> bool { SUPPORT_GOES[support_run(state)].to_u64() >> side & 1u64 == 1u64 }

/// @derived net/minecraft/world/level/block/Block.stateById
priv fn support_run(state: u16) -> u64 {
    let lo: u64 = 0u64
    let hi: u64 = %du64
    while lo + 1u64 < hi {
        let mid: u64 = (lo + hi) / 2u64
        if SUPPORT_START[mid] <= state { lo = mid } else { hi = mid }
    }
    lo
}

/// The side part `at` of a rule looks at.
///
/// @derived net/minecraft/world/level/block/state/BlockBehaviour.canSurvive
pub fn support_side_1211(at: u64) -> u64 { SUPPORT_SIDE[at].to_u64() }

/// Whether the neighbour there may be `neighbour`.
///
/// @derived net/minecraft/world/level/block/state/BlockBehaviour.canSurvive
pub fn support_allows_1211(at: u64, neighbour: u16) -> bool {
    let set: u64 = SUPPORT_SET[at].to_u64()
    let lo: u64 = SUPPORT_SET_AT[set].to_u64()
    let hi: u64 = SUPPORT_SET_AT[set + 1u64].to_u64()
    let first: u64 = lo
    while lo < hi {
        let mid: u64 = (lo + hi) / 2u64
        if SUPPORT_FLIPS[mid] <= neighbour { lo = mid + 1u64 } else { hi = mid }
    }
    (lo - first) %% 2u64 == 1u64
}
""".formatted(open.size(), starts.size()));
        Files.writeString(Path.of(args[1]), out.toString());

        List<String> use = new ArrayList<>();
        for (Block b : BuiltInRegistries.BLOCK) {
            if (!reactsToClick(b)) continue;
            int ticks = 0;
            if (b instanceof ButtonBlock) {
                var f = ButtonBlock.class.getDeclaredField("ticksToStayPressed");
                f.setAccessible(true);
                ticks = f.getInt(b);
            }
            for (BlockState s : b.getStateDefinition().getPossibleStates()) {
                int id = Block.BLOCK_STATE_REGISTRY.getId(s);
                List<String> needs = new ArrayList<>();
                for (int[] r : rules(s, all, probes, sets)) needs.add(Integer.toString(r[0]));
                use.add("[" + id + ",\"" + BuiltInRegistries.BLOCK.getKey(b).getPath() + "\",[" + String.join(",", needs) + "]," + ticks + "]");
            }
        }
        Files.writeString(Path.of(args[2]), "[" + String.join(",\n", use) + "]\n");
        System.out.println(all.size() + " states, " + starts.size() + " runs, " + kinds.size() + " rules, " + sets.size() + " neighbour sets; " + use.size() + " states react to a click; no rule for " + skipped);
    }
}
