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

    void generate(PrintWriter out) throws Exception {
        var slot = constructor(SLOT, "(IIIL" + STACK + ";)V");
        var click = constructor(CLICK, "(IIIIL" + MODE + ";L" + STACK + ";Lit/unimi/dsi/fastutil/ints/Int2ObjectMap;)V");
        var stack = constructor(STACK, "(Lnet/minecraft/world/level/ItemLike;I)V");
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
        var insert = method(slot, "safeInsert", "(" + stack + "I)" + stack);
        var items = (Iterable<?>) field(BUILTINS, "ITEM", "Lnet/minecraft/core/DefaultedRegistry;");
        var idOf = method("net/minecraft/core/Registry", "getId", "(Ljava/lang/Object;)I");
        for (Object item : items) {
            int id = (Integer) idOf.invoke(items, item);
            if (id == 0) continue;
            int max = (Integer) limit.invoke(make.newInstance(item, 1));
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
        try (var out = new PrintWriter(Files.newBufferedWriter(Path.of(args[1])))) {
            stock.generate(out);
        }
        try (var out = new PrintWriter(Files.newBufferedWriter(Path.of(args[2])))) {
            stock.transfers(out);
        }
    }
}
