// Writes ../mc-world/old_worlds_1211.blood: what the game's own upgrader makes of a block and a biome that
// older worlds keep as a number.
//   java -cp <mojang-named 1.21.1 jar>:<the server jar's own bundled libraries>:<a folder of its data/ and assets/> OldWorlds.java <out.blood>
//        <a folder with items.txt and entitys.txt, every name any release from 1.13 to 1.20.6 reports in its registries>
import com.mojang.datafixers.DSL;
import com.mojang.serialization.Dynamic;
import it.unimi.dsi.fastutil.ints.Int2ObjectMap;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.nbt.*;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.util.datafix.fixes.*;
import net.minecraft.world.level.block.Block;

public class OldWorlds {
    /** Chunks' own rewrite is version 1451's, the biomes' names version 2832's. */
    static Object fixed(DSL.TypeReference kind, Tag was, int from) {
        return DataFixers.getDataFixer().update(kind, new Dynamic<>(NbtOps.INSTANCE, was), from, 3955).getValue();
    }

    static String bare(String id) { return id.startsWith("minecraft:") ? id.substring("minecraft:".length()) : id; }

    static String renamed(DSL.TypeReference kind, String id, int from) { return ((StringTag) fixed(kind, StringTag.valueOf(id), from)).getAsString(); }

    static String pairs(Map<String, String> m) { return m.entrySet().stream().filter(e -> !e.getKey().equals(e.getValue())).map(e -> e.getKey() + "=" + e.getValue()).collect(java.util.stream.Collectors.joining(" ")); }

