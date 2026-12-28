package mhask;

import com.mojang.brigadier.arguments.StringArgumentType;
import com.mojang.brigadier.exceptions.CommandSyntaxException;
import com.mojang.brigadier.tree.ArgumentCommandNode;
import com.mojang.brigadier.tree.CommandNode;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.HexFormat;
import java.util.function.Function;
import java.util.function.Supplier;
import com.mojang.serialization.Codec;
import net.minecraft.core.component.DataComponentType;
import net.minecraft.world.item.crafting.RecipeType;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.storage.loot.LootTable;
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
import net.neoforged.neoforge.fluids.capability.IFluidHandler;
import net.neoforged.neoforge.fluids.FluidStack;
import net.neoforged.neoforge.capabilities.Capabilities;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.Item;
import net.minecraft.core.Direction;
import net.minecraft.commands.arguments.coordinates.BlockPosArgument;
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
 * `/mhask recipe <id>` answers what one recipe holds and makes, by the mods' own code; `/mhask feed <pos>` fills a
 * machine through the ports every mod shares (items, fluids, energy) and `/mhask holds <pos>` says what those ports hold. With `-Dmhask.list=true`, which
 * only the recorder sets on stock, it also writes everything the mods registered to `mhask.tsv`: one line a thing,
 * `kind, name, more`.
 */
@Mod("mhask")
public class Asker {
    private final List<String> lines = new ArrayList<>();

