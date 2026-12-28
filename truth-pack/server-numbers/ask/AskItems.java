import java.nio.file.Path;
import java.util.*;
import java.util.stream.*;
import net.minecraft.core.*;
import net.minecraft.core.component.*;
import net.minecraft.core.registries.*;
import net.minecraft.nbt.*;
import net.minecraft.server.level.*;
import net.minecraft.world.*;
import net.minecraft.world.effect.*;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.inventory.*;
import net.minecraft.world.item.*;
import net.minecraft.world.item.component.*;
import net.minecraft.world.item.enchantment.Enchantment;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.entity.AbstractFurnaceBlockEntity;
import net.minecraft.world.phys.Vec3;

/** What every item is, and what each method of its own does: used in the air, eaten, let go of, swung, carried, stacked, thrown by a dispenser, burnt.
 *  `Q item-<method>/<item> seed=<n> name=value …`: a player in the middle holds it, or a stack of it lies there. */
final class AskItems {
    static ServerLevel level;
    static Item item;
    static String name;

    interface Do { Object of(ServerPlayer p, ItemStack held) throws Exception; }
    static ServerPlayer hero;
    /** The one who acts: on the ground in the middle, half fed and half well, with these in hand. */
    static ServerPlayer hero(long seed, ItemStack held) {
        // Nobody has earned anything yet: an advancement and what it gives come once.
        var kept = (Map<?, ?>) Vanilla.get(net.minecraft.server.players.PlayerList.class, Vanilla.server.getPlayerList(), "advancements");
        kept.values().removeIf(one -> ((Map<?, net.minecraft.advancements.AdvancementProgress>) Vanilla.get(net.minecraft.server.PlayerAdvancements.class, one, "progress")).values().stream().anyMatch(net.minecraft.advancements.AdvancementProgress::hasProgress));
        hero = (ServerPlayer) AskMobs.make(EntityType.PLAYER, seed, 0, 0);
        hero.getFoodData().setFoodLevel(10); hero.getFoodData().setSaturation(2); hero.setHealth(10);
        hero.setItemInHand(InteractionHand.MAIN_HAND, held);
        return hero;
    }
    static String result(Object back) {
        if (back instanceof InteractionResultHolder<?> r) return r.getResult() + (r.getObject() instanceof ItemStack s ? "," + Watch.stack(s) : "");
        if (back instanceof ItemStack s) return Watch.stack(s);
        return String.valueOf(back);
    }
    static boolean has(String method) { return Vanilla.owner(item.getClass(), Item.class, method) != null; }
    static void ask(String method, String told, int seeds, java.util.function.Supplier<ItemStack> of, java.util.function.Consumer<ServerPlayer> first, java.util.function.Function<ServerPlayer, Entity> other, Do act) throws Exception {
        var had = new HashSet<String>();
        for (int n = 0, kept = 0; n < (seeds > 1 ? 16 : 1) && kept < seeds; n++) {
            long seed = Scene.seed(n);
            String said = Watch.thrice("item " + method, () -> {
                try {
                    ItemStack held = of.get();
                    var p = hero(seed, held);
                    first.accept(p);
                    Entity o = other == null ? null : other.apply(p);
                    AskMobs.dice(p, seed);
                    Watch.start(p, o);
                    Object back = act.of(p, held);
                    var seen = Watch.seen(p, back == null ? null : result(back));
                    // What is hatched says something or nothing by dice of its own.
                    if (item instanceof SpawnEggItem) seen.put("heard", "?");
                    return seen;
                } finally { AskMobs.clean(); }
            });
            if (said == null) return;
            if (!had.add(said)) continue;
            kept++;
            Scene.question((method.isEmpty() ? "item/" : "item-" + method + "/") + name, "seed=" + seed + (told.isEmpty() ? "" : " " + told), said);
        }
    }
    static ItemStack one(int n) { return new ItemStack(item, Math.min(n, item.getDefaultMaxStackSize())); }
    static Entity target(String kind) { return AskMobs.helper(EntityType.byString(kind).orElseThrow(), 0, 1.5); }

    // ---- what it is ----

