import io.netty.buffer.ByteBuf;
import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import it.unimi.dsi.fastutil.ints.Int2ObjectOpenHashMap;
import java.io.*;
import java.lang.invoke.MethodType;
import java.lang.reflect.*;
import java.nio.file.*;
import java.util.*;

/** Executes the original game classes. Resolve by name AND descriptor in MMT's side-specific index. */
public class StockInventory {
    static final Map<String, String[]> members = new HashMap<>();
    static final String GAME = "net/minecraft/network/protocol/game/";
    static final String SLOT = GAME + "ClientboundContainerSetSlotPacket";
    static final String CLICK = GAME + "ServerboundContainerClickPacket";
    static final String BUILTINS = "net/minecraft/core/registries/BuiltInRegistries";
    static final String STACK = "net/minecraft/world/item/ItemStack";
    static final String CODEC = "Lnet/minecraft/network/codec/StreamCodec;";
    static final String MODE = "net/minecraft/world/inventory/ClickType";
    static final String BUF = "net/minecraft/network/RegistryFriendlyByteBuf";
    static final ClassLoader LOADER = StockInventory.class.getClassLoader();

    static String[] resolve(String owner, String name, String desc) {
        String key = owner + "." + name + ":" + desc;
        return Objects.requireNonNull(members.get(key), key);
    }

    static Class<?> type(String[] row) throws Exception {
        return Class.forName(row[5].replace('/', '.'), true, LOADER);
    }

    static Object field(String owner, String name, String desc) throws Exception {
        var row = resolve(owner, name, desc);
        return type(row).getField(row[6]).get(null);
    }

    static Method method(String owner, String name, String desc) throws Exception {
        var row = resolve(owner, name, desc);
        return type(row).getMethod(row[6], MethodType.fromMethodDescriptorString(row[7], LOADER).parameterArray());
    }

    static Constructor<?> constructor(String owner, String desc) throws Exception {
        var row = resolve(owner, "<init>", desc);
        return type(row).getConstructor(MethodType.fromMethodDescriptorString(row[7], LOADER).parameterArray());
    }

    final Method encode = method("net/minecraft/network/codec/StreamEncoder", "encode", "(Ljava/lang/Object;Ljava/lang/Object;)V");
    final Method decode = method("net/minecraft/network/codec/StreamDecoder", "decode", "(Ljava/lang/Object;)Ljava/lang/Object;");
    final Constructor<?> buffer = constructor(BUF, "(Lio/netty/buffer/ByteBuf;Lnet/minecraft/core/RegistryAccess;)V");
    final Object registry = method("net/minecraft/core/RegistryAccess", "fromRegistryOfRegistries",
            "(Lnet/minecraft/core/Registry;)Lnet/minecraft/core/RegistryAccess$Frozen;").invoke(null,
            field(BUILTINS, "REGISTRY", "Lnet/minecraft/core/Registry;"));

    StockInventory() throws Exception {}

    String wire(Object codec, Object packet) throws Exception {
        ByteBuf buf = (ByteBuf) buffer.newInstance(Unpooled.buffer(), registry);
        try {
            encode.invoke(codec, buf, packet);
            String bytes = ByteBufUtil.hexDump(buf);
            Object decoded = decode.invoke(codec, buf);
            if (buf.isReadable()) throw new IOException("stock left trailing data");
            buf.clear();
            encode.invoke(codec, buf, decoded);
            if (!bytes.equals(ByteBufUtil.hexDump(buf))) throw new IOException("unstable stock codec");
            return bytes;
        } finally {
            buf.release();
        }
    }