    public Asker() {
        NeoForge.EVENT_BUS.addListener(RegisterCommandsEvent.class, event -> event.getDispatcher().register(Commands.literal("mhask")
            .then(Commands.literal("recipe").then(Commands.argument("id", ResourceLocationArgument.id())
                .executes(context -> tell(context.getSource(), said(context.getSource(), ResourceLocationArgument.getId(context, "id"))))))
            .then(Commands.literal("feed").then(Commands.argument("pos", BlockPosArgument.blockPos())
                .executes(context -> tell(context.getSource(), feed(context.getSource().getLevel(), BlockPosArgument.getBlockPos(context, "pos"))))))
            .then(Commands.literal("holds").then(Commands.argument("pos", BlockPosArgument.blockPos())
                .executes(context -> tell(context.getSource(), holds(context.getSource().getLevel(), BlockPosArgument.getBlockPos(context, "pos"))))))
            .then(Commands.literal("facts").then(Commands.argument("kind", StringArgumentType.word()).then(Commands.argument("ids", StringArgumentType.greedyString())
                .executes(context -> tell(context.getSource(), facts(context.getSource().getServer(), StringArgumentType.getString(context, "kind"), StringArgumentType.getString(context, "ids")))))))
            .then(Commands.literal("try").then(Commands.argument("command", StringArgumentType.greedyString())
                .executes(context -> attempt(context.getSource(), StringArgumentType.getString(context, "command")))))));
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
     * Runs a command as the list names it, `<name>` where it takes an argument: each argument is the first thing the
     * command itself suggests there, else the first example of its kind. What the command says follows.
     */
    private static int attempt(CommandSourceStack source, String listed) {
        var dispatcher = source.getServer().getCommands().getDispatcher();
        CommandNode<CommandSourceStack> node = dispatcher.getRoot();
        StringBuilder line = new StringBuilder();
        for (String word : listed.split(" ")) {
            boolean argument = word.startsWith("<");
            node = node.getChild(argument ? word.substring(1, word.length() - 1) : word);
            if (node == null) return tell(source, "unrunnable: no " + word);
            String said = word;
            if (argument) {
                String from = line.isEmpty() ? "" : line + " ";
                said = dispatcher.getCompletionSuggestions(dispatcher.parse(from, source)).join().getList().stream()
                    .map(suggestion -> suggestion.getText()).sorted().findFirst()
                    .orElse(((ArgumentCommandNode<CommandSourceStack, ?>) node).getType().getExamples().stream().findFirst().orElse("0"));
            }
            line.append(line.isEmpty() ? "" : " ").append(said);
        }
        var parsed = dispatcher.parse(line.toString(), source);
        if (parsed.getReader().canRead() || parsed.getContext().getCommand() == null) return tell(source, "unrunnable: " + line);
        tell(source, "ran " + line + ": ");
        // Run here and now: one queued behind this command says its piece after the answer has gone.
        try {
            dispatcher.execute(parsed);
        } catch (CommandSyntaxException e) {
            tell(source, "refused: " + e.getMessage());
        } catch (RuntimeException e) {
            tell(source, "threw " + e.getClass().getName());
        }
        return 1;
    }

    /** Everything a server uses of each item or block named: `id~field=value~...` a thing, `|` between things. */
    private static String facts(MinecraftServer server, String kind, String ids) {
        StringBuilder out = new StringBuilder();
        for (String id : ids.split(" ")) {
            ResourceLocation name = ResourceLocation.parse(id);
            out.append(out.isEmpty() ? "" : "|").append(id);
            if (kind.equals("item")) item(out, server, BuiltInRegistries.ITEM.get(name));
            else block(out, server, BuiltInRegistries.BLOCK.get(name));
        }
        return out.toString();
    }

    private static void fact(StringBuilder out, String field, Supplier<String> ask) {
        out.append('~').append(field).append('=').append(tried(ask));
    }

    /** The class and those above it up to the game's own base: who shares what using the thing does. */
    private static String classes(Object thing, Class<?> base) {
        StringBuilder out = new StringBuilder();
        for (Class<?> c = thing.getClass(); c != base && c != null; c = c.getSuperclass()) out.append(c.getName()).append('>');
        return out.append(base.getSimpleName()).toString();
    }

    private static String sorted(java.util.stream.Stream<String> all) {
        return all.sorted().collect(java.util.stream.Collectors.joining(","));
    }

    private static <T> String encoded(Codec<T> codec, T value, HolderLookup.Provider registries) {
        return codec.encodeStart(registries.createSerializationContext(NbtOps.INSTANCE), value).getOrThrow().toString();
    }

    private static String short_(String text) {
        return digest(text).substring(0, 12);
    }

    @SuppressWarnings("unchecked")
    private static void item(StringBuilder out, MinecraftServer server, Item item) {
        var registries = server.registryAccess();
        ItemStack stack = new ItemStack(item);
        fact(out, "class", () -> classes(item, Item.class));
        fact(out, "stack", () -> "" + stack.getMaxStackSize());
        fact(out, "durability", () -> "" + stack.getMaxDamage());
        fact(out, "enchantability", () -> "" + stack.getEnchantmentValue());
        fact(out, "burn", () -> "" + stack.getBurnTime(RecipeType.SMELTING));
        fact(out, "remainder", () -> stack.hasCraftingRemainingItem() ? saved(stack.getCraftingRemainingItem(), registries) : "nothing");
        fact(out, "use", () -> stack.getUseAnimation() + ":" + tried(() -> "" + stack.getUseDuration(null)));
        fact(out, "tags", () -> short_(sorted(stack.getTags().map(tag -> tag.location().toString()))));
        // Food, tool rules, attributes and the rest are components: each by name, so a difference says which.
        fact(out, "components", () -> sorted(stack.getComponents().stream().map(held -> {
            var type = (DataComponentType<Object>) held.type();
            var key = BuiltInRegistries.DATA_COMPONENT_TYPE.getKey(type);
            String is = type.codec() == null ? "" : ":" + tried(() -> short_(encoded(type.codec(), held.value(), registries)));
            return key + is;
        })));
    }

    private static void block(StringBuilder out, MinecraftServer server, Block block) {
        var registries = server.registryAccess();
        var states = block.getStateDefinition().getPossibleStates();
        var at = BlockPos.ZERO;
        var nowhere = EmptyBlockGetter.INSTANCE;
        fact(out, "class", () -> classes(block, Block.class));
        fact(out, "states", () -> states.size() + ":" + short_(sorted(block.getStateDefinition().getProperties().stream()
            .map(p -> p.getName() + p.getPossibleValues().size()))));
        fact(out, "default", () -> "" + states.indexOf(block.defaultBlockState()));
        over(out, states, "shape", s -> s.getShape(nowhere, at).toAabbs().toString());
        over(out, states, "collision", s -> s.getCollisionShape(nowhere, at).toAabbs().toString());
        over(out, states, "hardness", s -> "" + s.getDestroySpeed(nowhere, at));
        over(out, states, "light", s -> "" + s.getLightEmission(nowhere, at));
        over(out, states, "shade", s -> s.getLightBlock(nowhere, at) + " " + s.propagatesSkylightDown(nowhere, at) + " " + s.canOcclude());
        over(out, states, "tool", s -> "" + s.requiresCorrectToolForDrops());
        over(out, states, "push", s -> "" + s.getPistonPushReaction());
        over(out, states, "sound", s -> {
            var sound = s.getSoundType();
            return sound.getVolume() + " " + sound.getPitch() + " " + sound.getBreakSound().getLocation() + " " + sound.getStepSound().getLocation()
                + " " + sound.getPlaceSound().getLocation() + " " + sound.getHitSound().getLocation() + " " + sound.getFallSound().getLocation();
        });
        over(out, states, "solidity", s -> s.canBeReplaced() + " " + s.isSignalSource() + " " + s.hasAnalogOutputSignal() + " " + s.isRandomlyTicking()
            + " " + BuiltInRegistries.FLUID.getKey(s.getFluidState().getType()) + " " + s.instrument() + " " + s.ignitedByLava());
        over(out, states, "map", s -> "" + s.getMapColor(nowhere, at).id);
        fact(out, "resistance", () -> "" + block.getExplosionResistance());
        fact(out, "friction", () -> "" + block.getFriction());
        fact(out, "speed", () -> block.getSpeedFactor() + " " + block.getJumpFactor());
        over(out, states, "fire", s -> s.getFlammability(nowhere, at, Direction.UP) + " " + s.getFireSpreadSpeed(nowhere, at, Direction.UP));
        fact(out, "tags", () -> short_(sorted(block.defaultBlockState().getTags().map(tag -> tag.location().toString()))));
        fact(out, "loot", () -> {
            var key = block.getLootTable();
            return key.location() + ":" + short_(encoded(LootTable.DIRECT_CODEC, server.reloadableRegistries().getLootTable(key), server.reloadableRegistries().get()));
        });
    }

    /** One fact of a block, over every state it can be in, in the game's order. */
    private static void over(StringBuilder out, List<BlockState> states, String field, Function<BlockState, String> ask) {
        fact(out, field, () -> {
            StringBuilder all = new StringBuilder();
            for (BlockState state : states) all.append(ask.apply(state)).append(';');
            return short_(all.toString());
        });
    }

    private static int tell(CommandSourceStack source, String said) {
        source.sendSuccess(() -> Component.literal(said), false);
        return 1;
    }

    /** What ports are offered on: no side, then each of the six. */
    private static final Direction[] SIDES = { null, Direction.DOWN, Direction.UP, Direction.NORTH, Direction.SOUTH, Direction.WEST, Direction.EAST };

    /** Things machines commonly take; each slot gets the first it will have. */
    private static final Item[] FOOD = { Items.RAW_IRON, Items.IRON_INGOT, Items.COBBLESTONE, Items.OAK_LOG, Items.WHEAT, Items.WHEAT_SEEDS,
        Items.REDSTONE, Items.SAND, Items.COAL, Items.BONE_MEAL, Items.GLASS_BOTTLE, Items.BUCKET };

    private static String feed(Level level, BlockPos pos) {
        int energy = 0, fluid = 0, items = 0;
        for (Direction side : SIDES) {
            var power = level.getCapability(Capabilities.EnergyStorage.BLOCK, pos, side);
            if (power != null) energy += power.receiveEnergy(Integer.MAX_VALUE, false);
            var tanks = level.getCapability(Capabilities.FluidHandler.BLOCK, pos, side);
            if (tanks != null)
                for (var poured : new FluidStack[] { new FluidStack(Fluids.WATER, 4000), new FluidStack(Fluids.LAVA, 4000) })
                    fluid += tanks.fill(poured, IFluidHandler.FluidAction.EXECUTE);
            var slots = level.getCapability(Capabilities.ItemHandler.BLOCK, pos, side);
            if (slots != null)
                for (int slot = 0; slot < Math.min(slots.getSlots(), 54); slot++)
                    for (Item food : FOOD) {
                        int taken = 16 - slots.insertItem(slot, new ItemStack(food, 16), false).getCount();
                        items += taken;
                        if (taken > 0) break;
                    }
        }
        return "fed energy=" + energy + " fluid=" + fluid + " items=" + items;
    }

    private static String holds(Level level, BlockPos pos) {
        StringBuilder out = new StringBuilder("holds");
        for (Direction side : SIDES) {
            var power = level.getCapability(Capabilities.EnergyStorage.BLOCK, pos, side);
            var tanks = level.getCapability(Capabilities.FluidHandler.BLOCK, pos, side);
            var slots = level.getCapability(Capabilities.ItemHandler.BLOCK, pos, side);
            if (power == null && tanks == null && slots == null) continue;
            out.append(' ').append(side == null ? "any" : side.getName()).append('{');
            if (power != null) out.append("energy=").append(power.getEnergyStored()).append('/').append(power.getMaxEnergyStored()).append(';');
            if (tanks != null) {
                out.append("fluids=");
                for (int tank = 0; tank < tanks.getTanks(); tank++) {
                    FluidStack in = tanks.getFluidInTank(tank);
                    out.append(BuiltInRegistries.FLUID.getKey(in.getFluid())).append(':').append(in.getAmount()).append('/').append(tanks.getTankCapacity(tank)).append(',');
                }
                out.append(';');
            }
            if (slots != null) {
                out.append("slots=").append(slots.getSlots()).append(':');
                for (int slot = 0; slot < slots.getSlots(); slot++) {
                    ItemStack in = slots.getStackInSlot(slot);
                    if (!in.isEmpty()) out.append(slot).append('=').append(in.getCount()).append('*').append(BuiltInRegistries.ITEM.getKey(in.getItem())).append(',');
                }
            }
            out.append('}');
        }
        return out.toString();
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