    static String facts() {
        var out = new TreeMap<String, String>();
        var s = new ItemStack(item);
        Tag all = DataComponentMap.CODEC.encodeStart(Vanilla.registries.createSerializationContext(NbtOps.INSTANCE), s.getComponents()).getOrThrow();
        Watch.flat("", all, out);
        Integer burns = AbstractFurnaceBlockEntity.getFuel().get(item);
        if (burns != null) out.put("burns", "" + burns);
        if (ComposterBlock.COMPOSTABLES.containsKey(item)) out.put("composts", Watch.number(ComposterBlock.COMPOSTABLES.getFloat(item)));
        if (item.hasCraftingRemainingItem()) out.put("leaves", BuiltInRegistries.ITEM.getKey(item.getCraftingRemainingItem()).getPath());
        out.put("used-as", item.getUseAnimation(s).name().toLowerCase(Locale.ROOT)); out.put("used-for", "" + item.getUseDuration(s, null));
        if (item.getEnchantmentValue() > 0) out.put("enchants-by", "" + item.getEnchantmentValue());
        if (!item.canFitInsideContainerItems()) out.put("no-box", "1");
        if (item instanceof Equipable e) { out.put("worn-on", e.getEquipmentSlot().getName()); out.put("worn-sound", Watch.sound(e.getEquipSound().value())); }
        String mends = s.isDamageableItem() ? BuiltInRegistries.ITEM.stream().filter(i -> item.isValidRepairItem(s, new ItemStack(i))).map(i -> BuiltInRegistries.ITEM.getKey(i).getPath()).collect(Collectors.joining(",")) : "";
        if (!mends.isEmpty()) out.put("mended-with", mends);
        return Watch.line(out);
    }
    static List<Holder.Reference<Enchantment>> spells() { return Vanilla.registries.registryOrThrow(Registries.ENCHANTMENT).holders().sorted(Comparator.comparing(h -> h.key().location().toString())).toList(); }

    static void whatItIs() throws Exception {
        Scene.question("item/" + name, "", facts());
        var s = new ItemStack(item);
        String takes = spells().stream().filter(h -> h.value().canEnchant(s)).map(h -> h.key().location().getPath()).collect(Collectors.joining(",")), table = spells().stream().filter(h -> h.value().isPrimaryItem(s)).map(h -> h.key().location().getPath()).collect(Collectors.joining(","));
        if (!takes.isEmpty() || !table.isEmpty()) Scene.question("item/" + name, "asked=enchantments", "takes=" + takes + " at-table=" + table);
        if (s.has(DataComponents.TOOL)) {
            var by = new TreeMap<String, List<String>>();
            for (Block b : BuiltInRegistries.BLOCK) { var st = b.defaultBlockState(); by.computeIfAbsent(Watch.number(item.getDestroySpeed(s, st)) + (item.isCorrectToolForDrops(s, st) ? "+" : ""), k -> new ArrayList<>()).add(Scene.name(b)); }
            by.remove("1");
            // The speed it breaks each block at, `+` where the block then drops something it would not without a tool.
            Scene.question("item/" + name, "asked=breaks", by.entrySet().stream().map(e -> e.getKey() + "=" + String.join(",", e.getValue())).collect(Collectors.joining(" ")));
        }
        if (s.has(DataComponents.FOOD)) ask("", "eaten=1", 3, () -> one(3), p -> {}, null, (p, h) -> h.finishUsingItem(level, p));
        if (s.has(DataComponents.FOOD)) ask("", "used=1", 1, () -> one(3), p -> {}, null, (p, h) -> h.use(level, p, InteractionHand.MAIN_HAND));
        if (s.has(DataComponents.FOOD)) ask("", "used=1 fed=20", 1, () -> one(3), p -> p.getFoodData().setFoodLevel(20), null, (p, h) -> h.use(level, p, InteractionHand.MAIN_HAND));
    }

    // ---- what it does ----

    static void look(ServerPlayer p, float yaw, float pitch) { p.setYRot(yaw); p.setYHeadRot(yaw); p.setXRot(pitch); }
    static void give(ServerPlayer p, String... all) { for (int n = 0; n < all.length; n++) { var s = AskLoot.item(all[n]); s.setCount(Math.min(5, s.getMaxStackSize())); p.getInventory().setItem(9 + n, s); } }