    @SuppressWarnings("unchecked")
    void generate(PrintWriter out) throws Exception {
        var slot = constructor(SLOT, "(IIIL" + STACK + ";)V");
        var click = constructor(CLICK, "(IIIIL" + MODE + ";L" + STACK + ";Lit/unimi/dsi/fastutil/ints/Int2ObjectMap;)V");
        var stack = constructor(STACK, "(Lnet/minecraft/world/level/ItemLike;I)V");
        String content = GAME + "ClientboundContainerSetContentPacket";
        String list = "net/minecraft/core/NonNullList";
        var full = constructor(content, "(IIL" + list + ";L" + STACK + ";)V");
        var create = method(list, "create", "()L" + list + ";");
        Object contentCodec = field(content, "STREAM_CODEC", CODEC);
        Object slotCodec = field(SLOT, "STREAM_CODEC", CODEC);
        Object clickCodec = field(CLICK, "STREAM_CODEC", CODEC);
        Object empty = field(STACK, "EMPTY", "L" + STACK + ";");
        var items = (Iterable<?>) field(BUILTINS, "ITEM", "Lnet/minecraft/core/DefaultedRegistry;");
        var idOf = method("net/minecraft/core/Registry", "getId", "(Ljava/lang/Object;)I");
        Object[] modes = type(resolve(MODE, "", "")).getEnumConstants();
        for (Object item : items) {
            int id = (Integer) idOf.invoke(items, item);
            if (id == 0) continue;
            Object input = stack.newInstance(item, 1);
            for (int window : new int[]{0, 1, -1, -2}) {
                int index = window == -1 ? -1 : 36;
                out.println("slot " + window + " " + index + " " + id + " "
                        + wire(slotCodec, slot.newInstance(window, 127, index, input)) + " "
                        + wire(slotCodec, slot.newInstance(window, 128, index, empty)));
            }
            for (int window : new int[]{0, 1}) {
                var slots = (List<Object>) create.invoke(null);
                slots.addAll(Collections.nCopies(46, empty));
                slots.set(36, input);
                String before = wire(contentCodec, full.newInstance(window, 127, slots, empty));
                slots.set(36, empty);
                String after = wire(contentCodec, full.newInstance(window, 128, slots, input));
                out.println("content " + window + " 36 " + id + " " + before + " " + after);
            }
            for (Object mode : modes) {
                int ordinal = ((Enum<?>) mode).ordinal();
                var changes = new Int2ObjectOpenHashMap<Object>();
                changes.put(36, empty);
                out.println("click " + ordinal + " 36 " + id + " "
                        + wire(clickCodec, click.newInstance(0, 127, 36, 0, mode, input, changes)) + " "
                        + wire(clickCodec, click.newInstance(0, 128, 36, 0, mode, input, changes)));
            }
        }
        if (out.checkError()) throw new IOException("cannot write vectors");
    }

    void transfers(PrintWriter out) throws Exception {
        String slot = "net/minecraft/world/inventory/Slot";
        String stack = "L" + STACK + ";";
        var container = constructor("net/minecraft/world/SimpleContainer", "(I)V").newInstance(1);
        var target = constructor(slot, "(Lnet/minecraft/world/Container;III)V").newInstance(container, 0, 0, 0);
        var make = constructor(STACK, "(Lnet/minecraft/world/level/ItemLike;I)V");
        var limit = method(STACK, "getMaxStackSize", "()I");
        var count = method(STACK, "getCount", "()I");
        var set = method(slot, "set", "(" + stack + ")V");
        var get = method(slot, "getItem", "()" + stack);
        var take = method(slot, "safeTake", "(IILnet/minecraft/world/entity/player/Player;)" + stack);
        var insert = method(slot, "safeInsert", "(" + stack + "I)" + stack);
        var items = (Iterable<?>) field(BUILTINS, "ITEM", "Lnet/minecraft/core/DefaultedRegistry;");
        var idOf = method("net/minecraft/core/Registry", "getId", "(Ljava/lang/Object;)I");
        for (Object item : items) {
            int id = (Integer) idOf.invoke(items, item);
            if (id == 0) continue;
            int max = (Integer) limit.invoke(make.newInstance(item, 1));
            for (int before = 1; before <= max; before++) {
                for (int button : new int[]{0, 1}) {
                    set.invoke(target, make.newInstance(item, before));
                    int requested = button == 0 ? before : (before + 1) / 2;
                    Object cursor = take.invoke(target, requested, Integer.MAX_VALUE, null);
                    out.println(id + " " + max + " " + before + " 0 " + button + " "
                            + count.invoke(get.invoke(target)) + " " + count.invoke(cursor));
                }
            }
            for (int before : new TreeSet<>(List.of(0, 1, max - 1, max))) {
                for (int held : new TreeSet<>(List.of(1, max))) {
                    for (int button : new int[]{0, 1}) {
                        set.invoke(target, make.newInstance(item, before));
                        Object cursor = insert.invoke(target, make.newInstance(item, held), button == 0 ? held : 1);
                        out.println(id + " " + max + " " + before + " " + held + " " + button + " "
                                + count.invoke(get.invoke(target)) + " " + count.invoke(cursor));
                    }
                }
            }
        }
        if (out.checkError()) throw new IOException("cannot write transfer vectors");
    }

