import java.nio.file.Path;
import java.util.*;
import java.util.stream.*;
import net.minecraft.core.NonNullList;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.item.*;
import net.minecraft.world.item.crafting.*;

/** What the game's own recipes make: `RecipeManager.getRecipeFor` and `assemble` on grids laid from each recipe's ingredients, and on
 *  grids that are nearly right. `Q recipe/<name> craft <side> <cells>`, `cook <kind> <item>`, `cut <item>` or `smith <template> <base> <addition>`;
 *  the answer is what comes out, and after `|` what stays in the grid. A recipe worked by code (dyes, fireworks, maps, books) is not asked. */
final class AskRecipes {
    static final RecipeManager all() { return Vanilla.server.getRecipeManager(); }
    static final Set<String> asked = new HashSet<>();
    static String thing;

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        Scene.open("recipes", args[0]);
        var coded = new ArrayList<String>();
        for (var held : all().getRecipes().stream().sorted(Comparator.comparing(r -> r.id().toString())).toList()) {
            thing = "recipe/" + held.id().getPath();
            asked.clear();
            // The test server reads the packs of experiments too; a world of 1.21.1 has not got them.
            String pack = Vanilla.server.getResourceManager().getResourceOrThrow(held.id().withPath(p -> "recipe/" + p + ".json")).sourcePackId();
            if (!pack.equals("vanilla")) { System.out.println("of the pack " + pack + ", not asked: " + held.id().getPath()); continue; }
            var dice = new Random(thing.hashCode());
            switch (held.value()) {
                case MapExtendingRecipe r -> coded.add(held.id().getPath());
                case ShapedRecipe r -> shaped(r, dice);
                case ShapelessRecipe r -> shapeless(r, dice);
                case AbstractCookingRecipe r -> { for (Item i : each(r.getIngredients().get(0))) cook(r.getType(), i); cook(r.getType(), Items.STICK); cook(r.getType(), Items.BEDROCK); }
                case StonecutterRecipe r -> { for (Item i : each(r.getIngredients().get(0))) cut(i); }
                case SmithingTransformRecipe r -> smith(r);
                case SmithingTrimRecipe r -> smith(r);
                default -> coded.add(held.id().getPath());
            }
        }
        System.out.println(coded.size() + " recipes are worked by code and not asked: " + coded);
        Scene.close("recipes");
        System.exit(0);
    }

    static String name(Item i) { return i == Items.AIR ? "-" : BuiltInRegistries.ITEM.getKey(i).getPath(); }
    static String said(ItemStack st) { return st.isEmpty() ? "" : name(st.getItem()) + "*" + st.getCount() + AskLoot.carries(st); }
    static List<Item> each(Ingredient i) { return Arrays.stream(i.getItems()).map(ItemStack::getItem).toList(); }
    static void ask(String how, String answer) throws Exception { if (asked.add(how)) Scene.question(thing, how, answer); }

    /** The `n`th way to fill a cell: every item it takes has its turn. */
    static Item pick(Ingredient in, int n) { return in.isEmpty() ? Items.AIR : in.getItems()[n % in.getItems().length].getItem(); }

    static void shaped(ShapedRecipe r, Random dice) throws Exception {
        int w = r.getWidth(), h = r.getHeight(), ways = Math.min(12, r.getIngredients().stream().mapToInt(i -> i.getItems().length).max().orElse(1));
        for (int n = 0; n < ways; n++) for (int side = Math.max(2, Math.max(w, h)); side <= 3; side++) for (int top = 0; top <= side - h; top++) for (int left = 0; left <= side - w; left++) for (boolean over : new boolean[] { false, true }) {
            // Every place of the first filling; of the others one each, turned over by turns.
            if (n > 0 && (side < 3 || top + left > 0 || over != (n % 2 == 1))) continue;
            Item[] grid = new Item[side * side];
            Arrays.fill(grid, Items.AIR);
            for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) grid[(top + y) * side + left + (over ? w - 1 - x : x)] = pick(r.getIngredients().get(y * w + x), n);
            craft(side, grid);
            if (n == 0 && top + left == 0 && !over) nearly(side, grid, dice);
        }
    }
    static void shapeless(ShapelessRecipe r, Random dice) throws Exception {
        int many = r.getIngredients().size(), ways = Math.min(12, r.getIngredients().stream().mapToInt(i -> i.getItems().length).max().orElse(1));
        for (int n = 0; n < Math.max(3, ways); n++) for (int side = many <= 4 && n == 0 ? 2 : 3; side <= 3; side++) {
            var cells = new ArrayList<Item>();
            for (Ingredient i : r.getIngredients()) cells.add(pick(i, n));
            while (cells.size() < side * side) cells.add(Items.AIR);
            if (n > 0) Collections.shuffle(cells, dice);
            Item[] grid = cells.toArray(Item[]::new);
            craft(side, grid);
            if (n == 0 && side == 3) nearly(side, grid, dice);
        }
    }
    /** A grid with one thing gone, one thing too many, and one thing another. */
    static void nearly(int side, Item[] grid, Random dice) throws Exception {
        var full = IntStream.range(0, grid.length).filter(i -> grid[i] != Items.AIR).toArray();
        var free = IntStream.range(0, grid.length).filter(i -> grid[i] == Items.AIR).toArray();
        Item[] less = grid.clone(); less[full[dice.nextInt(full.length)]] = Items.AIR; craft(side, less);
        if (free.length > 0) { Item[] more = grid.clone(); more[free[dice.nextInt(free.length)]] = Items.DIRT; craft(side, more); }
        Item[] other = grid.clone(); other[full[dice.nextInt(full.length)]] = Items.BEDROCK; craft(side, other);
    }
    static void craft(int side, Item[] grid) throws Exception {
        var cells = Arrays.stream(grid).map(ItemStack::new).toList();
        // As the crafting window asks: the blank rows and columns around are cut off, and what stays is put back where it lay.
        var at = CraftingInput.ofPositioned(side, side, cells);
        var found = all().getRecipeFor(RecipeType.CRAFTING, at.input(), Scene.level);
        String made = "";
        if (found.isPresent()) {
            made = said(found.get().value().assemble(at.input(), Vanilla.registries));
            NonNullList<ItemStack> left = found.get().value().getRemainingItems(at.input());
            for (int i = 0; i < left.size(); i++) if (!left.get(i).isEmpty()) made += " | " + ((at.top() + i / at.input().width()) * side + at.left() + i % at.input().width()) + " " + said(left.get(i));
        }
        ask("craft " + side + " " + Arrays.stream(grid).map(AskRecipes::name).collect(Collectors.joining(",")), made);
    }
    @SuppressWarnings({ "unchecked", "rawtypes" })
    static void cook(RecipeType type, Item i) throws Exception {
        var in = new SingleRecipeInput(new ItemStack(i));
        Optional<RecipeHolder<AbstractCookingRecipe>> found = all().getRecipeFor(type, in, Scene.level);
        ask("cook " + type + " " + name(i), found.map(r -> said(r.value().assemble(in, Vanilla.registries)) + " " + r.value().getCookingTime()).orElse(""));
    }
    static void cut(Item i) throws Exception {
        var in = new SingleRecipeInput(new ItemStack(i));
        ask("cut " + name(i), all().getRecipesFor(RecipeType.STONECUTTING, in, Scene.level).stream().map(r -> said(r.value().assemble(in, Vanilla.registries))).collect(Collectors.joining(" ")));
    }
    static void smith(SmithingRecipe r) throws Exception {
        List<Item> template = takes(r::isTemplateIngredient), base = takes(r::isBaseIngredient), addition = takes(r::isAdditionIngredient);
        for (int n = 0; n < Math.max(base.size(), addition.size()) && n < 24; n++) smith(template.get(n % template.size()), base.get(n % base.size()), addition.get(n % addition.size()));
        smith(template.get(0), Items.STICK, addition.get(0));
        smith(template.get(0), base.get(0), Items.STICK);
        smith(Items.STICK, base.get(0), addition.get(0));
    }
    static List<Item> takes(java.util.function.Predicate<ItemStack> by) { return BuiltInRegistries.ITEM.stream().filter(i -> i != Items.AIR && by.test(new ItemStack(i))).toList(); }
    static void smith(Item template, Item base, Item addition) throws Exception {
        var in = new SmithingRecipeInput(new ItemStack(template), new ItemStack(base), new ItemStack(addition));
        ask("smith " + name(template) + " " + name(base) + " " + name(addition), all().getRecipeFor(RecipeType.SMITHING, in, Scene.level).map(r -> said(r.value().assemble(in, Vanilla.registries))).orElse(""));
    }
}