    static void uses(String where) throws Exception {
        if (!has("use")) return;
        for (float pitch : where.equals("ground") ? new float[] { 60, 0, -90 } : new float[] { 60 })
            ask("use", "looks=0," + (int) pitch + " in=" + where, item instanceof SpawnEggItem ? 1 : 2, () -> one(3), p -> look(p, 0, pitch), null, (p, h) -> h.use(level, p, InteractionHand.MAIN_HAND));
        if (!where.equals("ground")) return;
        ask("use", "looks=0,60 sneaks=1", 1, () -> one(3), p -> { look(p, 0, 60); p.setShiftKeyDown(true); }, null, (p, h) -> h.use(level, p, InteractionHand.MAIN_HAND));
        if (item instanceof ProjectileWeaponItem) ask("use", "looks=0,0 has=arrow", 1, () -> one(1), p -> give(p, "arrow"), null, (p, h) -> h.use(level, p, InteractionHand.MAIN_HAND));
        if (item instanceof ProjectileWeaponItem) ask("use", "looks=0,0 has=arrow charged=1", 2, () -> { var s = one(1); s.set(DataComponents.CHARGED_PROJECTILES, ChargedProjectiles.of(new ItemStack(Items.ARROW))); return s; }, p -> {}, null, (p, h) -> h.use(level, p, InteractionHand.MAIN_HAND));
        if (item instanceof FishingRodItem) ask("use", "looks=0,0 twice=1", 1, () -> one(1), p -> {}, null, (p, h) -> { h.use(level, p, InteractionHand.MAIN_HAND); return h.use(level, p, InteractionHand.MAIN_HAND); });
        if (item instanceof ArmorItem || item instanceof ElytraItem) ask("use", "looks=0,0 wears=leather", 1, () -> one(1), p -> { p.setItemSlot(EquipmentSlot.HEAD, AskLoot.item("leather_helmet")); p.setItemSlot(EquipmentSlot.CHEST, AskLoot.item("leather_chestplate")); p.setItemSlot(EquipmentSlot.LEGS, AskLoot.item("leather_leggings")); p.setItemSlot(EquipmentSlot.FEET, AskLoot.item("leather_boots")); }, null, (p, h) -> h.use(level, p, InteractionHand.MAIN_HAND));
        if (item instanceof TridentItem) ask("use", "looks=0,0 riptide=1", 1, () -> AskLoot.item("trident+riptide:1"), p -> {}, null, (p, h) -> h.use(level, p, InteractionHand.MAIN_HAND));
        if (item instanceof FireworkRocketItem) ask("use", "looks=0,0 flies=1", 1, () -> one(3), p -> p.startFallFlying(), null, (p, h) -> h.use(level, p, InteractionHand.MAIN_HAND));
        if (item instanceof FoodOnAStickItem<?>) for (String mount : List.of("pig", "strider")) ask("use", "rides=" + mount, 1, () -> one(1), p -> {}, p -> { var m = (Mob) AskMobs.helper(EntityType.byString(mount).orElseThrow(), 0, 0); m.setNoAi(false); ((net.minecraft.world.entity.Saddleable) m).equipSaddle(new ItemStack(Items.SADDLE), null); p.startRiding(m, true); return m; }, (p, h) -> h.use(level, p, InteractionHand.MAIN_HAND));
    }

