import com.mojang.brigadier.tree.*;
import io.netty.buffer.Unpooled;
import java.nio.file.Path;
import java.util.*;
import java.util.stream.*;
import net.minecraft.advancements.AdvancementHolder;
import net.minecraft.commands.*;
import net.minecraft.commands.functions.CommandFunction;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.*;
import net.minecraft.nbt.*;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.game.*;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.level.storage.loot.LootTable;
import net.minecraft.server.*;
import net.minecraft.server.level.*;
import net.minecraft.world.Difficulty;
import net.minecraft.world.entity.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.border.WorldBorder;
import net.minecraft.world.level.storage.*;
import net.minecraft.world.scores.*;

/** What every command does: the tree of them is walked, and each way through it that can be run is run, with each argument given what
 *  `values` has for its name, one otherwise at a time. Asked as `Q command/<way> seed=<n> first=<commands run before, ; between> run=<command>`,
 *  a space written `%20`, and once `asked=may`: from what permission level on. `as=one`: run as the creature tagged `one`, not the player. In `first`, `~bind owner|leasher|target` makes the player that of it, and `~loaded` has the ground loaded and ticking as round a player. A command `~function <name>|<line>|…` in `first` is not
 *  the game's: it gives the server a function. The player `hero` runs them, from the middle, at level 4. */
final class AskCommands {
    static ServerLevel level;
    static MinecraftServer server;
    static ServerPlayer hero;

    // ---- what is put for an argument ----

