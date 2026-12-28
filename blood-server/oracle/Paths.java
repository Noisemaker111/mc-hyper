// Writes ../../blood-rules/paths_cases.blood: ways vanilla's own navigation finds over random ground, for bodies of several
// sizes, with the ground and the body each was found for.
//   javac -d <dir> -cp <mojang-named 1.21.1 jar>:<its libraries> Paths.java ../../truth-pack/server-numbers/ask/*.java
//   java -cp <dir>:<the same> Paths <out.blood>
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;
import net.minecraft.core.BlockPos;
import net.minecraft.world.entity.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.pathfinder.Node;
import net.minecraft.world.level.pathfinder.PathType;

public class Paths {
    static final int R = 6;

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        var level = Vanilla.level;
        BlockState[] things = { Blocks.STONE.defaultBlockState(), Blocks.STONE.defaultBlockState(), Blocks.STONE.defaultBlockState(), Blocks.WATER.defaultBlockState(),
            Blocks.LAVA.defaultBlockState(), Blocks.OAK_FENCE.defaultBlockState(), Blocks.STONE_SLAB.defaultBlockState(), Blocks.CACTUS.defaultBlockState(),
            Blocks.OAK_LEAVES.defaultBlockState(), Blocks.OAK_DOOR.defaultBlockState(), Blocks.RAIL.defaultBlockState(), Blocks.MAGMA_BLOCK.defaultBlockState(), Blocks.SNOW.defaultBlockState() };
        EntityType<?>[] bodies = { EntityType.ZOMBIE, EntityType.COW, EntityType.CHICKEN, EntityType.SPIDER, EntityType.IRON_GOLEM, EntityType.VILLAGER, EntityType.ENDERMAN };
        var cases = new ArrayList<String>();
        var random = new Random(7);
        int y0 = 100;
        for (int n = 0; n < 84; n++) {
            var laid = new ArrayList<BlockPos>();
            var cells = new StringBuilder();
            int thick = 4 + random.nextInt(14);
            for (int x = -R; x <= R; x++) for (int z = -R; z <= R; z++) for (int y = -1; y <= 2; y++) {
                BlockState state = y == -1 ? (random.nextInt(12) == 0 ? things[random.nextInt(things.length)] : Blocks.STONE.defaultBlockState())
                    : random.nextInt(100) < thick / (y + 1) ? things[random.nextInt(things.length)] : null;
                if (state == null || (Math.abs(x) < 1 && Math.abs(z) < 1 && y >= 0)) continue;
                var pos = new BlockPos(16 + x, y0 + y, 16 + z);
                level.setBlock(pos, state, 18);
                laid.add(pos);
            }
            for (var pos : laid) cells.append(cells.length() == 0 ? "" : " ").append(pos.getX() - 16).append(',').append(pos.getY() - y0).append(',').append(pos.getZ() - 16).append(',').append(Block.getId(level.getBlockState(pos)));
            Mob mob = (Mob) bodies[n % bodies.length].create(level);
            mob.moveTo(16.5, y0, 16.5, 0, 0);
            level.addFreshEntity(mob);
            mob.setOnGround(true);
            var target = new BlockPos(16 + (random.nextBoolean() ? 1 : -1) * (3 + random.nextInt(R - 3)), y0, 16 + random.nextInt(2 * R - 1) - R + 1);
            // Somewhere the navigation takes as it is told: open, with something under it.
            level.setBlock(target.below(), Blocks.STONE.defaultBlockState(), 18);
            level.setBlock(target, Blocks.AIR.defaultBlockState(), 18);
            laid.add(target.below());
            cells.append(' ').append(target.getX() - 16).append(",-1,").append(target.getZ() - 16).append(',').append(Block.getId(Blocks.STONE.defaultBlockState()));
            cells.append(' ').append(target.getX() - 16).append(",0,").append(target.getZ() - 16).append(",0");
            int within = n % 3 == 0 ? 1 : 0;
            var path = mob.getNavigation().createPath(target, within);
            var costs = new StringJoiner(",");
            for (PathType t : PathType.values()) costs.add("" + mob.getPathfindingMalus(t));
            var way = new StringJoiner(" ");
            if (path != null) for (int i = 0; i < path.getNodeCount(); i++) { Node at = path.getNode(i); way.add((at.x - 16) + "," + (at.y - y0) + "," + (at.z - 16)); }
            cases.add(BuiltInNames.of(mob) + ";" + mob.getBbWidth() + "," + mob.getBbHeight() + "," + mob.maxUpStep() + "," + mob.getMaxFallDistance() + ","
                + mob.getAttributeValue(net.minecraft.world.entity.ai.attributes.Attributes.FOLLOW_RANGE) + ","
                + (mob.getNavigation().canFloat() ? 1 : 0) + "," + (mob.getNavigation().getNodeEvaluator().canOpenDoors() ? 1 : 0) + "," + (mob.getNavigation().getNodeEvaluator().canPassDoors() ? 1 : 0) + ";" + costs + ";"
                + (target.getX() - 16) + ",0," + (target.getZ() - 16) + "," + within + ";" + (path != null && path.canReach() ? 1 : 0) + ";" + way + ";" + cells);
            mob.discard();
            for (var pos : laid) level.setBlock(pos, Blocks.AIR.defaultBlockState(), 18);
        }
        Files.writeString(Path.of(args[0]),
            "// Written by ../blood-server/oracle/Paths.java from 1.21.1's own navigation: `body;width,height,step,fall,range,floats,opens doors,passes doors;costs;\n"
            + "// target,within;reached;way;ground`, one case to a row, places from where the body stands at 0.5, 0, 0.5.\nnamespace mc_rules\n\n"
            + "priv const PATH_CASES: str = \"" + String.join("|", cases) + "\"\n\nfn path_cases() -> str { PATH_CASES }\n");
        System.out.println(cases.size() + " cases, " + cases.stream().filter(c -> c.split(";")[4].equals("1")).count() + " reached");
        System.exit(0);
    }
}

final class BuiltInNames {
    static String of(Entity e) { return net.minecraft.core.registries.BuiltInRegistries.ENTITY_TYPE.getKey(e.getType()).getPath(); }
}
