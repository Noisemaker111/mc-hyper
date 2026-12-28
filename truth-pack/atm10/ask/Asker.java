package mhask;

import com.mojang.brigadier.tree.ArgumentCommandNode;
import com.mojang.brigadier.tree.CommandNode;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.HexFormat;
import java.util.function.Supplier;
import net.minecraft.commands.Commands;
import net.minecraft.commands.arguments.ResourceLocationArgument;
import net.minecraft.core.HolderLookup;
import net.minecraft.nbt.NbtOps;
import net.minecraft.network.chat.Component;
import net.minecraft.world.item.crafting.CraftingInput;
import net.minecraft.world.item.crafting.RecipeInput;
import net.minecraft.world.item.crafting.SingleItemRecipe;
import net.minecraft.world.item.crafting.SingleRecipeInput;
import net.minecraft.world.level.Level;
import net.neoforged.neoforge.event.RegisterCommandsEvent;
import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.MinecraftServer;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.MobCategory;
import net.minecraft.world.entity.ai.attributes.DefaultAttributes;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.crafting.AbstractCookingRecipe;
import net.minecraft.world.item.crafting.CraftingRecipe;
import net.minecraft.world.item.crafting.Ingredient;
import net.minecraft.world.item.crafting.Recipe;
import net.minecraft.world.item.crafting.RecipeHolder;
import net.minecraft.world.item.crafting.ShapedRecipe;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.server.ServerStartedEvent;

/**
 * The asking that no command of the game's own can do, run beside the pack's mods on both servers (truth-pack/atm10).
 * `/mhask recipe <id>` answers what one recipe holds and makes, by the mods' own code. With `-Dmhask.list=true`, which
 * only the recorder sets on stock, it also writes everything the mods registered to `mhask.tsv`: one line a thing,
 * `kind, name, more`.
 */
@Mod("mhask")
public class Asker {
    private final List<String> lines = new ArrayList<>();

    public Asker() {
        NeoForge.EVENT_BUS.addListener(RegisterCommandsEvent.class, event -> event.getDispatcher().register(
            Commands.literal("mhask").then(Commands.literal("recipe").then(Commands.argument("id", ResourceLocationArgument.id()).executes(context -> {
                String said = said(context.getSource(), ResourceLocationArgument.getId(context, "id"));
                context.getSource().sendSuccess(() -> Component.literal(said), false);
                return 1;
            })))));
        if (Boolean.getBoolean("mhask.list")) NeoForge.EVENT_BUS.addListener(ServerStartedEvent.class, event -> {
            write(event.getServer());
            try {
                // Under its name only once it is whole.
                Files.write(Path.of("mhask.part"), lines);
                Files.move(Path.of("mhask.part"), Path.of("mhask.tsv"));
            } catch (IOException e) {
                throw new UncheckedIOException(e);
            }
        });
    }

    private void add(String kind, Object name, String more) {
        lines.add(kind + "\t" + name + "\t" + more);
    }

    private static boolean modded(ResourceLocation id) {
        return !id.getNamespace().equals("minecraft");
    }