    static final Map<String, String[]> VALUES = new HashMap<>();
    static void put(String names, String... values) { for (String n : names.split(" ")) VALUES.put(n, values); }
    static final String FOE = "@e[tag=foe,limit=1]", PIG = "@e[tag=pig,limit=1]", NOBODY = "@e[tag=nobody,limit=1]";
    static final String CHEST = "~2 ~ ~", BARREL = "~2 ~ ~2", BARE = "~-2 ~ ~-2";
    static {
        put("targets target players player members entities", "@s", FOE, "@e[tag=nobody]", "@a", "nosuch");
        put("viewers", "@a", "@s");
        put("entity facingEntity vehicle cause", PIG, "@s", NOBODY);
        put("source sourceEntity", FOE, "@s", NOBODY);
        put("pos location position destination facingLocation", "~1 ~ ~1", CHEST, "~ ~2 ~", "^ ^ ^2", "0 400 0", "1.5 201 2.5");
        put("targetPos sourcePos", CHEST, BARREL, BARE);
        put("from begin start", CHEST, "~-1 ~-1 ~-1"); put("to end", "~3 ~1 ~1", "~2 ~ ~", "~200 ~ ~200");
        put("center", "16 16", "~ ~"); put("spreadDistance", "0", "3"); put("maxRange", "5", "9"); put("respectTeams", "false", "true"); put("maxHeight", "210", "100");
        put("clone/destination blocks/destination", "~-3 ~ ~-3", "~2 ~ ~", "~500 ~ ~");
        put("teleport/destination", FOE, "@s", "@e[tag=nobody]");
        put("targetDimension sourceDimension dimension", "minecraft:overworld", "minecraft:the_nether", "minecraft:nowhere");
        put("block", "stone", "oak_stairs[facing=east,half=top]", "chest{Items:[{Slot:0b,id:\"apple\",count:2}]}", "air", "stone[no=such]", "nosuch");
        put("if/block unless/block", "stone", "chest", "chest[facing=west]", "#wool", "chest{Items:[{Slot:0b}]}", "#nosuch");
        put("filter", "chest", "#air", "stone");
        put("fillbiome/filter", "plains", "#is_forest"); put("biome", "plains", "desert", "nosuch"); put("if/biome unless/biome", "plains", "#is_forest", "desert"); put("locate/biome", "plains", "desert");
        put("structure", "village_plains", "desert_pyramid", "nosuch"); put("poi", "home", "#village", "nosuch");
        put("item", "apple", "diamond_sword[damage=5,enchantments={levels:{sharpness:3}}]", "stone", "ender_pearl", "nosuch");
        put("clear/item", "apple", "*", "#swords", "stone[damage=1]"); put("maxCount", "2", "0", "99");
        put("item_predicate", "*", "diamond", "#swords", "*[count~{min:2}]", "diamond[count=9]");
        put("count", "3", "1", "70", "0"); put("particle/count", "4", "0");
        put("slots", "container.0", "container.*", "weapon.mainhand", "nosuch"); put("slot sourceSlot", "container.0", "container.5", "container.99", "weapon.mainhand", "armor.head");
        put("setdisplay/slot", "sidebar", "list", "below_name", "sidebar.team.red", "nosuch");
        put("modifier", "{function:\"set_count\",count:7}", "{function:\"set_damage\",damage:0.5}", "asked:nosuch");
        put("predicate", "{condition:\"weather_check\",raining:false}", "{condition:\"entity_properties\",entity:\"this\",predicate:{type:\"zombie\"}}", "asked:nosuch");
        put("loot_table", "blocks/diamond_ore", "chests/simple_dungeon", "gameplay/fishing", "nosuch"); put("fish/loot_table", "gameplay/fishing", "gameplay/fishing/treasure");
        put("tool", "diamond_pickaxe", "stick", "diamond_pickaxe[enchantments={levels:{silk_touch:1}}]");
        put("advancement", "story/mine_stone", "adventure/adventuring_time", "story/root", "nosuch"); put("criterion", "get_stone", "minecraft:plains", "nosuch");
        put("attribute", "generic.max_health", "generic.armor", "horse.jump_strength", "nosuch"); put("attribute/scale", "2", "0.1"); put("attribute/value", "4.5", "0", "-1"); put("attribute/id", "asked:more", "asked:nosuch");
        put("scale", "1", "0.5", "100");
        put("reason", "for a reason"); put("message action", "hello there", "hi @s and @e[tag=foe]");
        put("ban-ip/target", "127.0.0.9", "nosuch", "hero"); put("pardon-ip/target", "127.0.0.9", "nosuch");
        put("bossbar/id", "asked:bar", "asked:nosuch"); put("bossbar/name", "\"New\"", "{\"text\":\"New\",\"color\":\"red\"}"); put("bossbar/max", "50", "1"); put("bossbar/value", "30", "100", "500"); put("visible", "false", "true");
        put("amount", "3", "0", "500"); put("damage/amount", "3", "0", "500"); put("damageType", "magic", "fall", "mob_attack", "player_attack", "nosuch"); put("damage/target", FOE, "@s", NOBODY); put("damage/entity", FOE, NOBODY);
        put("datapack/name existing", "vanilla", "bundle", "nosuch");
        put("gamemode", "creative", "survival", "adventure", "spectator", "nosuch");
        put("effect", "speed", "instant_health", "poison", "nosuch"); put("seconds", "7", "0", "1000000"); put("amplifier", "2", "0", "255"); put("hideParticles", "true", "false");
        put("enchantment", "sharpness", "protection", "nosuch"); put("enchant/level", "2", "9", "0"); put("enchant/targets", FOE, "@s", NOBODY, PIG);
        put("axes", "xyz", "xz", "y"); put("anchor facingAnchor", "eyes", "feet"); put("heightmap", "world_surface", "ocean_floor", "motion_blocking", "motion_blocking_no_leaves");
        put("rotation rot", "90 45", "~10 ~-5"); put("template/rotation", "none", "clockwise_90", "180", "counterclockwise_90"); put("angle", "90", "-30");
        put("objective targetObjective sourceObjective", "points", "other", "nosuch"); put("add/objective", "fresh", "points"); put("trigger/objective", "pull", "points", "nosuch"); put("enable/objective", "pull", "points"); put("score", "7", "0", "-3");
        put("operation", "+=", "-=", "*=", "/=", "%=", "=", "<", ">", "><"); put("criteria", "dummy", "health", "minecraft.mined:minecraft.stone", "teamkill.red", "nosuch");
        put("displayName contents title", "\"Shown\"", "{\"text\":\"Shown\",\"bold\":true}", "{\"selector\":\"@s\"}", "{bad"); put("scoreboard/name", "\"Shown\"", "{\"text\":\"Shown\",\"bold\":true}"); put("tellraw/message", "\"Shown\"", "[{\"text\":\"a\"},{\"score\":{\"name\":\"@s\",\"objective\":\"points\"}},{\"nbt\":\"n\",\"storage\":\"asked:box\"}]", "{\"translate\":\"key.jump\",\"with\":[\"x\"]}", "{bad");
        put("style", "{\"color\":\"red\"}", "{\"italic\":true}"); put("prefix suffix", "\"[\"", "{\"text\":\"!\",\"color\":\"blue\"}"); put("range", "1..10", "5", "..4", "6..", "9..1");
        put("team", "reds", "blues", "nosuch"); put("team/add/team", "greens", "reds"); put("allowed", "false", "true"); put("team/value", "red", "reset", "gold");
        put("function", "asked:two", "#asked:both", "asked:nosuch"); put("function/name debug/name", "asked:two", "asked:gives", "asked:fails", "asked:asks", "asked:nosuch"); put("if/name unless/name", "asked:gives", "asked:fails", "asked:two", "asked:nosuch"); put("arguments", "{what:\"apple\"}", "{}");
        put("time", "100", "1d", "2s", "0", "-5"); put("duration", "100", "3d", "5s"); put("minutes", "5", "0"); put("worldborder/time", "10", "0"); put("sprint/time step/time", "20", "3s");
        put("distance", "100", "5", "-5", "60000000"); put("damagePerBlock", "0.5", "0"); put("worldborder/pos", "10 20", "~ ~", "30000000 0");
        put("command", "give", "gamemode creative", "nosuch"); put("rate", "40", "1", "0.5");
        put("particle/name", "flame", "dust{color:[1.0,0.0,0.0],scale:1.0}", "block{block_state:\"stone\"}", "nosuch"); put("delta", "0.1 0.2 0.3", "~ ~ ~"); put("speed", "0.5", "0");
        put("feature", "oak", "patch_cactus", "pile_melon", "nosuch"); put("pool", "village/plains/houses", "nosuch"); put("jigsaw/target", "building_entrance", "bottom", "nosuch"); put("max_depth", "1", "3"); put("template", "igloo/top", "village/plains/houses/plains_small_house_1", "nosuch"); put("mirror", "none", "front_back", "left_right"); put("integrity", "1", "0.5"); put("seed", "7", "0", "-12345");
        put("sequence", "blocks/stone", "asked:mine"); put("includeWorldSeed includeSequenceId", "true", "false"); put("recipe", "bread", "stick", "nosuch");
        put("return/value", "7", "0"); put("sound", "block.anvil.land", "asked:mine"); put("volume", "1", "3", "0.1"); put("pitch", "1", "0.5"); put("minVolume", "0.5", "0");
        put("summon/entity", "cow", "creeper", "item", "lightning_bolt", "nosuch"); put("nbt", "{NoAI:1b,CustomName:'\"Bob\"',Age:-100}", "{bad"); put("tag/name", "mine", "foe");
        put("hostname", "example.org"); put("port", "25565", "0"); put("fadeIn stay fadeOut", "10", "1s"); put("trigger/value", "4", "-2"); put("index", "0", "1", "-1", "9");
        put("spectate/target spectate/player", FOE, "@s"); put("ride/target", "@s", FOE); put("kick/targets", "@s", FOE, "@a"); put("op/targets deop/targets ban/targets pardon/targets whitelist/targets", "@a", "@s", FOE);
        put("setworldspawn/pos spawnpoint/pos", "~1 ~ ~1", "10 70 10"); put("forceload/from", "~ ~", "40 40"); put("forceload/to", "~20 ~", "9999 9999"); put("forceload/pos", "~ ~", "40 40");
        put("displayautoupdate/value", "true", "false");
        put("merge/nbt", "{CustomName:'\"Bob\"'}", "{Lock:\"key\",Tags:[\"new\"],n:9}", "{}");
    }
    /** Where in what they hold a thing is that the command can use: chests, creatures and stores are laid out otherwise. */
    static String[] paths(String way, String holder, boolean from) {
        boolean list = way.matches(".* (append|prepend|insert)( .*|$)"), join = way.contains(" merge") || way.startsWith("function "), text = way.contains(" string ");
        // Words go in a list of words, wholes in a list of wholes.
        String words = "components.\"minecraft:custom_data\".words";
        if (from) return switch (holder) {
            case "block" -> text || list ? new String[] { "Items[0].id", "Items[1]", "Items[].id", "no.such" } : join ? new String[] { "Items[1]", "Items[0].count", "no.such" } : new String[] { "Items[1].count", "Items[1]", "Items[]", "no.such" };
            case "entity" -> text || list ? new String[] { "HandItems[0].id", "HandItems[0]", "Tags[]", "no.such" } : join ? new String[] { "HandItems[0]", "Health", "no.such" } : new String[] { "Health", "HandItems[0]", "no.such" };
            default -> text || list ? new String[] { "name", "deep", "list[]", "no.such" } : join ? new String[] { "deep", "n", "no.such" } : new String[] { "n", "deep", "list[]", "no.such" };
        };
        return switch (holder) {
            case "block" -> list ? new String[] { words, "Items", "CustomName", "no.such" } : join ? new String[] { "Items[0]", "Items", "no.such" } : text ? new String[] { words + "[0]", "Items[{Slot:1b}].id", "no.such" } : new String[] { "Items[0].count", "Items[{Slot:1b}].id", words + "[0]", "no.such" };
            case "entity" -> list ? new String[] { "Tags", "HandItems", "no.such" } : join ? new String[] { "HandItems[0]", "Health", "no.such" } : text ? new String[] { "Tags[0]", "Health", "no.such" } : new String[] { "Health", "HandItems[0].count", "Tags[0]", "no.such" };
            default -> list ? new String[] { "words", "list", "name", "fresh" } : join ? new String[] { "deep", "list", "fresh" } : new String[] { "n", "list[0]", "list[]", "deep.word", "fresh.er" };
        };
    }
    /** The way being filled in: what suits a path depends on the words after it. */
    static String whole = "";
    static String[] values(String way, String name) {
        var words = List.of(way.split(" "));
        String before = words.size() < 2 ? "" : words.get(words.size() - 2);
        String root = words.get(0);
        if (name.equals("path") || name.equals("targetPath") || name.equals("sourcePath")) {
            for (int i = words.size() - 2; i > 0; i--) if (List.of("block", "entity", "storage").contains(words.get(i))) return paths(whole, words.get(i), !name.equals("targetPath") && !way.contains("store ") && !way.contains(" remove"));
        }
        if (before.equals("storage")) return new String[] { "asked:box", "asked:nosuch" };
        if (before.equals("bossbar") && root.equals("execute")) return new String[] { "asked:bar", "asked:nosuch" };
        if (root.equals("item") && before.equals("block")) return name.equals("source") ? new String[] { BARREL, BARE } : new String[] { CHEST, BARE };
        if (root.equals("execute") && before.equals("block") && !name.equals("block")) return new String[] { CHEST, BARE, "0 400 0" };
        if (root.equals("execute") && name.equals("pos")) return new String[] { CHEST, BARE, "0 400 0", "~5000 ~ ~" };
        if (root.equals("loot") && name.equals("pos")) return new String[] { "~-1 ~-1 ~", CHEST, BARE };
        if (root.equals("loot") && name.equals("targetPos")) return new String[] { CHEST, BARREL, BARE };
        if (root.equals("loot") && before.equals("kill")) return new String[] { FOE, "@s", NOBODY };
        if (root.equals("execute") && before.equals("as") || root.equals("execute") && before.equals("at")) return new String[] { FOE, "@e[tag=nobody]", "@e[tag=foe]" };
        if (root.equals("data") && name.equals("target")) return new String[] { FOE, "@s", NOBODY };
        if (root.equals("data") && name.equals("value")) return new String[] { "5", "\"text\"", "{id:\"apple\",count:1,Slot:3b}", "[1,2]", "{bad" };
        if (root.equals("data") && (name.equals("start") || name.equals("end"))) return name.equals("start") ? new String[] { "1", "-2", "99" } : new String[] { "3", "-1", "0" };
        if (root.equals("gamerule")) return new String[] { "7", "true", "false", "-1" };
        if (root.equals("teleport") && name.equals("targets")) return new String[] { "@s", FOE, "@e[tag=nobody]" };
        if (root.equals("time") && name.equals("time")) return new String[] { "100", "1d", "2s", "0", "-5" };
        if (root.equals("execute") && name.equals("score")) return new String[] { "3" };
        // The nearest word before that says more, then the command, then the name alone.
        for (int i = words.size() - 2; i > 0; i--) if (!words.get(i).startsWith("<")) { var v = VALUES.get(root + "/" + words.get(i) + "/" + name); if (v == null) v = VALUES.get(words.get(i) + "/" + name); if (v != null) return v; }
        var v = VALUES.get(root + "/" + name);
        return v != null ? v : VALUES.get(name);
    }

