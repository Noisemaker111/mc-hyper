import java.nio.file.Path;
import java.util.*;
import java.util.stream.*;
import net.minecraft.core.*;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.*;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.item.*;
import net.minecraft.world.item.alchemy.*;
import net.minecraft.world.item.component.*;
import net.minecraft.world.item.crafting.*;
import net.minecraft.world.level.block.entity.*;
import net.minecraft.world.level.saveddata.maps.MapId;

/** The 14 coded crafting recipes (`CustomRecipe` / `MapExtendingRecipe`) that `AskRecipes` skips.
 *  Uses the same `craft <side> <cells>` question format as `AskRecipes`, with `+tag:val` suffixes for
 *  component-carrying inputs (`damage`, `potion`, `map`, `banner`, `book`, `star`). */
final class AskSpecialRecipes {
    static final RecipeManager all() { return Vanilla.server.getRecipeManager(); }
    static final Set<String> asked = new HashSet<>();
    static String thing;

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        Scene.open("special-recipes", args[0]);

        thing = "recipe/armor_dye"; asked.clear();
        craft(2, "leather_helmet", "red_dye", "-", "-");
        craft(2, "leather_chestplate", "blue_dye", "yellow_dye", "-");
        craft(2, "wolf_armor", "lime_dye", "-", "-");
        craft(2, "iron_helmet", "red_dye", "-", "-");

        thing = "recipe/shulker_box_coloring"; asked.clear();
        craft(2, "shulker_box", "red_dye", "-", "-");
        craft(2, "white_shulker_box", "green_dye", "-", "-");
        craft(2, "shulker_box", "blue_dye", "red_dye", "-");

        thing = "recipe/suspicious_stew"; asked.clear();
        for (String flower : List.of("dandelion", "poppy", "blue_orchid", "allium", "cornflower", "oxeye_daisy", "wither_rose", "torchflower", "stick")) {
            craft(2, "bowl", "brown_mushroom", "red_mushroom", flower);
        }

        thing = "recipe/decorated_pot"; asked.clear();
        craft(3, "-", "brick", "-", "brick", "-", "brick", "-", "brick", "-");
        craft(3, "-", "archer_pottery_sherd", "-", "brick", "-", "brick", "-", "brick", "-");
        craft(3, "-", "brick", "-", "brick", "-", "brick", "-", "-", "-");

        thing = "recipe/firework_rocket"; asked.clear();
        craft(2, "paper", "gunpowder", "-", "-");
        craft(2, "paper", "gunpowder", "gunpowder", "-");
        craft(2, "paper", "gunpowder", "gunpowder", "gunpowder");
        craft(2, "paper", "-", "-", "-");

        thing = "recipe/firework_star"; asked.clear();
        craft(2, "gunpowder", "red_dye", "-", "-");
        craft(2, "gunpowder", "red_dye", "glowstone_dust", "diamond");
        craft(2, "gunpowder", "blue_dye", "fire_charge", "-");
        craft(2, "gunpowder", "-", "-", "-");

        thing = "recipe/firework_star_fade"; asked.clear();
        craft(2, "firework_star+star:red", "blue_dye", "-", "-");
        craft(2, "firework_star+star:red", "green_dye", "yellow_dye", "-");
        craft(2, "firework_star", "blue_dye", "-", "-");

        thing = "recipe/tipped_arrow"; asked.clear();
        for (String pot : List.of("poison", "healing", "swiftness")) {
            craft(3, "arrow", "arrow", "arrow", "arrow", "lingering_potion+potion:" + pot, "arrow", "arrow", "arrow", "arrow");
        }
        craft(3, "arrow", "arrow", "arrow", "arrow", "potion+potion:poison", "arrow", "arrow", "arrow", "arrow");

        thing = "recipe/repair_item"; asked.clear();
        craft(2, "iron_pickaxe+damage:50", "iron_pickaxe+damage:60", "-", "-");
        craft(2, "wooden_sword+damage:20", "wooden_sword+damage:25", "-", "-");
        craft(2, "iron_pickaxe+damage:50", "golden_pickaxe+damage:10", "-", "-");

        thing = "recipe/shield_decoration"; asked.clear();
        craft(2, "shield", "white_banner", "-", "-");
        craft(2, "shield", "red_banner", "-", "-");
        craft(2, "shield", "white_banner+banner:1", "-", "-");

        thing = "recipe/banner_duplicate"; asked.clear();
        craft(2, "white_banner+banner:1", "white_banner", "-", "-");
        craft(2, "white_banner+banner:1", "red_banner", "-", "-");
        craft(2, "white_banner", "white_banner", "-", "-");