    // Enumerate all ternary grids. A and B are distinct ordinary registered items.
    // Shaped: AB / A_. Shapeless: (A or B), A, A.
    @SuppressWarnings("unchecked")
    void recipes(PrintWriter out, PrintWriter remainders) throws Exception {
        String base = "net/minecraft/world/item/crafting/";
        String list = "net/minecraft/core/NonNullList";
        String category = base + "CraftingBookCategory";
        String ingredient = base + "Ingredient";
        String input = base + "CraftingInput";
        String shaped = base + "ShapedRecipePattern";
        String shapeless = base + "ShapelessRecipe";
        var create = method(list, "create", "()L" + list + ";");
        var cells = (List<Object>) create.invoke(null);
        var mix = (List<Object>) create.invoke(null);
        var make = constructor(STACK, "(Lnet/minecraft/world/level/ItemLike;I)V");
        var items = ((Iterable<?>) field(BUILTINS, "ITEM", "Lnet/minecraft/core/DefaultedRegistry;")).iterator();
        items.next(); // air
        Object empty = field(STACK, "EMPTY", "L" + STACK + ";");
        Object a = make.newInstance(items.next(), 1);
        Object b = make.newInstance(items.next(), 1);
        var choices = method(ingredient, "of", "(Ljava/util/stream/Stream;)L" + ingredient + ";");
        Object onlyA = choices.invoke(null, List.of(a).stream());
        cells.add(onlyA);
        cells.add(choices.invoke(null, List.of(b).stream()));
        cells.add(onlyA);
        cells.add(method(ingredient, "of", "()L" + ingredient + ";").invoke(null));
        mix.add(choices.invoke(null, List.of(a,b).stream()));
        mix.add(onlyA);
        mix.add(onlyA);
        var pattern = constructor(shaped, "(IIL" + list + ";Ljava/util/Optional;)V")
                .newInstance(2, 2, cells, Optional.empty());
        var recipe = constructor(shapeless, "(Ljava/lang/String;L" + category + ";L" + STACK + ";L" + list + ";)V")
                .newInstance("", field(category, "MISC", "L" + category + ";"), b, mix);
        var grid = method(input, "of", "(IILjava/util/List;)L" + input + ";");
        var remaining = method(base + "Recipe", "getRemainingItems",
                "(L" + base + "RecipeInput;)L" + list + ";");
        var registry = (Iterable<?>) field(BUILTINS, "ITEM", "Lnet/minecraft/core/DefaultedRegistry;");
        var key = method("net/minecraft/core/Registry", "getKey", "(Ljava/lang/Object;)Lnet/minecraft/resources/ResourceLocation;");
        var itemOf = method(STACK, "getItem", "()Lnet/minecraft/world/item/Item;");
        var count = method(STACK, "getCount", "()I");
        for (Object item : registry) {
            Object single = grid.invoke(null, 1, 1, List.of(make.newInstance(item, 1)));
            var residue = (List<?>) remaining.invoke(recipe, single);
            if (!residue.isEmpty()) {
                Object result = residue.get(0);
                remainders.println(key.invoke(registry, item) + " " + key.invoke(registry, itemOf.invoke(result))
                        + " " + count.invoke(result));
            }
        }
        if (remainders.checkError()) throw new IOException("cannot write remainders");
        var matches = method(shaped, "matches", "(L" + input + ";)Z");
        var unordered = method(shapeless, "matches", "(L" + input + ";Lnet/minecraft/world/level/Level;)Z");
        for (int size : new int[]{2,3}) {
            for (int code = 0; code < Math.pow(3, size * size); code++) {
                var slots = new ArrayList<Object>();
                int value = code;
                for (int i = 0; i < size * size; i++, value /= 3)
                    slots.add(switch (value % 3) { case 1 -> a; case 2 -> b; default -> empty; });
                var actual = grid.invoke(null, size, size, slots);
                out.println(size + " " + code + " " + matches.invoke(pattern, actual) + " "
                        + unordered.invoke(recipe, actual, null));
            }
        }
        if (out.checkError()) throw new IOException("cannot write recipe cases");
    }