    // ---- what has to be there ----

    /** What a command speaks of is made beforehand, by commands; `?` in front: whenever the text has it. */
    static final String ONE = "@e[tag=one,limit=1]";
    static String summon(String kind, String more) { return "summon " + kind + " ~3 ~ ~ {Tags:[\"one\"],PersistenceRequired:1b,UUID:[I;7,7,7,3]," + more + "}"; }
    static final String[][] FIRST = {
        { "~2 ~ ~|~2 ~ ~2|container|weapon|armor.|~3 ~1 ~1", "setblock ~2 ~ ~ chest[facing=west]{Items:[{Slot:0b,id:\"diamond\",count:3},{Slot:1b,id:\"stick\",count:5}],components:{\"minecraft:custom_data\":{words:[\"a\"]}}}", "setblock ~2 ~ ~2 barrel{Items:[{Slot:0b,id:\"iron_sword\",count:1},{Slot:5b,id:\"bread\",count:9}]}" },
        { "tag=foe|@e|entity |on |weapon|foe", "summon zombie ~ ~ ~3 {Tags:[\"foe\"],NoAI:1b,Silent:1b,PersistenceRequired:1b,HandItems:[{id:\"iron_sword\",count:1},{}],UUID:[I;7,7,7,1]}" },
        { "tag=pig|leasher|vehicle|passengers|controller|dismount", "summon pig ~-3 ~ ~ {Tags:[\"pig\"],NoAI:1b,Silent:1b,PersistenceRequired:1b,Saddle:1b,UUID:[I;7,7,7,2]}" },
        { "points|pull|other|scoreboard players|setdisplay", "scoreboard objectives add points dummy", "scoreboard objectives add other dummy", "scoreboard objectives add pull trigger", "scoreboard players set @s points 5", "scoreboard players set @s other 3", "scoreboard players set " + FOE + " points 9", "scoreboard players set " + FOE + " other 3" },
        { "trigger ", "scoreboard players enable @s pull" },
        { "^scoreboard objectives setdisplay \\S+$", "scoreboard objectives setdisplay sidebar points", "scoreboard objectives setdisplay list points" },
        { "asked:bar", "bossbar add asked:bar \"Bar\"", "bossbar set asked:bar players @s" }, { "color white$", "bossbar set asked:bar color red" }, { "style progress$", "bossbar set asked:bar style notched_6" },
        { "asked:box", "data merge storage asked:box {list:[1,2,3],words:[\"a\"],name:\"boxed\",n:5,deep:{word:\"within\",id:\"apple\",count:1},what:\"apple\"}" },
        { "reds|blues|team|tm ", "team add reds", "team add blues", "team join reds @s" },
        { "collisionRule always$", "team modify reds collisionRule never" }, { "nametagVisibility always$", "team modify reds nametagVisibility never" }, { "deathMessageVisibility always$", "team modify reds deathMessageVisibility never" },
        { "asked:two|asked:gives|asked:fails|asked:asks|asked:both", "~function asked:two|say one|say two", "~function asked:gives|return 7", "~function asked:fails|return fail", "~function asked:asks|$give @s $(what)", "~function #asked:both|asked:two|asked:gives" },
        { "^difficulty normal", "difficulty easy" }, { "^locate poi", "setblock ~2 ~ ~-2 red_bed[part=head]" }, { "schedule clear", "schedule function asked:two 50" },
        { "^clear|^enchant|^item .*entity|^recipe take|^execute .*items entity|mainhand|offhand|^data .*@s", "item replace entity @s weapon.mainhand with diamond_sword", "give @s apple 5" },
        { "^effect clear", "effect give @s speed 30 1", "effect give @s poison 30" },
        { "^advancement revoke", "advancement grant @s only story/mine_stone", "advancement grant @s only story/root", "advancement grant @s only adventure/adventuring_time minecraft:plains" },
        { "^recipe take", "recipe give @s bread", "recipe give @s stick" },
        { "^pardon ", "ban @a" }, { "^pardon-ip", "ban-ip 127.0.0.9" }, { "^banlist", "ban @a for a reason", "ban-ip 127.0.0.9" }, { "^deop", "op @a" }, { "^whitelist (remove|list)", "whitelist add @a" }, { "^whitelist off", "whitelist on" },
        { "modifier (remove|value)", "attribute @s generic.max_health modifier add asked:more 4 add_value", "attribute " + FOE + " generic.max_health modifier add asked:more 4 add_value" },
        { "^forceload (remove|query)", "forceload add ~ ~" }, { "^save-on", "save-off" }, { "^save-off$", "save-on" }, { "^tick (step|unfreeze)", "tick freeze" }, { "^tick step stop", "tick step 50" }, { "^tick sprint stop", "tick sprint 50" }, { "^weather clear", "weather rain" },
        { "^datapack enable", "datapack disable vanilla" }, { "^ride @s dismount", "ride @s mount " + PIG }, { "^ride @e.* dismount", "ride " + FOE + " mount " + PIG }, { "^execute on vehicle", summon("zombie", "NoAI:1b"), "ride " + ONE + " mount " + PIG }, { "^execute on (passengers|controller)", summon("chicken", "Silent:1b"), "ride " + FOE + " mount " + ONE },
        { "^execute on attacker", summon("zombie", "NoAI:1b"), "damage " + ONE + " 1 player_attack by @s" }, { "^execute on origin", summon("arrow", "Owner:[I;7,7,7,1]") },
        { "^execute on owner", summon("wolf", "NoAI:1b"), "~bind owner" }, { "^execute on leasher", summon("pig", "NoAI:1b"), "~bind leasher" }, { "^execute on target", summon("zombie", "NoAI:1b"), "~bind target" }, { "^execute (if|unless) loaded", "~loaded" },
        { "^tag .*(list|remove)", "tag @s add mine", "tag @s add foe" }, { "^team (empty|leave|list|join)", "team join reds " + FOE }, { "^debug stop", "debug start" }, { "^random .*asked:mine", "random roll 1..100 asked:mine" }, { "^spectate", "gamemode spectator" }, { "^(xp|experience) ", "experience add @s 40" },
        { "#wool", "setblock ~2 ~ ~ white_wool" },
    };
    static List<String> first(String run) {
        var out = new ArrayList<String>();
        for (String[] f : FIRST) { if (!java.util.regex.Pattern.compile(f[0].replace("~2 ~ ~|~2 ~ ~2", "~2 ~ ~")).matcher(run).find()) continue; for (int i = 1; i < f.length; i++) if (!f[i].isEmpty()) out.add(f[i]); }
        return out;
    }
    static String word(String s) { return s.replace("%", "%25").replace(" ", "%20").replace(";", "%3B"); }

