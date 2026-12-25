package mchyper;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.UncheckedIOException;
import java.util.LinkedHashMap;
import java.util.Map;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.NbtIo;
import org.bukkit.craftbukkit.persistence.CraftPersistentDataContainer;
import org.bukkit.craftbukkit.persistence.CraftPersistentDataTypeRegistry;

/**
 * What plugins keep on a player. CraftBukkit's own container, filled from the {@code BukkitValues} of the
 * player's file, which the server holds, hands over at join and writes; {@link #flush} sends back what changed.
 */
final class Data {
    private static final CraftPersistentDataTypeRegistry types = new CraftPersistentDataTypeRegistry();
    private static final Map<PlayerBase, Data> held = new LinkedHashMap<>();

    private final CraftPersistentDataContainer container = new CraftPersistentDataContainer(types);
    private CompoundTag sent;

    static synchronized CraftPersistentDataContainer of(PlayerBase player) {
        Data data = held.get(player);
        if (data == null) {
            data = new Data();
            byte[] bytes = player.stored;
            if (bytes.length > 0) {
                try {
                    data.container.putAll(NbtIo.read(new DataInputStream(new ByteArrayInputStream(bytes))));
                } catch (IOException e) {
                    throw new UncheckedIOException(e);
                }
            }
            data.sent = data.container.toTagCompound().copy();
            held.put(player, data);
        }
        return data.container;
    }

    static synchronized void flush() {
        for (var entry : held.entrySet()) {
            Data data = entry.getValue();
            CompoundTag now = data.container.toTagCompound();
            if (now.equals(data.sent)) continue;
            data.sent = now.copy();
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            try {
                NbtIo.write(now, new DataOutputStream(bytes));
            } catch (IOException e) {
                throw new UncheckedIOException(e);
            }
            Menus.tell(entry.getKey(), "data " + entry.getKey().getUniqueId().toString().replace("-", "") + " "
                    + java.util.HexFormat.of().formatHex(bytes.toByteArray()));
        }
    }

    /** A player left; what their quit listeners stored is sent first. */
    static synchronized void forget(PlayerBase player) {
        flush();
        held.remove(player);
    }
}
