// Writes ../mc-proto/spawns_1211.blood: every biome's natural spawn tables, every mob's spawn placement
// type and bounding box, and the block/biome tags spawn rules read from 1.21.1 data.
//   java -cp <mojang-named 1.21.1 jar>:<server libraries> Spawns.java <out.blood>
import com.google.gson.*;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.jar.JarFile;
import java.util.stream.Collectors;
import net.minecraft.SharedConstants;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.entity.*;

public class Spawns {
    static List<String> expandTag(String kind, String path) throws Exception {
        var out = new LinkedHashSet<String>();
        var in = Spawns.class.getResourceAsStream("/data/minecraft/tags/" + kind + "/" + path + ".json");
        if (in == null) return List.of();
        var arr = JsonParser.parseReader(new InputStreamReader(in, StandardCharsets.UTF_8)).getAsJsonObject().getAsJsonArray("values");
        for (var el : arr) {
            String s = el.isJsonPrimitive() ? el.getAsString() : el.getAsJsonObject().get("id").getAsString();
            if (s.startsWith("#minecraft:")) out.addAll(expandTag(kind, s.substring(11)));
            else out.add(s.replace("minecraft:", ""));
        }
        return new ArrayList<>(out);
    }

    static int placementCode(SpawnPlacementType t) {
        if (t == SpawnPlacementTypes.ON_GROUND) return 0;
        if (t == SpawnPlacementTypes.IN_WATER) return 1;
        if (t == SpawnPlacementTypes.IN_LAVA) return 2;
        return 3; // NO_RESTRICTIONS
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        String cp = System.getProperty("java.class.path");
        String serverJar = null;
        for (String p : cp.split(java.io.File.pathSeparator)) if (p.endsWith("server-named.jar")) { serverJar = p; break; }
        var biomeNames = new ArrayList<String>();
        var spawnRows = new ArrayList<String>();
        try (var jar = new JarFile(serverJar)) {
            for (var e = jar.entries(); e.hasMoreElements(); ) {
                String n = e.nextElement().getName();
                if (n.startsWith("data/minecraft/worldgen/biome/") && n.endsWith(".json")) {
                    biomeNames.add(n.substring("data/minecraft/worldgen/biome/".length(), n.length() - 5));
                }
            }
            Collections.sort(biomeNames);
            for (String b : biomeNames) {
                var entry = jar.getEntry("data/minecraft/worldgen/biome/" + b + ".json");
                var root = JsonParser.parseReader(new InputStreamReader(jar.getInputStream(entry), StandardCharsets.UTF_8)).getAsJsonObject();
                var spawners = root.getAsJsonObject("spawners");
                if (spawners == null) continue;
                for (var cat : MobCategory.values()) {
                    var arr = spawners.getAsJsonArray(cat.getName());
                    if (arr == null || arr.isEmpty()) continue;
                    var items = new ArrayList<String>();
                    for (var el : arr) {
                        var o = el.getAsJsonObject();
                        String mob = o.get("type").getAsString().replace("minecraft:", "");
                        items.add(mob + "," + o.get("weight").getAsInt() + "," + o.get("minCount").getAsInt() + "," + o.get("maxCount").getAsInt());
                    }
                    spawnRows.add(b + "|" + cat.getName() + "|" + String.join(";", items));
                }
            }
        }

        var mobRows = new ArrayList<String>();
        for (var h : BuiltInRegistries.ENTITY_TYPE.holders().toList()) {
            EntityType<?> t = h.value();
            String name = h.key().location().getPath();
            int pt = placementCode(SpawnPlacements.getPlacementType(t));
            var bb = t.getSpawnAABB(0, 0, 0);
            mobRows.add(name + "|" + pt + "|" + (float) bb.getXsize() + "|" + (float) bb.getYsize() + "|" + (t.fireImmune() ? 1 : 0) + "|" + t.getCategory().getName());
        }

        String[] blockTags = {
            "animals_spawnable_on", "armadillo_spawnable_on", "axolotls_spawnable_on",
            "foxes_spawnable_on", "frogs_spawnable_on", "goats_spawnable_on",
            "mooshrooms_spawnable_on", "parrots_spawnable_on", "polar_bears_spawnable_on_alternate",
            "rabbits_spawnable_on", "wolves_spawnable_on", "prevent_mob_spawning_inside",
            "valid_spawn", "leaves", "logs", "base_stone_overworld", "base_stone_nether", "sand"
        };
        var bTagRows = new ArrayList<String>();
        for (String tag : blockTags) {
            var ids = new ArrayList<String>();
            for (String blk : expandTag("block", tag)) {
                var b = BuiltInRegistries.BLOCK.get(net.minecraft.resources.ResourceLocation.withDefaultNamespace(blk));
                ids.add("" + BuiltInRegistries.BLOCK.getId(b));
            }
            bTagRows.add(tag + "|" + String.join(",", ids));
        }

        String[] biomeTags = {
            "allows_surface_slime_spawns", "allows_tropical_fish_spawns_at_any_height",
            "more_frequent_drowned_spawns", "polar_bears_spawn_on_alternate_blocks",
            "is_ocean", "is_river", "is_deep_ocean", "reduced_water_ambient_spawns", "snow_golem_melts"
        };
        var wTagRows = new ArrayList<String>();
        for (String tag : biomeTags) {
            wTagRows.add(tag + "|" + String.join(",", expandTag("worldgen/biome", tag)));
        }

        System.out.println(spawnRows.size() + " biome/category spawn lists; " + mobRows.size() + " entity types");
        Files.writeString(Path.of(args[0]), """
                /// GENERATED by ../oracle/Spawns.java from 1.21.1 data and bytecode. Do not edit. @generated
                namespace mc_proto

                /// Biome natural spawn lists: `biome|category|mob,weight,min,max;...`.
                ///
                /// @derived net/minecraft/world/level/biome/MobSpawnSettings
                const BIOME_SPAWNS_1211: str = "%s"

                /// Entity spawn placement types and dimensions: `mob|placement(0=ground,1=water,2=lava,3=none)|width|height|fire_immune|category`.
                ///
                /// @derived net/minecraft/world/entity/SpawnPlacements
                const SPAWN_MOBS_1211: str = "%s"

                /// Block tags used by natural spawn rules: `tag|block_id,...`.
                ///
                /// @derived net/minecraft/tags/BlockTags
                const SPAWN_BLOCK_TAGS_1211: str = "%s"

                /// Biome tags used by natural spawn rules: `tag|biome,...`.
                ///
                /// @derived net/minecraft/tags/BiomeTags
                const SPAWN_BIOME_TAGS_1211: str = "%s"
                """.formatted(
                String.join("\\n", spawnRows),
                String.join("\\n", mobRows),
                String.join("\\n", bTagRows),
                String.join("\\n", wTagRows)));
        System.exit(0);
    }
}
