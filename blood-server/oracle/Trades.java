// Writes ../mc-proto/trades_1211.blood: what each villager profession and the wandering trader offer,
// read out of the 1.21.1 game's own tables and data tags.
//   java -cp <mojang-named 1.21.1 jar>:<server libraries> Trades.java <out.blood>
import com.google.gson.JsonParser;
import java.io.InputStreamReader;
import java.lang.reflect.Field;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;
import java.util.stream.Collectors;
import net.minecraft.SharedConstants;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.entity.npc.VillagerProfession;
import net.minecraft.world.entity.npc.VillagerTrades;
import net.minecraft.world.entity.npc.VillagerType;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.item.DyeColor;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.alchemy.PotionBrewing;
import net.minecraft.world.item.component.SuspiciousStewEffects;
import net.minecraft.world.item.trading.ItemCost;

public class Trades {
    static Object get(Object from, String name) throws Exception {
        Field f = from.getClass().getDeclaredField(name);
        f.setAccessible(true);
        return f.get(from);
    }

    static String stack(ItemStack s) { return BuiltInRegistries.ITEM.getId(s.getItem()) + "," + s.getCount(); }

    static String cost(ItemCost c) { return stack(c.itemStack()); }

    static List<String> expandTag(String path) throws Exception {
        var out = new LinkedHashSet<String>();
        var in = Trades.class.getResourceAsStream("/data/minecraft/tags/enchantment/" + path + ".json");
        var arr = JsonParser.parseReader(new InputStreamReader(in, StandardCharsets.UTF_8)).getAsJsonObject().getAsJsonArray("values");
        for (var el : arr) {
            String s = el.getAsString();
            if (s.startsWith("#minecraft:")) out.addAll(expandTag(s.substring(11)));
            else out.add(s.replace("minecraft:", ""));
        }
        return new ArrayList<>(out);
    }

