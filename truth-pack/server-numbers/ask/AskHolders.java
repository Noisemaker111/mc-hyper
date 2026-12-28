import java.nio.file.Path;
import java.util.*;
import java.util.function.Consumer;
import java.util.stream.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.nbt.*;
import net.minecraft.server.level.*;
import net.minecraft.world.Container;
import net.minecraft.world.WorldlyContainer;
import net.minecraft.world.entity.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.entity.*;
import net.minecraft.world.level.block.state.BlockState;

/** What blocks that hold something keep, and what they do by themselves as time goes by. The block stands in the middle, is read from
 *  `holds` (as it is saved, a space written `%20`), and then its own tick is run `ticks` times, a player `near` blocks off:
 *  `Q block-entity-tick/<kind>~<block> state=<n> seed=<n> near=<n> holds=<saved> ticks=<n>`. `ticks=0`: what it is saved as, what a client
 *  is told of it, and which of its places take and give what, from each side. */
final class AskHolders {
    static ServerLevel level;
    static BlockPos AT;
    static String word(String s) { return s.replace("%", "%25").replace(" ", "%20"); }

    /** Contents by kind; none: only as it is new. Every one is asked of every block of the kind. */
    static final Map<String, String[]> HOLDS = new LinkedHashMap<>();
    static final Map<String, int[]> TICKS = new HashMap<>();
    static void put(String kinds, int[] ticks, String... holds) { for (String k : kinds.split(" ")) { HOLDS.put(k, holds); TICKS.put(k, ticks); } }
    static String oven(String raw, String fuel, String more) { return "{Items:[{Slot:0b,id:\"" + raw + "\",count:3}" + (fuel.isEmpty() ? "" : ",{Slot:1b,id:\"" + fuel + "\",count:2}") + "]" + more + "}"; }
    static {
        int[] none = {}, some = { 1, 20, 200 }, few = { 1, 20 };
        String stock = "{Items:[{Slot:0b,id:\"diamond\",count:3},{Slot:2b,id:\"iron_sword\",count:1,components:{\"minecraft:damage\":5}}],CustomName:'\"Mine\"'}", table = "{LootTable:\"chests/simple_dungeon\",LootTableSeed:7L}", lock = "{Lock:\"key\"}";
        put("chest trapped_chest barrel dispenser dropper", none, stock, table, lock);
        put("shulker_box", new int[] { 1, 12 }, stock, table, lock);
        put("banner", none, "{CustomName:'\"Mine\"',patterns:[{pattern:\"creeper\",color:\"red\"},{pattern:\"border\",color:\"blue\"}]}");
        put("bed comparator end_portal", none, "{OutputSignal:7}");
        put("brushable_block", none, "{item:{id:\"diamond\",count:1},hit_direction:2}", "{LootTable:\"archaeology/desert_well\",LootTableSeed:7L}");
        put("chiseled_bookshelf", none, "{Items:[{Slot:0b,id:\"book\",count:1},{Slot:4b,id:\"enchanted_book\",count:1}],last_interacted_slot:4}");
        put("command_block", none, "{Command:\"say hi\",auto:1b,powered:0b,TrackOutput:0b,SuccessCount:3,CustomName:'\"Mine\"'}");
        put("decorated_pot", none, "{sherds:[\"angler_pottery_sherd\",\"brick\",\"brick\",\"heart_pottery_sherd\"],item:{id:\"diamond\",count:3}}", "{LootTable:\"pots/trial_chambers/corridor\",LootTableSeed:7L}");
        put("enchanting_table ender_chest", none, "{CustomName:'\"Mine\"'}");
        put("jigsaw", none, "{name:\"a:b\",target:\"c:d\",pool:\"village/plains/houses\",final_state:\"stone\",joint:\"aligned\",placement_priority:3,selection_priority:4}");
        put("structure_block", none, "{name:\"igloo/top\",author:\"me\",posX:1,posY:2,posZ:3,sizeX:4,sizeY:99,sizeZ:6,rotation:\"CLOCKWISE_90\",mirror:\"FRONT_BACK\",mode:\"LOAD\",integrity:0.5f,seed:7L,ignoreEntities:0b,powered:1b}");
        put("jukebox", none, "{RecordItem:{id:\"music_disc_cat\",count:1},ticks_since_song_started:100L}", "{RecordItem:{id:\"stone\",count:1}}");
        put("lectern", none, "{Book:{id:\"written_book\",count:1,components:{\"minecraft:written_book_content\":{title:\"T\",author:\"me\",pages:['\"a\"','\"b\"','\"c\"']}}},Page:2}", "{Book:{id:\"writable_book\",count:1},Page:5}");
        put("skull", none, "{note_block_sound:\"block.anvil.land\",custom_name:'\"Head\"',profile:{name:\"hero\"}}");
        put("sign hanging_sign", few, "{is_waxed:1b,front_text:{messages:['\"a\"','\"b\"','\"\"','{\"text\":\"c\",\"color\":\"red\"}'],color:\"blue\",has_glowing_text:1b}}");
        put("furnace", some, oven("raw_iron", "coal", ""), oven("raw_iron", "", ""), oven("raw_iron", "", ",BurnTime:30s,CookTime:195s,CookTimeTotal:200s"), oven("wet_sponge", "bucket", ",BurnTime:5s,CookTime:199s,CookTimeTotal:200s"), oven("stick", "coal", ""), oven("potato", "lava_bucket", ""), oven("raw_iron", "bamboo", ""), "{Items:[{Slot:0b,id:\"raw_iron\",count:3},{Slot:1b,id:\"coal\",count:2},{Slot:2b,id:\"iron_ingot\",count:64}]}", "{Items:[{Slot:0b,id:\"raw_iron\",count:3},{Slot:1b,id:\"coal\",count:2},{Slot:2b,id:\"stone\",count:1}]}", "{Items:[{Slot:0b,id:\"raw_iron\",count:3}],CookTime:50s,CookTimeTotal:200s}");
        put("blast_furnace", some, oven("raw_iron", "coal", ""), oven("potato", "coal", ""), oven("raw_gold", "", ",BurnTime:30s,CookTime:95s,CookTimeTotal:100s"));
        put("smoker", some, oven("potato", "coal", ""), oven("raw_iron", "coal", ""), oven("beef", "", ",BurnTime:30s,CookTime:95s,CookTimeTotal:100s"));
        String bottles = "{Slot:0b,id:\"potion\",count:1,components:{\"minecraft:potion_contents\":{potion:\"water\"}}},{Slot:2b,id:\"potion\",count:1,components:{\"minecraft:potion_contents\":{potion:\"awkward\"}}}";
        put("brewing_stand", new int[] { 1, 20, 400 }, "{Items:[" + bottles + ",{Slot:3b,id:\"nether_wart\",count:2},{Slot:4b,id:\"blaze_powder\",count:1}]}", "{Items:[" + bottles + ",{Slot:3b,id:\"nether_wart\",count:2}]}", "{Items:[" + bottles + ",{Slot:3b,id:\"dragon_breath\",count:1}],Fuel:3b,BrewTime:2s}", "{Items:[" + bottles + ",{Slot:3b,id:\"sugar\",count:1}],Fuel:3b,BrewTime:1s}", "{Items:[" + bottles + ",{Slot:3b,id:\"stone\",count:1}],Fuel:3b,BrewTime:50s}", "{Items:[" + bottles + "],Fuel:3b,BrewTime:50s}");
        put("hopper", new int[] { 1, 8, 9, 60 }, "{Items:[{Slot:0b,id:\"diamond\",count:3},{Slot:3b,id:\"apple\",count:2}],TransferCooldown:0}", "{Items:[{Slot:0b,id:\"diamond\",count:3}],TransferCooldown:5}", "{Items:[],TransferCooldown:-1}", "{Items:[{Slot:0b,id:\"stone\",count:64},{Slot:1b,id:\"stone\",count:64},{Slot:2b,id:\"stone\",count:64},{Slot:3b,id:\"stone\",count:64},{Slot:4b,id:\"stone\",count:63}]}");
        put("campfire", new int[] { 1, 20, 100 }, "{Items:[{Slot:0b,id:\"beef\",count:1},{Slot:2b,id:\"potato\",count:1}],CookingTimes:[I;0,0,550,0],CookingTotalTimes:[I;600,600,600,600]}", "{Items:[{Slot:1b,id:\"cod\",count:1}],CookingTimes:[I;0,10,0,0],CookingTotalTimes:[I;600,600,600,600]}");
        String bee = "entity_data:{id:\"bee\",HasNectar:1b},", idle = "entity_data:{id:\"bee\"},";
        put("beehive", some, "{bees:[{" + bee + "ticks_in_hive:2399,min_ticks_in_hive:2400},{" + idle + "ticks_in_hive:0,min_ticks_in_hive:600}]}", "{bees:[{" + idle + "ticks_in_hive:595,min_ticks_in_hive:600}],flower_pos:[I;18,200,18]}", "{bees:[{" + bee + "ticks_in_hive:0,min_ticks_in_hive:2400},{" + bee + "ticks_in_hive:0,min_ticks_in_hive:2400},{" + bee + "ticks_in_hive:0,min_ticks_in_hive:2400}]}");
        put("beacon", new int[] { 1, 80, 200 }, "{primary_effect:\"speed\",Levels:1}", "{primary_effect:\"strength\",secondary_effect:\"regeneration\"}", "{primary_effect:\"haste\",secondary_effect:\"haste\"}", "{primary_effect:\"poison\"}");
        put("bell", new int[] { 1, 45, 60 }, "ring");
        put("calibrated_sculk_sensor sculk_sensor", new int[] { 1, 10, 40 }, "{last_vibration_frequency:5}", "hears");
        put("sculk_shrieker", new int[] { 1, 90 }, "{warning_level:3}", "hears");
        put("sculk_catalyst", new int[] { 1, 20, 100 }, "{cursors:[{pos:[I;16,199,16],charge:20,decay_delay:0,update_delay:0}]}", "{cursors:[{pos:[I;17,199,15],charge:500,decay_delay:1,update_delay:1}]}");
        put("conduit", new int[] { 1, 40, 80, 200 }, "{}", "framed", "ringed");
        put("crafter", new int[] { 1, 7 }, "{crafting_ticks_remaining:6,Items:[{Slot:0b,id:\"oak_log\",count:3}],triggered:1}", "{disabled_slots:[I;0,4],Items:[{Slot:1b,id:\"stone\",count:2}]}");
        put("daylight_detector", few, "{}", "night");
        put("end_gateway", new int[] { 1, 21, 201 }, "{Age:199L}", "{Age:100L,exit_portal:[I;18,200,18],ExactTeleport:1b}", "{Age:2399L}");
        put("mob_spawner", new int[] { 1, 20, 100 }, "{Delay:1s,SpawnData:{entity:{id:\"zombie\"}},MinSpawnDelay:200s,MaxSpawnDelay:800s,SpawnCount:4s,MaxNearbyEntities:6s,RequiredPlayerRange:16s,SpawnRange:4s}", "{Delay:0s,SpawnData:{entity:{id:\"cow\"}},MinSpawnDelay:10s,MaxSpawnDelay:20s,SpawnCount:2s,SpawnPotentials:[{weight:1,data:{entity:{id:\"pig\"}}},{weight:3,data:{entity:{id:\"zombie\"},custom_spawn_rules:{block_light_limit:15,sky_light_limit:15}}}]}", "{Delay:-1s}", "{Delay:3s,SpawnData:{entity:{id:\"creeper\"}}}");
        put("trial_spawner", new int[] { 1, 45, 120 }, "{spawn_data:{entity:{id:\"zombie\"}}}", "{normal_config:{spawn_potentials:[{weight:1,data:{entity:{id:\"husk\"}}}],total_mobs:2f,simultaneous_mobs:1f,ticks_between_spawn:10},required_player_range:14}");
        put("vault", new int[] { 1, 20, 60 }, "{config:{loot_table:\"chests/trial_chambers/reward\",key_item:{id:\"trial_key\",count:1}}}", "{server_data:{items_to_eject:[{id:\"diamond\",count:1},{id:\"apple\",count:2}],total_ejections_needed:2,state_updating_resumes_at:0L}}");
        put("piston", new int[] { 1, 2, 3, 4 }, "{blockState:{Name:\"stone\"},facing:5,progress:0f,extending:1b,source:0b}", "{blockState:{Name:\"slime_block\"},facing:1,progress:0f,extending:1b,source:0b}", "{blockState:{Name:\"piston_head\",Properties:{facing:\"north\",type:\"normal\",short:\"false\"}},facing:2,progress:0.5f,extending:0b,source:1b}", "{blockState:{Name:\"honey_block\"},facing:2,progress:0f,extending:1b,source:0b}");
    }
    /** What else has to stand there. */
    static List<Scene> scenes(String kind, BlockState s) {
        BlockState stone = Blocks.STONE.defaultBlockState(), water = Blocks.WATER.defaultBlockState();
        java.util.function.Supplier<Scene> floor = () -> new Scene().fill(-4, -2, -4, 4, -1, 4, stone);
        var out = new ArrayList<Scene>();
        switch (kind) {
            case "hopper" -> { for (Direction d : List.of(Direction.DOWN, Direction.EAST)) for (Block b : List.of(Blocks.CHEST, Blocks.FURNACE, Blocks.COMPOSTER, Blocks.STONE)) out.add(floor.get().put(d.getStepX(), d.getStepY(), 0, b.defaultBlockState()).put(0, 1, 0, Blocks.BARREL.defaultBlockState()).put(0, 0, 0, s.setValue(HopperBlock.FACING, d))); out.add(floor.get().put(0, 0, 0, s.setValue(HopperBlock.ENABLED, false))); }
            case "campfire" -> { out.add(floor.get().put(0, 0, 0, s)); out.add(floor.get().put(0, 0, 0, s.setValue(CampfireBlock.LIT, false))); }
            case "beacon" -> { for (int n = 0; n < 3; n++) { var c = new Scene().fill(-6, -6, -6, 6, -5, 6, stone); for (int l = 1; l <= (n == 2 ? 4 : n); l++) c.fill(-l, -l, -l, l, -l, l, (l == 1 ? Blocks.DIAMOND_BLOCK : Blocks.IRON_BLOCK).defaultBlockState()); out.add(c.put(0, 0, 0, s)); } out.add(new Scene().fill(-1, -1, -1, 1, -1, 1, Blocks.GOLD_BLOCK.defaultBlockState()).put(0, 0, 0, s).put(0, 3, 0, Blocks.RED_STAINED_GLASS.defaultBlockState()).put(0, 5, 0, Blocks.BLUE_STAINED_GLASS.defaultBlockState())); out.add(new Scene().fill(-1, -1, -1, 1, -1, 1, Blocks.GOLD_BLOCK.defaultBlockState()).put(0, 0, 0, s).put(0, 3, 0, stone)); }
            case "conduit" -> { BlockState p = Blocks.PRISMARINE.defaultBlockState(); out.add(floor.get().fill(-4, 0, -4, 4, 5, 4, water).put(0, 2, 0, s)); var ring = new Scene().fill(-4, -4, -4, 4, 4, 4, water); for (int a = -2; a <= 2; a++) for (int b : new int[] { -2, 2 }) ring.put(a, 0, b, p).put(b, 0, a, p).put(a, b, 0, p).put(b, a, 0, p); out.add(ring.put(0, 0, 0, s)); var all = new Scene().fill(-4, -4, -4, 4, 4, 4, water); for (int a = -2; a <= 2; a++) for (int b : new int[] { -2, 2 }) all.put(a, 0, b, p).put(b, 0, a, p).put(a, b, 0, p).put(b, a, 0, p).put(0, a, b, p).put(0, b, a, p); out.add(all.put(0, 0, 0, s)); }
            case "sculk_catalyst" -> out.add(new Scene().fill(-4, -2, -4, 4, -1, 4, Blocks.GRASS_BLOCK.defaultBlockState()).put(0, 0, 0, s));
            case "mob_spawner" -> { out.add(floor.get().put(0, 0, 0, s)); out.add(new Scene().fill(-6, -1, -6, 6, 4, 6, stone).fill(-5, 0, -5, 5, 3, 5, Blocks.AIR.defaultBlockState()).put(0, 0, 0, s)); }
            case "piston" -> { out.add(floor.get().put(0, 0, 0, s)); }
            case "crafter" -> { out.add(floor.get().put(0, 0, 0, s)); out.add(floor.get().put(0, 0, 0, s.setValue(CrafterBlock.CRAFTING, true))); }
            case "beehive" -> { for (int honey : new int[] { 0, 4 }) out.add(floor.get().put(2, 0, 2, Blocks.POPPY.defaultBlockState()).put(0, 1, 0, s.setValue(BeehiveBlock.HONEY_LEVEL, honey))); out.add(floor.get().put(0, 1, 0, s).put(0, 1, -1, stone)); }
            default -> out.add(floor.get().put(0, 0, 0, s));
        }
        return out;
    }

