import java.lang.reflect.Method;
import java.nio.file.Path;
import java.util.*;
import java.util.stream.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.server.level.*;
import net.minecraft.util.RandomSource;
import net.minecraft.util.random.WeightedRandomList;
import net.minecraft.world.entity.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.levelgen.*;

/** Which mobs come by themselves, and where. For each biome and kind of mob two things are asked:
 *  `asked=pick`: whom the dice of 200 seeds (`Scene.seed`) pick and how many come at once, `<mob>*<how many>`;
 *  `asked=place`: on which of the scene's spots the mob may stand up, by the game's own two tests one after the other. A spot is a digit for each
 *  of the `spots`, counted from the scene's middle: how many of 35 seeds let it, 1 to 9 and then a to z, by day and by night. The scene's middle is at height 200, at 60, just
 *  under the sea, and at 20, deep below; the world's seed is one with slimes in some of its chunks. */
final class AskSpawns {
    static ServerLevel level;
    static final List<BlockPos> spots = new ArrayList<>();
    static final List<String> GROUND = List.of("grass_block", "stone", "sand", "red_sand", "snow_block", "ice", "mycelium", "podzol", "mud", "oak_leaves", "netherrack", "crimson_nylium", "warped_nylium", "nether_wart_block", "soul_sand", "magma_block", "end_stone", "bedrock", "glass", "stone_slab", "coarse_dirt", "terracotta");