    // ---- the world, all that is not blocks and creatures ----

    static Map<String, String> world() {
        var out = new TreeMap<String, String>();
        GameRules.visitGameRuleTypes(new GameRules.GameRuleTypeVisitor() { @Override public <T extends GameRules.Value<T>> void visit(GameRules.Key<T> k, GameRules.Type<T> t) { out.put("rule." + k.getId(), level.getGameRules().getRule(k).serialize()); } });
        var d = (ServerLevelData) level.getLevelData();
        out.put("time", "" + level.getDayTime()); out.put("age", "" + level.getGameTime());
        out.put("weather", "clear:" + d.getClearWeatherTime() + ",rain:" + d.getRainTime() + "," + d.isRaining() + ",thunder:" + d.getThunderTime() + "," + d.isThundering());
        var tag = new CompoundTag(); level.getWorldBorder().createSettings().write(tag); Watch.flat("border", tag, out);
        out.put("difficulty", d.getDifficulty().getKey()); out.put("mode", server.getDefaultGameType().getName()); out.put("home", d.getSpawnPos().toShortString().replace(" ", "") + "," + Watch.number(d.getSpawnAngle()));
        ServerScoreboard s = server.getScoreboard();
        for (Objective o : s.getObjectives()) out.put("objective." + o.getName(), o.getCriteria().getName() + "," + Watch.said(o.getDisplayName()) + "," + o.getRenderType().getId() + "," + o.displayAutoUpdate() + "," + (o.numberFormat() == null ? "plain" : o.numberFormat().format(12).toString().replace(" ", "")));
        for (DisplaySlot at : DisplaySlot.values()) if (s.getDisplayObjective(at) != null) out.put("shown." + at.getSerializedName(), s.getDisplayObjective(at).getName());
        for (ScoreHolder h : s.getTrackedPlayers()) s.listPlayerScores(h).forEach((o, n) -> { var i = s.getPlayerScoreInfo(h, o); out.put("score." + Watch.word(h.getScoreboardName()) + "." + o.getName(), n + "," + (i.isLocked() ? "locked" : "open") + (i.numberFormat() == null ? "" : "," + i.numberFormat().format(12).toString().replace(" ", ""))); });
        for (PlayerTeam t : s.getPlayerTeams()) out.put("team." + t.getName(), Watch.said(t.getDisplayName()) + "," + t.getColor().getName() + "," + Watch.said(t.getPlayerPrefix()) + "," + Watch.said(t.getPlayerSuffix()) + "," + t.isAllowFriendlyFire() + "," + t.canSeeFriendlyInvisibles() + "," + t.getNameTagVisibility().name + "," + t.getDeathMessageVisibility().name + "," + t.getCollisionRule().name + ",[" + t.getPlayers().stream().sorted().map(Watch::word).collect(Collectors.joining(",")) + "]");
        Watch.flat("bar", server.getCustomBossEvents().save(Vanilla.registries), out);
        server.getCommandStorage().keys().forEach(k -> Watch.flat("store." + Watch.word(k.toString()), server.getCommandStorage().get(k), out));
        String kept = level.getForcedChunks().longStream().sorted().mapToObj(c -> ChunkPos.getX(c) + "," + ChunkPos.getZ(c)).collect(Collectors.joining("+")); if (!kept.isEmpty()) out.put("kept", kept);
        var l = server.getPlayerList();
        out.put("lists", "allowed:" + String.join("/", l.getWhiteListNames()) + "," + l.isUsingWhitelist() + ",banned:" + String.join("/", l.getBans().getUserList()) + ",addresses:" + String.join("/", l.getIpBans().getUserList()) + ",ops:" + String.join("/", l.getOpNames()));
        var t = server.tickRateManager(); out.put("ticks", Watch.number(t.tickrate()) + "," + (t.isFrozen() ? "frozen" : "running") + "," + t.frozenTicksToRun() + (t.isSprinting() ? ",sprinting" : ""));
        out.put("idle", "" + server.getPlayerIdleTimeout()); out.put("running", "" + server.isRunning()); out.put("saving", "" + !level.noSave);
        out.put("waiting", ((WorldData) server.getWorldData()).overworldData().getScheduledEvents().getEventsIds().stream().sorted().collect(Collectors.joining(",")));
        out.put("packs", String.join(",", server.getPackRepository().getSelectedIds()));
        Watch.flat("dice", level.getRandomSequences().save(new CompoundTag(), Vanilla.registries), out);
        if (hero != null) for (AdvancementHolder a : earned()) { var p = hero.getAdvancements().getOrStartProgress(a); if (p.hasProgress()) { var done = new TreeSet<String>(); p.getCompletedCriteria().forEach(c -> done.add(Watch.word(c))); out.put("advancement." + a.id().getPath(), (p.isDone() ? "done," : "begun,") + String.join(",", done)); } }
        for (Entity e : Watch.all()) if (e.getTags().contains("pig")) Watch.state(e).forEach((k, v) -> out.put("pig." + k, v));
        return out;
    }
    /** Those that changed since the last clearing: to look through all 1,399 each time takes longer than all else. */
    @SuppressWarnings("unchecked") static List<AdvancementHolder> earned() { return List.copyOf((Set<AdvancementHolder>) Vanilla.get(PlayerAdvancements.class, hero.getAdvancements(), "progressChanged")); }
    static CompoundTag rules, border; static int rate; static Collection<String> packs;
    static void undo() throws Exception {
        level.getGameRules().assignFrom(new GameRules(new com.mojang.serialization.Dynamic<>(NbtOps.INSTANCE, rules)), server);
        var d = (PrimaryLevelData) server.getWorldData();
        level.setDayTime(6000); d.setGameTime(1000); d.setClearWeatherTime(0); d.setRainTime(0); d.setThunderTime(0); d.setRaining(false); d.setThundering(false);
        level.getWorldBorder().applySettings(WorldBorder.Settings.read(new com.mojang.serialization.Dynamic<>(NbtOps.INSTANCE, border), WorldBorder.DEFAULT_SETTINGS));
        server.setDifficulty(Difficulty.NORMAL, true); server.setDefaultGameType(GameType.SURVIVAL); d.setSpawn(new BlockPos(0, 100, 0), 0);
        var s = server.getScoreboard();
        for (var o : List.copyOf(s.getObjectives())) s.removeObjective(o);
        for (var t : List.copyOf(s.getPlayerTeams())) s.removePlayerTeam(t);
        for (var h : List.copyOf(s.getTrackedPlayers())) s.resetAllPlayerScores(h);
        for (var b : List.copyOf(server.getCustomBossEvents().getEvents())) { b.removeAllPlayers(); server.getCustomBossEvents().remove(b); }
        for (var k : server.getCommandStorage().keys().toList()) server.getCommandStorage().set(k, new CompoundTag());
        for (long c : level.getForcedChunks().toLongArray()) level.setChunkForced(ChunkPos.getX(c), ChunkPos.getZ(c), false);
        var l = server.getPlayerList();
        for (Object of : List.of(l.getWhiteList(), l.getBans(), l.getIpBans(), l.getOps())) ((Map<?, ?>) Vanilla.get(net.minecraft.server.players.StoredUserList.class, of, "map")).clear();
        l.setUsingWhiteList(false);
        var t = server.tickRateManager(); t.stopStepping(); t.stopSprinting(); t.setFrozen(false); t.setTickRate(20);
        server.setPlayerIdleTimeout(0); Vanilla.set(MinecraftServer.class, server, "running", true); level.noSave = false;
        for (String id : d.getScheduledEvents().getEventsIds().toArray(new String[0])) d.getScheduledEvents().remove(id);
        if (!packs.equals(List.copyOf(server.getPackRepository().getSelectedIds()))) server.getPackRepository().setSelected(packs);
        loosen();
    }
    @SuppressWarnings("unchecked") static Map<ResourceLocation, CommandFunction<CommandSourceStack>> functions() { return (Map<ResourceLocation, CommandFunction<CommandSourceStack>>) Vanilla.get(ServerFunctionLibrary.class, library(), "functions"); }
    @SuppressWarnings("unchecked") static Map<ResourceLocation, Collection<CommandFunction<CommandSourceStack>>> tags() { return (Map<ResourceLocation, Collection<CommandFunction<CommandSourceStack>>>) Vanilla.get(ServerFunctionLibrary.class, library(), "tags"); }
    static Object library() { return Vanilla.get(ServerFunctionManager.class, server.getFunctions(), "library"); }