    static void arrange(BlockEntity b, String holds, int near) throws Exception {
        if (holds.startsWith("{")) { var tag = TagParser.parseTag(holds); b.loadWithComponents(tag, Vanilla.registries); b.setChanged(); }
        if (holds.equals("ring")) ((BellBlockEntity) b).onHit(Direction.NORTH);
        level.setDayTime(holds.equals("night") ? 18000 : 6000); level.updateSkyBrightness();
    }
    @SuppressWarnings("unchecked") static <T extends BlockEntity> void tick(T b) {
        BlockState s = level.getBlockState(b.getBlockPos());
        if (!(s.getBlock() instanceof EntityBlock e)) return;
        var way = (BlockEntityTicker<T>) e.getTicker(level, s, (BlockEntityType<T>) b.getType());
        if (way != null) way.tick(level, b.getBlockPos(), s, b);
    }
    static void ask(String thing, BlockPos at, BlockState s, String holds, int ticks, int near, long seed) throws Exception {
        String said = Watch.thrice(thing, () -> {
            try {
                var p = (ServerPlayer) AskMobs.make(EntityType.PLAYER, seed, near, 0);
                level.getBlockEntity(at);
                var data = (net.minecraft.world.level.storage.PrimaryLevelData) Vanilla.server.getWorldData(); data.setGameTime(1000);
                BlockEntity b = level.getBlockEntity(at);
                arrange(b, holds, near);
                level.getChunkAt(at).setUnsaved(true);
                AskMobs.dice(p, seed);
                Watch.start(p);
                if (holds.equals("hears")) level.gameEvent(p, net.minecraft.world.level.gameevent.GameEvent.STEP, at.offset(2, 0, 0));
                for (int n = 0; n < ticks; n++) {
                    data.setGameTime(1001 + n);
                    BlockEntity now = level.getBlockEntity(at);
                    if (now == null) break;
                    tick(now);
                }
                return Watch.seen(p, null);
            } finally { again(); }
        });
        if (said != null) Scene.question(thing, "state=" + Scene.id(s) + " seed=" + seed + " near=" + near + " holds=" + word(holds) + " ticks=" + ticks, said);
    }
    static void again() {
        var held = new ArrayList<BlockPos>();
        for (int c = 0; c < 4; c++) held.addAll(level.getChunk(c & 1, c >> 1).getBlockEntities().keySet());
        for (BlockPos at : held) level.removeBlockEntity(at);
        AskMobs.clean();
        for (BlockPos at : held) level.getBlockEntity(at);
    }
    static void keeps(String thing, BlockPos at, BlockState s, String holds) throws Exception {
        String said = Watch.thrice(thing, () -> {
            try {
                BlockEntity b = level.getBlockEntity(at);
                arrange(b, holds, 0);
                var out = new TreeMap<String, String>();
                Watch.flat("saved", b.saveCustomOnly(Vanilla.registries), out);
                Watch.flat("told", b.getUpdateTag(Vanilla.registries), out);
                out.put("tells", "" + (b.getUpdatePacket() != null));
                if (b instanceof Container c) {
                    out.put("places", "" + c.getContainerSize()); out.put("most", "" + c.getMaxStackSize());
                    var takes = new ArrayList<String>();
                    for (String i : List.of("diamond", "coal", "bucket", "potion", "blaze_powder", "nether_wart", "raw_iron", "shulker_box", "book", "written_book", "music_disc_cat", "lava_bucket")) takes.add(i + ":" + IntStream.range(0, c.getContainerSize()).mapToObj(n -> c.canPlaceItem(n, AskLoot.item(i)) ? "1" : "0").collect(Collectors.joining()));
                    out.put("takes", String.join(",", takes));
                    if (c instanceof WorldlyContainer w) for (Direction d : Direction.values()) { int[] by = w.getSlotsForFace(d); out.put("side-" + d.getName(), Arrays.stream(by).mapToObj(n -> n + (w.canPlaceItemThroughFace(n, AskLoot.item("coal"), d) ? "+" : "") + (w.canTakeItemThroughFace(n, AskLoot.item("bucket"), d) ? "-" : "")).collect(Collectors.joining(","))); }
                }
                return out;
            } finally { again(); }
        });
        if (said != null) Scene.question(thing, "state=" + Scene.id(s) + " holds=" + word(holds) + " ticks=0", said);
    }

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        level = AskMobs.level = AskItems.level = Scene.level; AT = Scene.MID;
        Scene.open("holders", args[0]);
        Scene.flat(6, 12); Scene.lights = false;
        Watch.deep = true;
        Watch.listen();
        for (var h : BuiltInRegistries.BLOCK_ENTITY_TYPE.holders().sorted(Comparator.comparing(k -> k.key().location().getPath())).toList()) {
            var t = h.value(); String kind = h.key().location().getPath();
            for (Block b : BuiltInRegistries.BLOCK) {
                BlockState s = b.defaultBlockState();
                if (!t.isValid(s)) continue;
                String[] holds = HOLDS.get(kind);
                if (holds == null) { System.out.println("nothing to put in " + kind); holds = new String[0]; }
                boolean ticks = ((EntityBlock) b).getTicker(level, s, (BlockEntityType) t) != null;
                String thing = (ticks ? "block-entity-tick/" : "block-entity/") + kind + "~" + BuiltInRegistries.BLOCK.getKey(b).getPath();
                int nth = 0;
                for (Scene c : scenes(kind, s)) {
                    c.lay(); if (kind.equals("daylight_detector") || kind.equals("mob_spawner") || kind.equals("beacon")) Scene.settle();
                    BlockPos at = AT; for (BlockPos p : List.of(AT, AT.above(), AT.above(2))) if (level.getBlockState(p).is(b)) { at = p; break; }
                    BlockState stands = level.getBlockState(at);
                    if (nth++ == 0) { keeps(thing, at, stands, "{}"); for (String k : holds) if (k.startsWith("{") && !k.equals("{}")) keeps(thing, at, stands, k); }
                    if (!ticks) continue;
                    // A shut box or a blank sign waits for somebody: one of each is enough of what never comes.
                    for (String k : holds) for (int n : TICKS.get(kind)) for (int near : kind.equals("mob_spawner") || kind.equals("vault") || kind.equals("trial_spawner") || kind.equals("beacon") ? new int[] { 3, 30 } : new int[] { 3 }) for (int d = 0; d < (kind.equals("mob_spawner") || kind.equals("beehive") || kind.equals("sculk_catalyst") ? 2 : 1); d++) ask(thing, at, stands, k, n, near, Scene.seed(d));
                }
            }
        }
        Watch.refused.forEach((k, n) -> System.out.println("vanilla cannot: " + n + "x " + k));
        System.out.println(Watch.unsteady + " values hang on dice no seed reaches");
        Scene.close("holders");
        Runtime.getRuntime().halt(0);
    }
}