    static Scene scene() {
        var s = new Scene();
        int at = 0;
        // Each ground twice: open to the sky, and in a dark cell of its own.
        for (String g : GROUND) for (boolean dark : new boolean[] { false, true }) {
            int x = at % 10 * 3 - 15, z = at / 10 * 3 - 15; at++;
            if (dark) s.fill(x - 1, -1, z - 1, x + 1, 3, z + 1, Blocks.STONE.defaultBlockState()).fill(x, 0, z, x, 2, z, Blocks.AIR.defaultBlockState());
            s.put(x, -1, z, BuiltInRegistries.BLOCK.get(net.minecraft.resources.ResourceLocation.parse(g)).defaultBlockState());
            spots.add(new BlockPos(x, 0, z));
        }
        // Pools: water three deep, open and roofed; lava; a spot at the top, in the middle and at the bottom of each.
        BlockState[] pools = { Blocks.WATER.defaultBlockState(), Blocks.WATER.defaultBlockState(), Blocks.LAVA.defaultBlockState() };
        for (int n = 0; n < 3; n++) {
            int x = n * 5 - 13, z = 5;
            s.fill(x - 2, -4, z - 2, x + 2, n == 1 ? 1 : -1, z + 2, Blocks.STONE.defaultBlockState()).fill(x - 1, -3, z - 1, x + 1, -1, z + 1, pools[n]);
            for (int y = -3; y <= 0; y++) if (n != 1 || y < 0) spots.add(new BlockPos(x, y, z));
        }
        // Among plants, under a ceiling one high and by a torch.
        String[][] odd = { { "grass_block", "short_grass" }, { "grass_block", "torch" }, { "stone", "cobweb" }, { "stone", "snow" }, { "netherrack", "fire" }, { "stone", "rail" }, { "grass_block", "sweet_berry_bush" } };
        for (int n = 0; n < odd.length; n++) { int x = n * 4 - 14; s.put(x, -1, 11, Block.stateById(Block.getId(BuiltInRegistries.BLOCK.get(net.minecraft.resources.ResourceLocation.parse(odd[n][0])).defaultBlockState()))).put(x, 0, 11, BuiltInRegistries.BLOCK.get(net.minecraft.resources.ResourceLocation.parse(odd[n][1])).defaultBlockState()); spots.add(new BlockPos(x, 0, 11)); }
        // Room for a ghast.
        s.put(10, 3, 6, Blocks.NETHERRACK.defaultBlockState()); spots.add(new BlockPos(10, 4, 6));
        s.put(14, -1, 11, Blocks.GRASS_BLOCK.defaultBlockState()).put(14, 1, 11, Blocks.STONE.defaultBlockState()); spots.add(new BlockPos(14, 0, 11));
        return s;
    }
    /** All that is there is of this biome, including the 1-chunk margin BiomeManager's Voronoi jitter can sample. */
    static void biome(Holder<Biome> b) {
        for (int cx = -1; cx <= 2; cx++) for (int cz = -1; cz <= 2; cz++) { LevelChunk chunk = level.getChunk(cx, cz); for (int y = -64; y < 320; y += 16) chunk.getSection(chunk.getSectionIndex(y)).fillBiomesFromNoise((x, q, z, climate) -> b, null, 0, 0, 0); }
    }
    static Method way(String name) { for (Method m : NaturalSpawner.class.getDeclaredMethods()) if (m.getName().equals(name)) { m.setAccessible(true); return m; } throw new IllegalStateException(name); }

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        level = AskMobs.level = Scene.level;
        Scene.open("spawns", args[0]);
        // Slimes come up in one chunk of ten, by the world's seed: one is chosen that has them in one of the scene's four, not in all.
        long world = 0; for (; ; world++) { int n = 0; for (int c = 0; c < 4; c++) if (WorldgenRandom.seedSlimeChunk(c & 1, c >> 1, world, 987234911L).nextInt(10) == 0) n++; if (n == 2) break; }
        Vanilla.set(net.minecraft.world.level.storage.PrimaryLevelData.class, Vanilla.server.getWorldData(), "worldOptions", new WorldOptions(world, false, false));
        if (level.getSeed() != world) throw new IllegalStateException("the seed is still " + level.getSeed());
        Method place = way("isValidSpawnPostitionForType"), stands = way("isValidPositionForMob");
        Scene.flat(6, 6);
        var nowhere = new TreeSet<String>();
        for (int y : new int[] { 200, 60, 20 }) {
            Scene.raise(y);
            spots.clear(); scene().lay(); Scene.settle();
            String where = spots.stream().map(p -> p.getX() + "," + p.getY() + "," + p.getZ()).collect(Collectors.joining("+"));
            for (var b : Vanilla.registries.registryOrThrow(Registries.BIOME).holders().toList()) {
                String name = b.key().location().getPath();
                biome(b);
                for (MobCategory c : MobCategory.values()) {
                    WeightedRandomList<MobSpawnSettings.SpawnerData> list = b.value().getMobSettings().getMobs(c);
                    if (list.isEmpty()) continue;
                    List<String> things = list.unwrap().stream().map(s -> "spawn/" + name + "~" + c.getName() + "~" + BuiltInRegistries.ENTITY_TYPE.getKey(s.type).getPath() + "~" + s.getWeight() + "~" + s.minCount + "-" + s.maxCount).toList();
                    if (y == 200) {
                        var picks = new ArrayList<String>();
                        for (int n = 0; n < 200; n++) { var dice = RandomSource.create(Scene.seed(n)); var s = list.getRandom(dice).orElseThrow(); picks.add(BuiltInRegistries.ENTITY_TYPE.getKey(s.type).getPath() + "*" + (s.minCount + dice.nextInt(1 + s.maxCount - s.minCount))); }
                        // Listed twice in a biome is one thing on the list.
                        Scene.question(String.join("+", new LinkedHashSet<>(things)), "asked=pick seeds=0-199", String.join(",", picks));
                    }
                    for (int i = 0; i < things.size(); i++) {
                        var s = list.unwrap().get(i);
                        if (things.indexOf(things.get(i)) < i) continue;
                        var out = new TreeMap<String, String>();
                        for (boolean night : new boolean[] { false, true }) {
                            level.setDayTime(night ? 18000 : 6000); level.updateSkyBrightness();
                            var line = new StringBuilder();
                            for (BlockPos p : spots) {
                                var at = Scene.MID.offset(p).mutable(); int yes = 0;
                                for (int n = 0; n < 35; n++) {
                                    Watch.dice(Scene.seed(n));
                                    if (!(boolean) place.invoke(null, level, c, level.structureManager(), level.getChunkSource().getGenerator(), s, at, 900.0)) continue;
                                    if (!(s.type.create(level) instanceof Mob m)) continue;
                                    m.moveTo(at.getX() + 0.5, at.getY(), at.getZ() + 0.5, 0, 0);
                                    AskMobs.dice(m, Scene.seed(n));
                                    if ((boolean) stands.invoke(null, level, m, 900.0)) yes++;
                                }
                                line.append(Integer.toString(yes, 36));
                            }
                            out.put(night ? "night" : "day", line.toString());
                        }
                        if (out.values().stream().allMatch(v -> v.matches("0*"))) { if (y == 200) nowhere.add(things.get(i)); } else nowhere.remove(things.get(i));
                        Scene.question(things.get(i), "asked=place height=" + y + " world=" + world + " seeds=0-34 spots=" + where, Watch.line(out));
                    }
                }
            }
        }
        System.out.println(nowhere.size() + " come nowhere: " + String.join(", ", nowhere));
        Scene.close("spawns");
        Runtime.getRuntime().halt(0);
    }
}