        thing = "recipe/book_cloning"; asked.clear();
        craft(2, "written_book+book:0", "writable_book", "-", "-");
        craft(2, "written_book+book:0", "writable_book", "writable_book", "-");
        craft(2, "written_book+book:2", "writable_book", "-", "-");

        thing = "recipe/map_cloning"; asked.clear();
        craft(2, "filled_map+map:1", "map", "-", "-");
        craft(2, "filled_map+map:1", "map", "map", "-");
        craft(2, "filled_map+map:1", "-", "-", "-");

        thing = "recipe/map_extending"; asked.clear();
        Scene.level.setMapData(new MapId(1), net.minecraft.world.level.saveddata.maps.MapItemSavedData.createFresh(0, 0, (byte) 0, false, false, net.minecraft.world.level.Level.OVERWORLD));
        craft(3, "paper", "paper", "paper", "paper", "filled_map+map:1", "paper", "paper", "paper", "paper");
        craft(3, "paper", "paper", "paper", "paper", "map", "paper", "paper", "paper", "paper");

        Scene.close("special-recipes");
        System.exit(0);
    }

    static ItemStack cell(String spec) {
        if (spec.equals("-")) return ItemStack.EMPTY;
        int plus = spec.indexOf('+');
        String base = plus < 0 ? spec : spec.substring(0, plus);
        ItemStack st = new ItemStack(BuiltInRegistries.ITEM.get(ResourceLocation.withDefaultNamespace(base)));
        if (plus < 0) return st;
        String[] kv = spec.substring(plus + 1).split(":", 2);
        switch (kv[0]) {
            case "damage" -> st.setDamageValue(Integer.parseInt(kv[1]));
            case "potion" -> st.set(DataComponents.POTION_CONTENTS, new PotionContents(BuiltInRegistries.POTION.getHolderOrThrow(net.minecraft.resources.ResourceKey.create(Registries.POTION, ResourceLocation.withDefaultNamespace(kv[1])))));
            case "map" -> st.set(DataComponents.MAP_ID, new MapId(Integer.parseInt(kv[1])));
            case "banner" -> {
                var pat = Vanilla.registries.registryOrThrow(Registries.BANNER_PATTERN).getHolderOrThrow(BannerPatterns.STRIPE_BOTTOM);
                st.set(DataComponents.BANNER_PATTERNS, new BannerPatternLayers(List.of(new BannerPatternLayers.Layer(pat, DyeColor.RED))));
            }
            case "book" -> st.set(DataComponents.WRITTEN_BOOK_CONTENT, new WrittenBookContent(net.minecraft.server.network.Filterable.passThrough("T"), "A", Integer.parseInt(kv[1]), List.of(), true));
            case "star" -> st.set(DataComponents.FIREWORK_EXPLOSION, new FireworkExplosion(FireworkExplosion.Shape.SMALL_BALL, it.unimi.dsi.fastutil.ints.IntList.of(DyeColor.RED.getFireworkColor()), it.unimi.dsi.fastutil.ints.IntList.of(), false, false));
        }
        return st;
    }

    static String said(ItemStack st) {
        if (st.isEmpty()) return "";
        if (st.has(DataComponents.MAP_POST_PROCESSING)) {
            var copy = st.copy();
            var pp = copy.remove(DataComponents.MAP_POST_PROCESSING);
            String base = AskRecipes.said(copy);
            String extra = "map_post_processing=" + pp.name().toLowerCase(Locale.ROOT);
            return base.endsWith("]") ? base.substring(0, base.length() - 1) + ";" + extra + "]" : base + "[" + extra + "]";
        }
        return AskRecipes.said(st);
    }

    static void craft(int side, String... specs) throws Exception {
        var cells = Arrays.stream(specs).map(AskSpecialRecipes::cell).toList();
        var at = CraftingInput.ofPositioned(side, side, cells);
        var found = all().getRecipeFor(RecipeType.CRAFTING, at.input(), Scene.level);
        String made = "";
        if (found.isPresent()) {
            made = said(found.get().value().assemble(at.input(), Vanilla.registries));
            NonNullList<ItemStack> left = found.get().value().getRemainingItems(at.input());
            for (int i = 0; i < left.size(); i++) if (!left.get(i).isEmpty()) made += " | " + ((at.top() + i / at.input().width()) * side + at.left() + i % at.input().width()) + " " + said(left.get(i));
        }
        String how = "craft " + side + " " + String.join(",", specs);
        if (asked.add(how)) Scene.question(thing, how, made);
    }
}