    static void rest() throws Exception {
        if (has("finishUsingItem")) for (boolean ill : new boolean[] { false, true }) ask("finishUsingItem", ill ? "effects=poison:0,speed:1" : "", 2, () -> { var s = one(3); if (item instanceof PotionItem) s.set(DataComponents.POTION_CONTENTS, new net.minecraft.world.item.alchemy.PotionContents(net.minecraft.world.item.alchemy.Potions.SWIFTNESS)); if (item instanceof SuspiciousStewItem) s.set(DataComponents.SUSPICIOUS_STEW_EFFECTS, new SuspiciousStewEffects(List.of(new SuspiciousStewEffects.Entry(MobEffects.BLINDNESS, 160)))); return s; },
            p -> { if (ill) { p.addEffect(new MobEffectInstance(MobEffects.POISON, 200, 0)); p.addEffect(new MobEffectInstance(MobEffects.MOVEMENT_SPEED, 200, 1)); } }, null, (p, h) -> item.finishUsingItem(h, level, p));
        if (has("releaseUsing")) for (int held : new int[] { 2, 10, 30 }) for (String with : List.of("", "arrow", "spectral_arrow")) { if (!with.isEmpty() && !(item instanceof ProjectileWeaponItem)) continue; ask("releaseUsing", "after=" + held + (with.isEmpty() ? "" : " has=" + with), 1, () -> one(1), p -> { if (!with.isEmpty()) give(p, with); p.startUsingItem(InteractionHand.MAIN_HAND); }, null, (p, h) -> { item.releaseUsing(h, level, p, item.getUseDuration(h, p) - held); return null; }); }
        if (has("releaseUsing")) for (String e : item == Items.BOW ? List.of("bow+power:3+punch:2+flame:1", "bow+infinity:1") : item == Items.TRIDENT ? List.of("trident+riptide:2", "trident+loyalty:3") : item == Items.CROSSBOW ? List.of("crossbow+multishot:1", "crossbow+quick_charge:3+piercing:2") : List.<String>of()) ask("releaseUsing", "after=30 has=arrow held=" + e, 1, () -> AskLoot.item(e), p -> { give(p, "arrow"); p.startUsingItem(InteractionHand.MAIN_HAND); }, null, (p, h) -> { item.releaseUsing(h, level, p, item.getUseDuration(h, p) - 30); return null; });
        if (has("onUseTick")) for (int left : new int[] { 199, 195, 190, 20, 10, 5, 1 }) ask("onUseTick", "left=" + left, 1, () -> one(1), p -> { look(p, 0, 60); give(p, "arrow"); p.startUsingItem(InteractionHand.MAIN_HAND); }, null, (p, h) -> { item.onUseTick(level, p, h, left); return null; });
        if (has("inventoryTick")) for (boolean chosen : new boolean[] { true, false }) ask("inventoryTick", "chosen=" + chosen, 1, () -> { var s = one(1); if (item == Items.COMPASS) s.set(DataComponents.LODESTONE_TRACKER, new LodestoneTracker(Optional.of(GlobalPos.of(level.dimension(), Scene.MID)), true)); return item == Items.FILLED_MAP ? MapItem.create(level, 16, 16, (byte) 0, true, false) : s; }, p -> {}, null, (p, h) -> { item.inventoryTick(h, level, p, 0, chosen); return null; });
        for (String whom : List.of("zombie", "player")) for (float fell : new float[] { 0, 6 }) {
            if (fell > 0 && item != Items.MACE) continue;
            String told = "whom=" + whom + (fell > 0 ? " fell=6" : "");
            if (has("hurtEnemy")) ask("hurtEnemy", told, 1, () -> one(1), p -> p.fallDistance = fell, p -> target(whom), (p, h) -> item.hurtEnemy(h, (LivingEntity) Watch.beside, p));
            if (has("postHurtEnemy")) ask("postHurtEnemy", told, 1, () -> one(1), p -> p.fallDistance = fell, p -> target(whom), (p, h) -> { item.postHurtEnemy(h, (LivingEntity) Watch.beside, p); return null; });
        }
        if (has("mineBlock")) for (Block b : List.of(Blocks.OAK_LEAVES, Blocks.STONE, Blocks.COBWEB, Blocks.WHITE_WOOL, Blocks.FIRE)) ask("mineBlock", "block=" + Scene.name(b), 1, () -> one(1), p -> {}, null, (p, h) -> item.mineBlock(h, level, b.defaultBlockState(), Scene.MID.above(), p));
        if (has("getUseDuration")) ask("getUseDuration", "", 1, () -> one(1), p -> {}, null, (p, h) -> item.getUseDuration(h, p));
        if (item == Items.CROSSBOW) for (int n = 1; n < 4; n++) { int k = n; ask("getUseDuration", "quick_charge=" + n, 1, () -> AskLoot.item("crossbow+quick_charge:" + k), p -> {}, null, (p, h) -> item.getUseDuration(h, p)); }
        if (has("getAttackDamageBonus")) for (float fell : new float[] { 0, 1, 1.6f, 3, 6, 20 }) for (String held : List.of("mace", "mace+density:3")) ask("getAttackDamageBonus", "whom=zombie fell=" + Watch.number(fell) + " held=" + held, 1, () -> AskLoot.item(held), p -> p.fallDistance = fell, p -> target("zombie"), (p, h) -> Watch.number(item.getAttackDamageBonus(Watch.beside, 7, level.damageSources().playerAttack(p))));
        if (has("canAttackBlock")) for (net.minecraft.world.level.GameType g : List.of(net.minecraft.world.level.GameType.SURVIVAL, net.minecraft.world.level.GameType.CREATIVE)) ask("canAttackBlock", "mode=" + g.getName(), 1, () -> one(1), p -> p.gameMode.changeGameModeForPlayer(g), null, (p, h) -> item.canAttackBlock(Blocks.STONE.defaultBlockState(), level, Scene.MID.below(), p));
        if (has("interactLivingEntity")) for (String whom : List.of("sheep", "pig", "strider", "zombie", "horse", "villager", "zombified_piglin")) ask("interactLivingEntity", "whom=" + whom, 1, () -> { var s = one(3); if (item == Items.NAME_TAG) s.set(DataComponents.CUSTOM_NAME, net.minecraft.network.chat.Component.literal("Bob")); return s; }, p -> {}, p -> target(whom), (p, h) -> item.interactLivingEntity(h, p, (LivingEntity) Watch.beside, InteractionHand.MAIN_HAND));
        if (item instanceof ProjectileItem way) for (Direction d : List.of(Direction.UP, Direction.SOUTH)) ask("asProjectile", "way=" + d.getName(), 1, () -> one(1), p -> {}, null, (p, h) -> { var shot = way.asProjectile(level, Watch.AT.add(0, 1, 0), h, d); shot.setUUID(new UUID(8, 8)); level.addFreshEntity(shot); var said = Watch.state(shot); said.keySet().removeIf(k -> k.startsWith("Rotation")); return Watch.kind(shot) + ":" + said.toString().replaceAll("[{} ]", ""); });
        if (has("onDestroyed")) for (boolean full : new boolean[] { false, true }) ask("onDestroyed", full ? "holds=diamond*3,oak_log*64" : "", 1, () -> { var s = one(1); if (full && item instanceof BundleItem) s.set(DataComponents.BUNDLE_CONTENTS, new BundleContents(List.of(new ItemStack(Items.DIAMOND, 3), new ItemStack(Items.OAK_LOG, 32)))); else if (full) s.set(DataComponents.CONTAINER, ItemContainerContents.fromItems(List.of(new ItemStack(Items.DIAMOND, 3), new ItemStack(Items.OAK_LOG, 64)))); return s; }, p -> {}, p -> { var i = new ItemEntity(level, Watch.AT.x, Watch.AT.y, Watch.AT.z, p.getMainHandItem().copy(), 0, 0, 0); i.setUUID(new UUID(8, 1)); level.addFreshEntity(i); return i; }, (p, h) -> { item.onDestroyed((ItemEntity) Watch.beside); return null; });
        if (item instanceof BlockItem b) for (boolean own : new boolean[] { true, false }) {
            String id = b.getBlock() instanceof EntityBlock e && e.newBlockEntity(Scene.MID.above(), b.getBlock().defaultBlockState()) instanceof net.minecraft.world.level.block.entity.BlockEntity x ? BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(x.getType()).toString() : null;
            if (id == null && !own) continue;
            ask("updateCustomBlockEntityTag", own ? "told=Lock:key,CustomName:\"Bob\"" : "told=none", 1, () -> { var s = one(1); if (own) { var t = new CompoundTag(); t.putString("id", id == null ? "minecraft:chest" : id); t.putString("Lock", "key"); t.putString("CustomName", "\"Bob\""); s.set(DataComponents.BLOCK_ENTITY_DATA, CustomData.of(t)); } return s; }, p -> level.setBlock(Scene.MID.above(), b.getBlock().defaultBlockState(), Scene.QUIET), null, (p, h) -> { var m = BlockItem.class.getDeclaredMethod("updateCustomBlockEntityTag", BlockPos.class, net.minecraft.world.level.Level.class, Player.class, ItemStack.class, net.minecraft.world.level.block.state.BlockState.class); m.setAccessible(true); return m.invoke(item, Scene.MID.above(), level, p, h, level.getBlockState(Scene.MID.above())); });
        }
        if (item == Items.FILLED_MAP) for (String post : List.of("LOCK", "SCALE")) ask("onCraftedPostProcess", "does=" + post.toLowerCase(Locale.ROOT), 1, () -> { var s = MapItem.create(level, 16, 16, (byte) 0, true, false); s.set(DataComponents.MAP_POST_PROCESSING, MapPostProcessing.valueOf(post)); return s; }, p -> {}, null, (p, h) -> { item.onCraftedPostProcess(h, level); var d = MapItem.getSavedData(h, level); return "scale=" + d.scale + ",locked=" + d.locked; });
        if (item instanceof BundleItem) for (ClickAction click : ClickAction.values()) for (String in : List.of("", "cobblestone", "ender_pearl", "diamond_sword", "shulker_box")) for (boolean full : new boolean[] { false, true }) for (boolean onto : new boolean[] { false, true }) {
            // `onto`: the bundle lies in the slot and something is put on it; else the bundle is held over a slot with something in it.
            var box = new SimpleContainer(1); var slot = new Slot(box, 0, 0, 0);
            var hand = new ItemStack[1];
            ask(onto ? "overrideOtherStackedOnMe" : "overrideStackedOnOther", "click=" + (click == ClickAction.PRIMARY ? "left" : "right") + " with=" + (in.isEmpty() ? "nothing" : in) + (full ? " holds=stone*40" : ""), 1, () -> { var s = one(1); if (full) s.set(DataComponents.BUNDLE_CONTENTS, new BundleContents(List.of(new ItemStack(Items.STONE, 40)))); var x = in.isEmpty() ? ItemStack.EMPTY : AskLoot.item(in); if (!x.isEmpty()) x.setCount(Math.min(30, x.getMaxStackSize())); hand[0] = x; box.setItem(0, onto ? s : x); return s; }, p -> {}, null,
                (p, h) -> { boolean did = onto ? item.overrideOtherStackedOnMe(h, hand[0], slot, click, p, new SlotAccess() { public ItemStack get() { return hand[0]; } public boolean set(ItemStack s) { hand[0] = s; return true; } }) : item.overrideStackedOnOther(h, slot, click, p); return did + ",slot:" + Watch.stack(box.getItem(0)) + ",cursor:" + Watch.stack(onto ? hand[0] : h); });
        }
    }

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        level = AskMobs.level = Scene.level;
        Scene.open("items", args[0]);
        Watch.listen(); Watch.deep = true;
        var stone = Blocks.STONE.defaultBlockState();
        var scenes = new LinkedHashMap<String, Scene>();
        scenes.put("ground", new Scene().fill(-5, -1, -5, 5, -1, 5, stone));
        scenes.put("water", new Scene().fill(-5, -2, -5, 5, -2, 5, stone).fill(-5, -1, -5, 5, -1, 5, Blocks.WATER.defaultBlockState()).put(0, -1, 0, stone));
        scenes.put("lava", new Scene().fill(-3, -2, -3, 3, -2, 3, stone).fill(-3, -1, -3, 3, -1, 3, Blocks.LAVA.defaultBlockState()).put(0, -1, 0, stone));
        for (var scene : scenes.entrySet()) {
            scene.getValue().lay();
            for (Item i : BuiltInRegistries.ITEM) {
                if (i == Items.AIR && !scene.getKey().equals("ground")) continue;
                item = i; name = BuiltInRegistries.ITEM.getKey(i).getPath();
                if (scene.getKey().equals("ground")) { whatItIs(); rest(); }
                uses(scene.getKey());
            }
            System.out.println(scene.getKey() + ": " + Scene.questions + " questions");
        }
        Watch.refused.entrySet().stream().sorted((a, b) -> b.getValue() - a.getValue()).limit(40).forEach(e -> System.out.println("vanilla cannot: " + e.getValue() + "x " + e.getKey()));
        System.out.println(Watch.unsteady + " values hang on dice no seed reaches");
        Scene.close("items");
        Runtime.getRuntime().halt(0);
    }
}