    static Entity one() { for (Entity e : Watch.all()) if (e.getTags().contains("one")) return e; throw new IllegalStateException("nobody is tagged one"); }
    /** Has the ground stand as it does round a player: loaded, its creatures too, and ticking. */
    static void loaded() {
        var at = new net.minecraft.world.level.ChunkPos(hero.blockPosition()); var chunks = level.getChunkSource();
        chunks.addRegionTicket(net.minecraft.server.level.TicketType.DRAGON, at, 5, net.minecraft.util.Unit.INSTANCE);
        long end = System.nanoTime() + 20_000_000_000L;
        while (System.nanoTime() < end) {
            chunks.tick(() -> false, false); chunks.pollTask();
            ((net.minecraft.world.level.entity.PersistentEntitySectionManager<?>) Vanilla.get(ServerLevel.class, level, "entityManager")).tick();
            var c = chunks.getChunkNow(at.x, at.z);
            if (c != null && c.getFullStatus() == net.minecraft.server.level.FullChunkStatus.ENTITY_TICKING && level.areEntitiesLoaded(at.toLong())) return;
        }
        throw new IllegalStateException("the ground did not load");
    }
    static void run(String c, CommandSourceStack as) {
        if (c.startsWith("~bind ")) {
            var one = (Mob) one();
            switch (c.substring(6)) { case "owner" -> { ((TamableAnimal) one).setTame(true, false); ((TamableAnimal) one).setOwnerUUID(hero.getUUID()); } case "leasher" -> one.setLeashedTo(hero, false); default -> one.setTarget(hero); }
            return;
        }
        if (c.equals("~loaded")) { loaded(); return; }
        if (!c.startsWith("~function ")) { server.getCommands().performPrefixedCommand(as, c); return; }
        var lines = new ArrayList<>(List.of(c.substring(10).split("\\|")));
        String name = lines.remove(0);
        if (name.startsWith("#")) tags().put(ResourceLocation.parse(name.substring(1)), lines.stream().map(n -> functions().get(ResourceLocation.parse(n))).toList());
        else functions().put(ResourceLocation.parse(name), CommandFunction.fromLines(ResourceLocation.parse(name), server.getCommands().getDispatcher(), as, lines));
    }