    private void write(MinecraftServer server) {
        for (Block block : BuiltInRegistries.BLOCK) {
            ResourceLocation id = BuiltInRegistries.BLOCK.getKey(block);
            if (!modded(id)) continue;
            String entity = "";
            boolean machine = false;
            if (block instanceof EntityBlock maker) {
                try {
                    var state = block.defaultBlockState();
                    BlockEntity made = maker.newBlockEntity(BlockPos.ZERO, state);
                    if (made != null) {
                        entity = BlockEntityType.getKey(made.getType()).toString();
                        @SuppressWarnings("unchecked")
                        BlockEntityType<BlockEntity> type = (BlockEntityType<BlockEntity>) made.getType();
                        machine = maker.getTicker(server.overworld(), state, type) != null;
                    }
                } catch (Throwable e) {
                    System.out.println("mhask: " + id + " makes no block entity by itself: " + e);
                }
            }
            add("block", id, entity);
            if (machine) add("machine", id, entity);
        }
        for (ResourceLocation id : BuiltInRegistries.ITEM.keySet()) if (modded(id)) add("item", id, "");
        for (ResourceLocation id : BuiltInRegistries.BLOCK_ENTITY_TYPE.keySet()) if (modded(id)) add("block-entity", id, "");
        for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
            ResourceLocation id = BuiltInRegistries.ENTITY_TYPE.getKey(type);
            if (!modded(id)) continue;
            add(living(type) || type.getCategory() != MobCategory.MISC ? "mob" : "entity", id, "");
        }
        for (var level : server.levelKeys()) if (modded(level.location())) add("dimension", level.location(), "");
        commands(server.getCommands().getDispatcher().getRoot(), "", 0);
        for (RecipeHolder<?> held : server.getRecipeManager().getRecipes()) if (modded(held.id())) recipe(held);
        network();
    }

    @SuppressWarnings("unchecked")
    private static boolean living(EntityType<?> type) {
        return DefaultAttributes.hasSupplier((EntityType<? extends LivingEntity>) type);
    }

    /** Every command line that does something: its words, with `<name>` where it takes an argument. */
    private void commands(CommandNode<CommandSourceStack> node, String said, int depth) {
        for (CommandNode<CommandSourceStack> child : node.getChildren()) {
            if (depth == 0 && child.getName().equals("mhask")) continue;
            String word = child instanceof ArgumentCommandNode ? "<" + child.getName() + ">" : child.getName();
            String line = said.isEmpty() ? word : said + " " + word;
            if (child.getCommand() != null) add("command", line, "");
            if (depth < 6) commands(child, line, depth + 1);
        }
    }

    /**
     * A recipe as the running game has it: its type, the stack it names as its result, what it makes of the first thing
     * each of its places takes (for the game's own inputs), and a digest of everything its own serializer writes of it.
     */
    private static String said(CommandSourceStack source, ResourceLocation id) {
        var held = source.getServer().getRecipeManager().byKey(id);
        if (held.isEmpty()) return "no such recipe";
        Recipe<?> recipe = held.get().value();
        var registries = source.getServer().registryAccess();
        var names = registries.createSerializationContext(NbtOps.INSTANCE);
        String type = String.valueOf(BuiltInRegistries.RECIPE_TYPE.getKey(recipe.getType()));
        return type + " result=" + tried(() -> saved(recipe.getResultItem(registries), registries))
            + " made=" + tried(() -> made(recipe, source.getLevel()))
            + " data=" + tried(() -> digest(Recipe.CODEC.encodeStart(names, recipe).getOrThrow().toString()));
    }

    private static String tried(Supplier<String> ask) {
        try {
            return ask.get();
        } catch (Throwable e) {
            return "threw " + e.getClass().getName();
        }
    }

    private static String saved(ItemStack stack, HolderLookup.Provider registries) {
        return stack.isEmpty() ? "nothing" : stack.save(registries).toString();
    }

    private static String digest(String text) {
        try {
            return HexFormat.of().formatHex(MessageDigest.getInstance("SHA-1").digest(text.getBytes(StandardCharsets.UTF_8)));
        } catch (NoSuchAlgorithmException e) {
            throw new AssertionError(e);
        }
    }

    @SuppressWarnings("unchecked")
    private static String made(Recipe<?> recipe, Level level) {
        List<ItemStack> put = new ArrayList<>();
        for (Ingredient ingredient : recipe.getIngredients()) {
            ItemStack[] any = ingredient.isEmpty() ? new ItemStack[0] : ingredient.getItems();
            put.add(any.length == 0 ? ItemStack.EMPTY : any[0].copy());
        }
        if (put.isEmpty()) return "unasked";
        RecipeInput input;
        if (recipe instanceof CraftingRecipe) {
            int width = recipe instanceof ShapedRecipe shaped ? shaped.getWidth() : 3;
            while (put.size() % width != 0) put.add(ItemStack.EMPTY);
            input = CraftingInput.of(width, put.size() / width, put);
        } else if (recipe instanceof SingleItemRecipe || recipe instanceof AbstractCookingRecipe) {
            input = new SingleRecipeInput(put.get(0));
        } else {
            return "unasked";
        }
        var asked = (Recipe<RecipeInput>) recipe;
        return asked.matches(input, level) ? saved(asked.assemble(input, level.registryAccess()), level.registryAccess()) : "refused";
    }

    /** A recipe, with one thing to put in each place where the game's own ingredients allow it. */
    private void recipe(RecipeHolder<?> held) {
        Recipe<?> recipe = held.value();
        String type = String.valueOf(BuiltInRegistries.RECIPE_TYPE.getKey(recipe.getType()));
        String grid = "";
        try {
            boolean cooks = recipe instanceof AbstractCookingRecipe;
            if (cooks || recipe instanceof CraftingRecipe) {
                var places = recipe.getIngredients();
                int width = recipe instanceof ShapedRecipe shaped ? shaped.getWidth() : 3;
                List<String> put = new ArrayList<>();
                for (int i = 0; i < places.size(); i++) {
                    Ingredient ingredient = places.get(i);
                    if (ingredient.isEmpty()) continue;
                    ItemStack[] any = ingredient.getItems();
                    if (any.length == 0 || any[0].isEmpty()) { put.clear(); break; }
                    int slot = cooks ? 0 : i / width * 3 + i % width;
                    put.add(slot + "=" + BuiltInRegistries.ITEM.getKey(any[0].getItem()));
                }
                grid = String.join(",", put);
            }
        } catch (Throwable e) {
            System.out.println("mhask: " + held.id() + " does not say what it takes: " + e);
        }
        add("recipe", held.id(), type + "\t" + grid);
    }

    /** Every message the mods registered, as `protocol id`. */
    private void network() {
        try {
            var registered = Class.forName("net.neoforged.neoforge.network.registration.NetworkRegistry").getDeclaredField("PAYLOAD_REGISTRATIONS");
            registered.setAccessible(true);
            for (var protocol : ((Map<?, ?>) registered.get(null)).entrySet())
                for (Object id : ((Map<?, ?>) protocol.getValue()).keySet())
                    if (modded((ResourceLocation) id)) add("network", protocol.getKey().toString().toLowerCase() + " " + id, "");
        } catch (ReflectiveOperationException e) {
            throw new AssertionError(e);
        }
    }
}
