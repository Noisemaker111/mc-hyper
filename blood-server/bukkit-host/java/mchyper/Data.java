package mchyper;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.UncheckedIOException;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.function.Consumer;
import java.util.function.Supplier;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.NbtIo;
import org.bukkit.craftbukkit.persistence.CraftPersistentDataContainer;
import org.bukkit.craftbukkit.persistence.CraftPersistentDataTypeRegistry;

/**
 * What plugins keep on a player, a mob or a dropped item. CraftBukkit's own container, filled from the
 * {@code BukkitValues} the server read with it, holds and writes; {@link #flush} sends back what changed.
 */
final class Data {
    private static final CraftPersistentDataTypeRegistry types = new CraftPersistentDataTypeRegistry();
    /** By {@link PlayerBase}, or by the number of any other entity. */
    private static final Map<Object, Data> held = new LinkedHashMap<>();

    private final CraftPersistentDataContainer container = new CraftPersistentDataContainer(types);
    private final Consumer<String> keep;
    private CompoundTag sent;

    private Data(Consumer<String> keep) { this.keep = keep; }

    static CraftPersistentDataContainer of(PlayerBase player) {
        return of(player, () -> player.stored,
                hex -> Menus.tell(player, "data " + player.getUniqueId().toString().replace("-", "") + " " + hex));
    }

    static CraftPersistentDataContainer of(int entity) {
        return of(entity, () -> Menus.fetch(entity, -1), hex -> Menus.world("entitydata " + entity + " " + hex));
    }

    private static synchronized CraftPersistentDataContainer of(Object holder, Supplier<byte[]> stored, Consumer<String> keep) {
        Data data = held.get(holder);
        if (data == null) {
            data = new Data(keep);
            byte[] bytes = stored.get();
            if (bytes.length > 0) {
                try {
                    data.container.putAll(NbtIo.read(new DataInputStream(new ByteArrayInputStream(bytes))));
                } catch (IOException e) {
                    throw new UncheckedIOException(e);
                }
            }
            data.sent = data.container.toTagCompound().copy();
            held.put(holder, data);
        }
        return data.container;
    }

    /** How many holders there may be before the ones no longer in the world are let go. */
    private static int sweepAt = 64;

    private static boolean gone(Object holder) {
        return holder instanceof Integer id && Bridge.ask(Bridge.ITEM, id, 0, 0, 0, 0) == 0
                && Bridge.ask(Bridge.MOB, id, 0, 0, 0, 0) == 0;
    }

    static synchronized void flush() {
        if (held.size() > sweepAt) {
            held.keySet().removeIf(Data::gone);
            sweepAt = Math.max(64, held.size() * 2);
        }
        for (Data data : held.values()) {
            CompoundTag now = data.container.toTagCompound();
            if (now.equals(data.sent)) continue;
            data.sent = now.copy();
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            try {
                NbtIo.write(now, new DataOutputStream(bytes));
            } catch (IOException e) {
                throw new UncheckedIOException(e);
            }
            data.keep.accept(java.util.HexFormat.of().formatHex(bytes.toByteArray()));
        }
    }

    /** A player left; what their quit listeners stored is sent first. */
    static synchronized void forget(PlayerBase player) {
        flush();
        held.remove(player);
    }
}