    // ---- what the player was sent ----

    /** Said byte for byte: these are the command's own words to a client, and not of the world, which is looked at itself. */
    static final Set<String> SENT = Set.of("set_title_text", "set_subtitle_text", "set_action_bar_text", "clear_titles", "set_titles_animation", "stop_sound", "level_particles", "set_camera", "boss_event", "set_objective", "set_score", "reset_score", "set_player_team", "set_display_objective",
        "initialize_border", "set_border_center", "set_border_lerp_size", "set_border_size", "set_border_warning_delay", "set_border_warning_distance", "ticking_state", "ticking_step", "player_abilities", "transfer", "disconnect", "change_difficulty", "set_default_spawn_position", "set_experience", "set_time", "game_event", "entity_event", "player_position", "disguised_chat", "sound", "damage_event", "container_set_slot");
    static net.minecraft.network.ProtocolInfo<ClientGamePacketListener> wire;
    static void sent(Map<String, String> out) {
        var by = new TreeMap<String, StringBuilder>();
        for (Packet<?> p : Watch.sent) {
            String type = p.type().id().getPath();
            if (!SENT.contains(type)) continue;
            var buf = Unpooled.buffer();
            @SuppressWarnings("unchecked") var one = (Packet<? super ClientGamePacketListener>) p;
            wire.codec().encode(buf, one);
            var b = by.computeIfAbsent(type, k -> new StringBuilder()); if (b.length() > 0) b.append('+'); b.append(io.netty.buffer.ByteBufUtil.hexDump(buf));
        }
        by.forEach((k, v) -> out.put("sent." + k, v.toString()));
    }