    static Map<String, String> map(Class<?> in, String field) throws Exception {
        var f = in.getDeclaredField(field);
        f.setAccessible(true);
        return (Map<String, String>) f.get(null);
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        // `count*state` for every id << 4 | data in order.
        List<String> runs = new ArrayList<>();
        int last = -1, count = 0;
        for (int i = 0; i <= 4096; i++) {
            int state = -1;
            if (i < 4096) {
                var tag = (CompoundTag) fixed(References.BLOCK_STATE, (Tag) BlockStateData.getTag(i).convert(NbtOps.INSTANCE).getValue(), 1451);
                // A skull, whose shape only its block entity tells.
                state = tag.getString("Name").contains("FILTER_ME") ? 0 : Block.getId(NbtUtils.readBlockState(BuiltInRegistries.BLOCK.asLookup(), tag));
            }
            if (state != last && count > 0) { runs.add(count == 1 ? "" + last : count + "*" + last); count = 0; }
            last = state;
            count++;
        }
        var held = ChunkHeightAndBiomeFix.class.getDeclaredField("BIOMES_BY_ID");
        held.setAccessible(true);
        var biomes = new TreeMap<Integer, String>();
        for (var e : ((Int2ObjectMap<String>) held.get(null)).int2ObjectEntrySet())
            biomes.put(e.getIntKey(), ((StringTag) fixed(References.BIOME, StringTag.valueOf(e.getValue()), 2832)).getAsString().substring("minecraft:".length()));
        StringBuilder named = new StringBuilder();
        for (var e : biomes.entrySet()) named.append(named.isEmpty() ? "" : " ").append(e.getKey()).append('=').append(e.getValue());
        // Every number's name of then, `-` for a number nothing had.
        var ids = EntityBlockStateFix.class.getDeclaredField("MAP");
        ids.setAccessible(true);
        String[] names = new String[256];
        Arrays.fill(names, "-");
        for (var e : ((Map<String, Integer>) ids.get(null)).entrySet()) names[e.getValue()] = e.getKey().substring("minecraft:".length());
        // Every item of then by its data value, all the way to today's name: `was=data0,data1,...`, one alone when its data says nothing.
        var flat = map(ItemStackTheFlatteningFix.class, "MAP");
        var oldItems = new TreeSet<String>();
        for (String k : flat.keySet()) oldItems.add(k.substring(0, k.lastIndexOf('.')));
        var numbers = ItemIdFix.class.getDeclaredField("ITEM_NAMES");
        numbers.setAccessible(true);
        oldItems.addAll(((Int2ObjectMap<String>) numbers.get(null)).values());
        List<String> items = new ArrayList<>();
        for (String id : oldItems) {
            List<String> each = new ArrayList<>();
            for (int d = 0; d < 16; d++) {
                var was = new CompoundTag();
                was.putString("id", id);
                was.putByte("Count", (byte) 1);
                was.putShort("Damage", (short) d);
                each.add(bare(((CompoundTag) fixed(References.ITEM_STACK, was, 1343)).getString("id")));
            }
            while (each.size() > 1 && each.getLast().equals(each.getFirst())) each.removeLast();
            if (each.size() > 1 || !each.getFirst().equals(bare(id))) items.add(bare(id) + "=" + String.join(",", each));
        }
        // What kinds of entity and block entity were called: in words of their own before 1.11, and until 1.13.
        var mobs = new TreeMap<String, String>();
        for (var e : map(EntityIdFix.class, "ID_MAP").entrySet()) mobs.put(e.getKey(), bare(renamed(References.ENTITY_NAME, e.getValue(), 704)));
        for (var e : EntityTheRenameningFix.RENAMED_IDS.entrySet()) mobs.put(bare(e.getKey()), bare(renamed(References.ENTITY_NAME, e.getValue(), 1510)));
        var holders = new TreeMap<String, String>();
        for (var e : map(BlockEntityIdFix.class, "ID_MAP").entrySet()) holders.put(e.getKey(), bare(e.getValue()));
        // Every later change of a name, `was=now<version` for what was saved before that version.
        List<String> later = new ArrayList<>();
        for (var kind : List.of(Map.entry("item", References.ITEM_NAME), Map.entry("block", References.BLOCK_NAME), Map.entry("entity", References.ENTITY_NAME)))
            for (String id : Files.readAllLines(Path.of(args[1], kind.getKey() + "s.txt"))) {
                String next = id;
                for (int v = 3954; v >= 1451; v--) {
                    String now = renamed(kind.getValue(), id, v);
                    if (!now.equals(next)) later.add(kind.getKey() + ":" + bare(id) + "=" + bare(now) + "<" + (v + 1));
                    next = now;
                }
            }
        Files.writeString(Path.of(args[0]), """
                /// GENERATED by ../oracle/OldWorlds.java from the 1.21.1 bytecode. Do not edit. @generated
                namespace mc_world

                /// The 1.21.1 state of every block id << 4 | data of the worlds before 1.13, equal ones in a row as `count*state`.
                ///
                /// @derived net/minecraft/util/datafix/fixes/BlockStateData.getTag
                pub const NUMBERED_BLOCKS: str = "%s"

                /// The 1.21.1 name of every biome number of the worlds before 1.18.
                ///
                /// @derived net/minecraft/util/datafix/fixes/ChunkHeightAndBiomeFix.<clinit>
                pub const NUMBERED_BIOMES: str = "%s"

                /// What the blocks numbered 0 to 255 were called before 1.13.
                ///
                /// @derived net/minecraft/util/datafix/fixes/EntityBlockStateFix.<clinit>
                pub const NUMBERED_NAMES: str = "%s"

                /// The 1.21.1 name of every item of before 1.13 that is called something else now, by its data value.
                ///
                /// @derived net/minecraft/util/datafix/fixes/ItemStackTheFlatteningFix.updateItem
                pub const NUMBERED_ITEMS: str = "%s"

                /// What an entity was called before 1.11 and before 1.13, and is now.
                ///
                /// @derived net/minecraft/util/datafix/fixes/EntityTheRenameningFix.rename
                pub const OLD_ENTITIES: str = "%s"

                /// What a block entity was called before 1.11.
                ///
                /// @derived net/minecraft/util/datafix/fixes/BlockEntityIdFix.<clinit>
                pub const OLD_BLOCK_ENTITIES: str = "%s"

                /// The names that changed after 1.13: `kind:was=now<version` for what was saved before that version.
                ///
                /// @derived net/minecraft/util/datafix/DataFixers.addFixers
                pub const LATER_NAMES: str = "%s"
                """.formatted(String.join(" ", runs), named, String.join(" ", names), String.join(" ", items), pairs(mobs), pairs(holders), String.join(" ", later)));
        System.out.println(runs.size() + " runs, " + biomes.size() + " biomes, " + items.size() + " items, " + mobs.size() + " entities, " + later.size() + " later names");
    }
}