    // Exercise the real menu, including slot routing, merge order and fallback.
    void quickMoves(PrintWriter out) throws Exception {
        String inventory = "net/minecraft/world/entity/player/Inventory";
        String player = "Lnet/minecraft/world/entity/player/Player;";
        String base = "net/minecraft/world/inventory/";
        String menu = base + "CraftingMenu";
        String stack = "L" + STACK + ";";
        var bag = constructor(inventory, "(" + player + ")V");
        var makeMenu = constructor(menu, "(IL" + inventory + ";)V");
        var getSlot = method(base + "AbstractContainerMenu", "getSlot", "(I)L" + base + "Slot;");
        var read = method(base + "Slot", "getItem", "()" + stack);
        var write = method(base + "Slot", "set", "(" + stack + ")V");
        var move = method(menu, "quickMoveStack", "(" + player + "I)" + stack);
        var count = method(STACK, "getCount", "()I");
        var itemOf = method(STACK, "getItem", "()Lnet/minecraft/world/item/Item;");
        var make = constructor(STACK, "(Lnet/minecraft/world/level/ItemLike;I)V");
        var items = ((Iterable<?>) field(BUILTINS, "ITEM", "Lnet/minecraft/core/DefaultedRegistry;")).iterator();
        items.next();
        Object a = items.next();
        Object b = items.next();
        for (int source = 1; source < 46; source++) {
            for (int n : new int[]{1, 2, 32, 63, 64}) {
                for (int layout = 0; layout < 6; layout++) {
                    Object table = makeMenu.newInstance(1, bag.newInstance((Object) null));
                    Object[] slots = new Object[46];
                    int[] before = new int[46];
                    for (int i = 1; i < 46; i++) {
                        slots[i] = getSlot.invoke(table, i);
                        int value = switch (layout) {
                            case 0 -> 0;
                            case 1 -> i % 4 == 0 ? 63 : 0;
                            case 2 -> i % 3 == 0 ? 60 : -64;
                            case 3 -> i <= 9 ? -64 : 0;
                            case 4 -> -64;
                            default -> i % 5 == 0 ? 64 : (i % 2 == 0 ? -32 : 0);
                        };
                        if (i == source) value = n;
                        before[i] = value;
                        if (value != 0) write.invoke(slots[i], make.newInstance(value > 0 ? a : b, Math.abs(value)));
                    }
                    Object returned = move.invoke(table, null, source);
                    out.print(source + " " + count.invoke(returned));
                    for (int i = 1; i < 46; i++) out.print(" " + before[i]);
                    for (int i = 1; i < 46; i++) {
                        Object value = read.invoke(slots[i]);
                        int amount = (Integer) count.invoke(value);
                        out.print(" " + (itemOf.invoke(value) == b ? -amount : amount));
                    }
                    out.println();
                }
            }
        }
        if (out.checkError()) throw new IOException("cannot write quick moves");
    }

    public static void main(String[] args) throws Exception {
        try (var lines = Files.lines(Path.of(args[0]))) {
            lines.forEach(line -> {
                var row = line.split("\t", -1);
                members.put(row[1] + "." + row[2] + ":" + row[3], row);
            });
        }
        method("net/minecraft/SharedConstants", "tryDetectVersion", "()V").invoke(null);
        method("net/minecraft/server/Bootstrap", "bootStrap", "()V").invoke(null);
        var stock = new StockInventory();
        try (var out = new PrintWriter(Files.newBufferedWriter(Path.of(args[5])))) {
            stock.quickMoves(out);
        }
        try (var out = new PrintWriter(Files.newBufferedWriter(Path.of(args[1])))) {
            stock.generate(out);
        }
        try (var out = new PrintWriter(Files.newBufferedWriter(Path.of(args[2])))) {
            stock.transfers(out);
        }
        try (var out = new PrintWriter(Files.newBufferedWriter(Path.of(args[3])));
             var remaining = new PrintWriter(Files.newBufferedWriter(Path.of(args[4])))) {
            stock.recipes(out, remaining);
        }
    }
}