    // ---- asking ----

    interface Times { String ask(String what, Watch.Act act) throws Exception; }
    static final Times THRICE = Watch::thrice, ONCE = (what, act) -> { try { return Watch.line(act.run()); } catch (Throwable t) { throw new Exception(what, t); } };
    static final Set<String> works = new HashSet<>(), fails = new TreeSet<>();
    static void ask(String way, String run) throws Exception {
        var first = first(run);
        boolean[] did = { false };
        // A pack switched on or off has everything read again, seconds each time: those are asked once.
        String said = (run.matches("(reload|datapack (en|dis)able).*") ? ONCE : THRICE).ask(way.split(" ")[0], () -> {
            try {
                hero = (ServerPlayer) AskMobs.make(EntityType.PLAYER, 1, 0, 0);
                server.getPlayerList().getPlayers().add(hero);
                var as = hero.createCommandSourceStack().withPermission(4);
                for (String c : first) run(c, as);
                Entity foe = null; for (Entity e : Watch.all()) if (e.getTags().contains("foe") && e != hero) { foe = e; AskMobs.dice(e, 1); }
                boolean other = run.startsWith("execute on "); if (other) as = as.withEntity(one()).withPosition(one().position());
                AskMobs.dice(hero, 1);
                Watch.start(hero, foe);
                var was = world();
                var results = new ArrayList<String>();
                run(run, as.withCallback((ok, n) -> { results.add((ok ? "" : "no:") + n); if (ok) did[0] = true; }));
                var now = world();
                var out = Watch.seen(hero, null);
                // PlayerScores.scores is a Reference2ObjectOpenHashMap keyed by Objective identity,
                // so scoreboard players list <target> emits entry lines in arbitrary JVM hash order.
                String h = out.get("heard");
                if (h != null && h.contains("says:commands.scoreboard.players.list.entity.entry(")) {
                    var parts = h.split("\\+");
                    var keep = new ArrayList<String>(); var entries = new ArrayList<String>();
                    for (String p : parts) (p.startsWith("says:commands.scoreboard.players.list.entity.entry(") ? entries : keep).add(p);
                    Collections.sort(entries); keep.addAll(entries);
                    out.put("heard", String.join("+", keep));
                }
                now.forEach((k, v) -> { if (!v.equals(was.get(k))) out.put("world." + k, v); });
                for (String k : was.keySet()) if (!now.containsKey(k)) out.put("world." + k, "gone");
                if (!results.isEmpty()) out.put("gives", String.join(",", results));
                sent(out);
                return out;
            } finally {
                if (hero != null) { for (var a : earned()) for (String c : List.copyOf((Collection<String>) hero.getAdvancements().getOrStartProgress(a).getCompletedCriteria())) hero.getAdvancements().revoke(a, c); ((Set<?>) Vanilla.get(PlayerAdvancements.class, hero.getAdvancements(), "progressChanged")).clear(); }
                server.getPlayerList().getPlayers().clear(); hero = null;
                // With a pack gone its tags and tables are gone for everybody: all is read again as it was.
                if (run.matches("(reload|datapack (en|dis)able).*")) server.reloadResources(packs).join();
                undo(); AskMobs.clean();
            }
        });
        if (said == null) return;
        if (did[0]) works.add(way); else fails.add(way);
        Scene.question("command/" + way.replace(' ', '~'), "seed=1" + (run.startsWith("execute on ") ? " as=one" : "") + (first.isEmpty() ? "" : " first=" + first.stream().map(AskCommands::word).collect(Collectors.joining(";"))) + " run=" + word(run), said);
    }
    static final int MOST = 9;
    static final Set<String> unknown = new TreeSet<>();
    /** Every way to fill the arguments in: all with their first, then each in turn with its others. */
    static List<String> filled(String way, List<String> tails) {
        whole = way;
        var words = way.replace(" ...", "").split(" ");
        var each = new ArrayList<String[]>(); var at = new StringBuilder();
        for (String w : words) {
            at.append(at.isEmpty() ? "" : " ").append(w);
            if (w.length() < 3 || !w.startsWith("<")) { each.add(new String[] { w }); continue; }
            var v = values(at.toString(), w.substring(1, w.length() - 1));
            if (v == null) { unknown.add(way + ": " + w); return List.of(); }
            each.add(v);
        }
        if (!tails.isEmpty()) each.add(tails.toArray(new String[0]));
        var out = new LinkedHashSet<String>();
        out.add(each.stream().map(v -> v[0]).collect(Collectors.joining(" ")));
        for (int n = 1; n < 10; n++) for (int i = each.size() - 1; i >= 0; i--) if (n < each.get(i).length && out.size() < MOST) { int j = i, k = n; out.add(IntStream.range(0, each.size()).mapToObj(x -> each.get(x)[x == j ? k : 0]).collect(Collectors.joining(" "))); }
        return List.copyOf(out);
    }
    static List<String> tails(CommandNode<?> to) {
        if (to instanceof RootCommandNode) return List.of("say hi", "teleport " + PIG + " ~ ~ ~ ~ ~");
        return switch (to.getName()) { case "execute" -> List.of("run say hi", "run teleport " + PIG + " ~ ~ ~ ~ ~", "run data get storage asked:box n"); case "teleport" -> List.of("~ ~1 ~", FOE); case "msg" -> List.of("@s hello", FOE + " hello"); case "experience" -> List.of("add @s 3", "query @s levels"); case "teammsg" -> List.of("hello"); default -> List.of(); };
    }
    static void walk(CommandNode<CommandSourceStack> node, String so_far, List<CommandNode<CommandSourceStack>> down) throws Exception {
        for (var child : node.getChildren()) {
            String at = so_far + (so_far.isEmpty() ? "" : " ") + (child instanceof LiteralCommandNode ? child.getName() : "<" + child.getName() + ">");
            var path = new ArrayList<>(down); path.add(child);
            if (child.getCommand() != null) way(at, path, List.of());
            if (child.getRedirect() != null) way(at + " ...", path, tails(child.getRedirect()));
            else if (!down.contains(child)) walk(child, at, path);
        }
    }
    static String only;
    static void way(String way, List<CommandNode<CommandSourceStack>> path, List<String> tails) throws Exception {
        if (only != null && !way.matches(only)) return;
        var nobody = server.createCommandSourceStack();
        int may = 0; for (; may < 5; may++) { var as = nobody.withPermission(may); if (path.stream().allMatch(n -> n.canUse(as))) break; }
        Scene.question("command/" + way.replace(' ', '~'), "asked=may", "from=" + (may == 5 ? "never" : "" + may));
        for (String run : filled(way, tails)) ask(way, run);
    }

