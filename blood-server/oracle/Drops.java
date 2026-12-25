// Writes ../mc-proto/block_drops_1211.blood: the item each 1.21.1 block state leaves when it breaks
// without silk touch or shears, read from the loot tables in Mojang's own server jar. What only
// falls by luck (saplings, flint, sticks) is left out, and so are the counts.
//   java -cp <mojang-named 1.21.1 jar>:<server libraries>:<server-1.21.1.jar> Drops.java <out.blood>
import com.google.gson.*;
import java.io.InputStreamReader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.Property;

public class Drops {
    static String value(BlockState s, String name) {
        for (Property<?> p : s.getProperties()) if (p.getName().equals(name)) return named(s, p);
        return "";
    }

    static <T extends Comparable<T>> String named(BlockState s, Property<T> p) { return p.getName(s.getValue(p)); }

    static boolean holds(JsonObject c, BlockState s) {
        switch (c.get("condition").getAsString().replace("minecraft:", "")) {
            case "survives_explosion": return true;
            case "inverted": return !holds(c.getAsJsonObject("term"), s);
            case "any_of": for (JsonElement t : c.getAsJsonArray("terms")) if (holds(t.getAsJsonObject(), s)) return true; return false;
            case "all_of": for (JsonElement t : c.getAsJsonArray("terms")) if (!holds(t.getAsJsonObject(), s)) return false; return true;
            case "block_state_property":
                for (var e : c.getAsJsonObject("properties").entrySet()) {
                    String v = value(s, e.getKey());
                    if (e.getValue().isJsonPrimitive()) { if (!v.equals(e.getValue().getAsString())) return false; }
                    else {
                        var range = e.getValue().getAsJsonObject();
                        if (range.has("min") && Integer.parseInt(v) < range.get("min").getAsInt()) return false;
                        if (range.has("max") && Integer.parseInt(v) > range.get("max").getAsInt()) return false;
                    }
                }
                return true;
            case "location_check": return true; // the other half of a tall plant, which stands there
            default: return false; // match_tool, random_chance, table_bonus, entity_properties
        }
    }

    static boolean all(JsonObject from, BlockState s) {
        if (from.has("conditions")) for (JsonElement c : from.getAsJsonArray("conditions")) if (!holds(c.getAsJsonObject(), s)) return false;
        return true;
    }

    static String pick(JsonObject entry, BlockState s) {
        if (!all(entry, s)) return null;
        String type = entry.get("type").getAsString().replace("minecraft:", "");
        if (type.equals("item")) return entry.get("name").getAsString();
        if (type.equals("alternatives"))
            for (JsonElement child : entry.getAsJsonArray("children")) { String got = pick(child.getAsJsonObject(), s); if (got != null) return got; }
        return null;
    }

    static String drop(JsonObject table, BlockState s) {
        if (table.has("pools"))
            for (JsonElement p : table.getAsJsonArray("pools")) {
                if (!all(p.getAsJsonObject(), s)) continue;
                for (JsonElement e : p.getAsJsonObject().getAsJsonArray("entries")) { String got = pick(e.getAsJsonObject(), s); if (got != null) return got; }
            }
        return "minecraft:air";
    }

    static void array(StringBuilder out, String name, List<String> values) {
        out.append("/// @derived net/minecraft/world/level/block/state/BlockBehaviour.getDrops\n");
        out.append("const ").append(name).append(": [u16; ").append(values.size()).append("] = [\n");
        for (int i = 0; i < values.size(); i += 24)
            out.append("    ").append(String.join(", ", values.subList(i, Math.min(i + 24, values.size())))).append(",\n");
        out.append("]\n\n");
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        List<String> starts = new ArrayList<>(), items = new ArrayList<>();
        Map<Block, JsonObject> tables = new HashMap<>();
        int before = -1;
        for (int id = 0; id < Block.BLOCK_STATE_REGISTRY.size(); id++) {
            BlockState s = Block.BLOCK_STATE_REGISTRY.byId(id);
            JsonObject table = tables.get(s.getBlock());
            if (table == null) {
                var in = Drops.class.getResourceAsStream("/data/minecraft/loot_table/" + s.getBlock().getLootTable().location().getPath() + ".json");
                table = in == null ? new JsonObject() : JsonParser.parseReader(new InputStreamReader(in)).getAsJsonObject();
                tables.put(s.getBlock(), table);
            }
            int item = BuiltInRegistries.ITEM.getId(BuiltInRegistries.ITEM.get(ResourceLocation.parse(drop(table, s))));
            if (item != before) { starts.add(id + "u16"); items.add(item + "u16"); before = item; }
        }
        StringBuilder out = new StringBuilder();
        out.append("/// GENERATED by ../oracle/Drops.java from the loot tables in the 1.21.1 server jar. Do not edit.\n///\n");
        out.append("/// Runs of block state ids that leave the same item when they break by themselves; 0 is nothing.\n///\n");
        out.append("/// @derived net/minecraft/world/level/block/state/BlockBehaviour.getDrops\nnamespace mc_proto\n\n");
        array(out, "DROP_RUN_START", starts);
        array(out, "DROP_RUN_ITEM", items);
        Files.writeString(Path.of(args[0]), out.toString().stripTrailing() + "\n");
        System.out.println(starts.size() + " runs");
        System.exit(0);
    }
}