    @SuppressWarnings("unchecked")
    static void addList(List<String> rows, int jobId, int level, VillagerTrades.ItemListing[] list, String emerald, String book, String stew) throws Exception {
        for (int n = 0; n < list.length; n++) {
            var t = list[n];
            String kind = t.getClass().getSimpleName();
            String row = switch (kind) {
                case "EmeraldForItems" -> "0|" + cost((ItemCost) get(t, "itemStack")) + "||" + emerald + get(t, "emeraldAmount")
                    + "|" + get(t, "maxUses") + "|" + get(t, "villagerXp") + "|" + get(t, "priceMultiplier") + "|";
                case "ItemsForEmeralds" -> "0|" + emerald + get(t, "emeraldCost") + "||" + stack((ItemStack) get(t, "itemStack"))
                    + "|" + get(t, "maxUses") + "|" + get(t, "villagerXp") + "|" + get(t, "priceMultiplier") + "|";
                case "ItemsAndEmeraldsToItems" -> "0|" + emerald + get(t, "emeraldCost") + "|" + cost((ItemCost) get(t, "fromItem")) + "|" + stack((ItemStack) get(t, "toItem"))
                    + "|" + get(t, "maxUses") + "|" + get(t, "villagerXp") + "|" + get(t, "priceMultiplier") + "|";
                case "EnchantedItemForEmeralds" -> "1|" + emerald + get(t, "baseEmeraldCost") + "||" + stack((ItemStack) get(t, "itemStack"))
                    + "|" + get(t, "maxUses") + "|" + get(t, "villagerXp") + "|" + get(t, "priceMultiplier") + "|";
                case "DyedArmorForEmeralds" -> "2|" + emerald + get(t, "value") + "||" + BuiltInRegistries.ITEM.getId((Item) get(t, "item")) + ",1"
                    + "|" + get(t, "maxUses") + "|" + get(t, "villagerXp") + "|0.2|";
                case "EmeraldsForVillagerTypeItem" -> {
                    var map = (Map<VillagerType, Item>) get(t, "trades");
                    String items = BuiltInRegistries.VILLAGER_TYPE.stream().map(vt -> "" + BuiltInRegistries.ITEM.getId(map.get(vt))).collect(Collectors.joining(","));
                    yield "3|" + get(t, "cost") + "||" + emerald + "1|" + get(t, "maxUses") + "|" + get(t, "villagerXp") + "|0.05|" + items;
                }
                case "EnchantBookForEmeralds" -> "4|" + emerald + "1|" + book + "|" + BuiltInRegistries.ITEM.getId(Items.ENCHANTED_BOOK) + ",1"
                    + "|12|" + get(t, "villagerXp") + "|0.2|" + get(t, "minLevel") + "," + get(t, "maxLevel");
                case "SuspiciousStewForEmerald" -> {
                    var eff = ((SuspiciousStewEffects) get(t, "effects")).effects().get(0);
                    int eid = BuiltInRegistries.MOB_EFFECT.getId(eff.effect().value());
                    yield "5|" + emerald + "1||" + stew + "|12|" + get(t, "xp") + "|" + get(t, "priceMultiplier") + "|" + eid + "," + eff.duration();
                }
                case "TippedArrowForItemsAndEmeralds" -> "6|" + emerald + get(t, "emeraldCost") + "|" + BuiltInRegistries.ITEM.getId((Item) get(t, "fromItem")) + "," + get(t, "fromCount")
                    + "|" + BuiltInRegistries.ITEM.getId(((ItemStack) get(t, "toItem")).getItem()) + "," + get(t, "toCount")
                    + "|" + get(t, "maxUses") + "|" + get(t, "villagerXp") + "|" + get(t, "priceMultiplier") + "|";
                case "TreasureMapForEmeralds" -> "7|" + emerald + get(t, "emeraldCost") + "|||" + get(t, "maxUses") + "|" + get(t, "villagerXp") + "|0.2|";
                default -> throw new IllegalStateException("unhandled trade listing: " + kind);
            };
            rows.add(jobId + "|" + level + "|" + n + "|" + row);
        }
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        String emerald = BuiltInRegistries.ITEM.getId(Items.EMERALD) + ",";
        String book = BuiltInRegistries.ITEM.getId(Items.BOOK) + ",1";
        String stew = BuiltInRegistries.ITEM.getId(Items.SUSPICIOUS_STEW) + ",1";
        List<String> rows = new ArrayList<>();
        for (VillagerProfession job : BuiltInRegistries.VILLAGER_PROFESSION) {
            var levels = VillagerTrades.TRADES.get(job);
            if (levels == null) continue;
            for (int level = 1; level <= 5; level++) addList(rows, BuiltInRegistries.VILLAGER_PROFESSION.getId(job), level, levels.get(level), emerald, book, stew);
        }
        int traderId = BuiltInRegistries.VILLAGER_PROFESSION.size();
        for (int level = 1; level <= 2; level++) addList(rows, traderId, level, VillagerTrades.WANDERING_TRADER_TRADES.get(level), emerald, book, stew);

        List<String> tradeable = expandTag("tradeable");
        Set<String> doublePrice = new HashSet<>(expandTag("double_trade_price"));
        var brewing = PotionBrewing.bootstrap(FeatureFlags.VANILLA_SET);
        List<String> potions = BuiltInRegistries.POTION.holders()
            .filter(h -> !h.value().getEffects().isEmpty() && brewing.isBrewablePotion(h))
            .map(h -> "" + BuiltInRegistries.POTION.getId(h.value()))
            .toList();
        List<String> dyes = new ArrayList<>();
        for (int i = 0; i < 16; i++) dyes.add("" + (DyeColor.byId(i).getTextureDiffuseColor() & 0xFFFFFF));

        System.out.println(rows.size() + " offers; " + tradeable.size() + " tradeable enchants; " + potions.size() + " brewable potions");
        Files.writeString(Path.of(args[0]), """
                /// GENERATED by ../oracle/Trades.java from the 1.21.1 bytecode. Do not edit. @generated
                namespace mc_proto

                /// One offer per line: profession (15 = wandering_trader), level, index, kind (0 plain, 1 enchanted,
                /// 2 dyed armor, 3 biome boat, 4 enchanted book, 5 suspicious stew, 6 tipped arrow, 7 treasure map),
                /// first price, second price, what is sold, max uses, villager xp, price multiplier, extra.
                ///
                /// @derived net/minecraft/world/entity/npc/VillagerTrades.TRADES
                const VILLAGER_TRADES_1211: str = "%s"

                /// Tradeable enchantments in `#minecraft:tradeable` tag order; `*` marks `#minecraft:double_trade_price`.
                ///
                /// @derived net/minecraft/tags/EnchantmentTags.TRADEABLE
                const TRADEABLE_ENCHANTS_1211: str = "%s"

                /// Brewable potions with at least one effect, in registry order, for `TippedArrowForItemsAndEmeralds`.
                ///
                /// @derived net/minecraft/world/entity/npc/VillagerTrades$TippedArrowForItemsAndEmeralds
                const BREWABLE_POTIONS_1211: [i32; %d] = [%s]

                /// Diffuse RGB of each `DyeColor` in id order 0..15.
                ///
                /// @derived net/minecraft/world/item/DyeColor
                const DYE_DIFFUSE_RGB_1211: [i32; 16] = [%s]

                /// Professions and villager types, in registry order.
                ///
                /// @derived net/minecraft/world/entity/npc/VillagerProfession
                const VILLAGER_JOBS_1211: str = "%s"
                /// @derived net/minecraft/world/entity/npc/VillagerType
                const VILLAGER_TYPES_1211: str = "%s"
                """.formatted(
                String.join("\\n", rows),
                tradeable.stream().map(n -> doublePrice.contains(n) ? n + "*" : n).collect(Collectors.joining(" ")),
                potions.size(), String.join(", ", potions),
                String.join(", ", dyes),
                String.join(" ", BuiltInRegistries.VILLAGER_PROFESSION.stream().map(j -> BuiltInRegistries.VILLAGER_PROFESSION.getKey(j).getPath()).toList()) + " wandering_trader",
                String.join(" ", BuiltInRegistries.VILLAGER_TYPE.stream().map(j -> BuiltInRegistries.VILLAGER_TYPE.getKey(j).getPath()).toList())));
        System.exit(0);
    }
}