    /** A valid table with no pools clears occupied slots when a count is given. A missing table cannot. */
    static void emptyTables() throws Exception {
        var data = Vanilla.server.reloadableRegistries();
        var way = "loot replace block <targetPos> <slot> <count> loot <loot_table>";
        for (var id : new TreeSet<>(data.getKeys(Registries.LOOT_TABLE))) {
            var table = data.getLootTable(ResourceKey.create(Registries.LOOT_TABLE, id));
            if (!((List<?>) Vanilla.get(LootTable.class, table, "pools")).isEmpty()) continue;
            for (int n : List.of(1, 2)) {
                AskCommands.ask(way + "+loot-table/" + id.getPath(), "loot replace block " + AskCommands.CHEST + " container.0 " + n + " loot " + id);
            }
        }
    }

    /** Keeps how the world is, to put it back so. */
    static void start() throws Exception {
        rules = level.getGameRules().createTag(); border = new CompoundTag(); level.getWorldBorder().createSettings().write(border); packs = List.copyOf(server.getPackRepository().getSelectedIds());
        ready();
    }
    /** Vanilla's own library has no function in it, and cannot be added to. */
    static void loosen() { Vanilla.set(ServerFunctionLibrary.class, library(), "functions", new HashMap<>()); Vanilla.set(ServerFunctionLibrary.class, library(), "tags", new HashMap<>()); }
    /** Lets functions be added, and says packets byte for byte. */
    static void ready() {
        loosen();
        wire = GameProtocols.CLIENTBOUND_TEMPLATE.bind(RegistryFriendlyByteBuf.decorator(Vanilla.registries));
    }
    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        level = AskMobs.level = Scene.level; server = Vanilla.server;
        Watch.times = 2; only = System.getProperty("only");
        String family = "commands" + (System.getProperty("part") == null ? "" : "-" + System.getProperty("part")); Scene.open(family, args[0]);
        start();
        Watch.deep = true;
        new Scene().fill(-4, -1, -4, 4, -1, 4, Blocks.STONE.defaultBlockState()).lay();
        undo();
        // Vanilla writes each command down in its log, which takes longer than the command.
        var quiet = org.apache.logging.log4j.Level.OFF; org.apache.logging.log4j.core.config.Configurator.setRootLevel(quiet);
        if (!family.equals("commands-empty")) walk(server.getCommands().getDispatcher().getRoot(), "", List.of());
        if (family.equals("commands-empty") || family.equals("commands") && only == null) emptyTables();
        org.apache.logging.log4j.core.config.Configurator.setRootLevel(org.apache.logging.log4j.Level.INFO);
        fails.removeAll(works);
        System.out.println("no value for: " + unknown);
        System.out.println("never works: " + String.join(" | ", fails));
        Watch.refused.forEach((k, n) -> System.out.println("vanilla cannot: " + n + "x " + k));
        System.out.println(Watch.unsteady + " values hang on dice no seed reaches");
        Scene.close(family);
        Runtime.getRuntime().halt(0);
    }
}
