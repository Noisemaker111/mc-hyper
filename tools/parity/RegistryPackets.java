import it.unimi.dsi.fastutil.objects.Object2IntLinkedOpenHashMap;
import java.nio.file.*;
import java.util.*;
import net.fabricmc.fabric.impl.registry.sync.packet.DirectRegistryPacketHandler;
import net.fabricmc.fabric.impl.registry.sync.SyncCompletePayload;
import net.minecraft.resources.ResourceLocation;

// Encode two generations with Fabric's own packet handler. Verify both in Java.
public class RegistryPackets {
    public static void main(String[] args) throws Exception {
        var rows = new ArrayList<String>();
        for (int base : new int[]{7000, 9200}) {
            var entries = new Object2IntLinkedOpenHashMap<ResourceLocation>();
            entries.put(ResourceLocation.parse("minecraft:air"), 0);
            entries.put(ResourceLocation.parse("probe:switch"), base);
            entries.put(ResourceLocation.parse("probe:other"), base + 1);
            var receiver = new DirectRegistryPacketHandler();
            var key = ResourceLocation.parse("minecraft:item");
            new DirectRegistryPacketHandler().sendPacket(p -> {
                receiver.receivePayload(p);
                rows.add(base + "\t" + p.type().id() + "\t" + HexFormat.of().formatHex(p.data()));
            }, Map.of(key, entries));
            if (!receiver.isPacketFinished() || !entries.equals(receiver.getSyncedRegistryMap().get(key)))
                throw new AssertionError("Fabric round trip failed");
        }
        Files.write(Path.of("sync.tsv"), rows);
        System.out.println(SyncCompletePayload.ID.id());
    }
}
