import com.google.gson.*;
import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.resources.ResourceLocation;
import net.neoforged.neoforge.network.payload.*;
import net.neoforged.neoforge.registries.RegistrySnapshot;

/** Decode every captured neoforge:frozen_registry packet with the pinned 21.1.268 codecs. */
public class StockFrozen {
    static byte[] hexBytes(String hex) {
        return HexFormat.of().parseHex(hex.trim());
    }

    static JsonArray idsToJson(Map<Integer, ResourceLocation> ids) {
        var array = new JsonArray();
        var sorted = new TreeMap<>(ids);
        for (var entry : sorted.entrySet()) {
            var obj = new JsonObject();
            obj.addProperty("id", entry.getKey());
            obj.addProperty("name", entry.getValue().toString());
            array.add(obj);
        }
        return array;
    }

    static JsonObject aliasesToJson(Map<ResourceLocation, ResourceLocation> aliases) {
        var obj = new JsonObject();
        for (var entry : aliases.entrySet()) {
            obj.addProperty(entry.getKey().toString(), entry.getValue().toString());
        }
        return obj;
    }

    static FriendlyByteBuf wrapped(byte[] bytes) {
        return new FriendlyByteBuf(Unpooled.wrappedBuffer(bytes));
    }

    /** Returns a malformed-control record; status is rejected only if decode (and full consumption) fails. */
    static JsonObject malformed(String name, String codec, byte[] bytes, boolean snapshotOnly) {
        var obj = new JsonObject();
        obj.addProperty("name", name);
        obj.addProperty("codec", codec);
        obj.addProperty("bytes", bytes.length);
        var buf = wrapped(bytes);
        try {
            if (snapshotOnly) {
                RegistrySnapshot.STREAM_CODEC.decode(buf);
            } else {
                FrozenRegistryPayload.STREAM_CODEC.decode(buf);
            }
            if (buf.isReadable()) {
                obj.addProperty("status", "rejected");
                obj.addProperty("error_class", "TrailingBytes");
                obj.addProperty("error_message", buf.readableBytes() + " unread trailing byte(s)");
            } else {
                obj.addProperty("status", "accepted");
            }
        } catch (RuntimeException failure) {
            obj.addProperty("status", "rejected");
            obj.addProperty("error_class", failure.getClass().getSimpleName());
            String message = failure.getMessage();
            obj.addProperty("error_message", message == null ? "" : message);
        } finally {
            buf.release();
        }
        return obj;
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("usage: StockFrozen <NeoProbe.json>");
        JsonObject capture;
        try (Reader reader = Files.newBufferedReader(Path.of(args[0]), StandardCharsets.UTF_8)) {
            capture = JsonParser.parseReader(reader).getAsJsonObject();
        }
        JsonArray packets = capture.getAsJsonArray("packets");

        JsonArray syncStartNames = new JsonArray();
        int syncStartPackets = 0;
        byte[] itemBytes = null;
        var registries = new TreeMap<String, JsonObject>();
        int frozenPackets = 0;
        int exactRoundtrips = 0;
        int semanticRoundtrips = 0;
        long totalIds = 0;
        long totalAliases = 0;

        for (int index = 0; index < packets.size(); index++) {
            JsonObject packet = packets.get(index).getAsJsonObject();
            String channel = packet.get("channel").getAsString();
            byte[] bytes = hexBytes(packet.get("hex").getAsString());
            if (channel.equals("neoforge:frozen_registry_sync_start")) {
                syncStartPackets++;
                var buf = wrapped(bytes);
                try {
                    var start = FrozenRegistrySyncStartPayload.STREAM_CODEC.decode(buf);
                    if (buf.isReadable()) throw new AssertionError("sync_start trailing bytes");
                    for (var name : start.toAccess()) syncStartNames.add(name.toString());
                } finally {
                    buf.release();
                }
                continue;
            }
            if (!channel.equals("neoforge:frozen_registry")) continue;
            frozenPackets++;

            FrozenRegistryPayload payload;
            var buf = wrapped(bytes);
            try {
                payload = FrozenRegistryPayload.STREAM_CODEC.decode(buf);
                if (buf.isReadable()) throw new AssertionError("frozen trailing bytes for " + payload.registryName());
            } finally {
                buf.release();
            }
            String registryName = payload.registryName().toString();
            if (registries.containsKey(registryName)) throw new AssertionError("duplicate frozen registry " + registryName);
            if (itemBytes == null && registryName.equals("minecraft:item")) itemBytes = bytes;

            // Invoke RegistrySnapshot.STREAM_CODEC directly on the snapshot slice of the same wire bytes.
            RegistrySnapshot standalone;
            var snapshotBuf = wrapped(bytes);
            try {
                ResourceLocation nameOnly = ResourceLocation.STREAM_CODEC.decode(snapshotBuf);
                if (!nameOnly.equals(payload.registryName())) throw new AssertionError("registry name mismatch");
                standalone = RegistrySnapshot.STREAM_CODEC.decode(snapshotBuf);
                if (snapshotBuf.isReadable()) throw new AssertionError("snapshot trailing bytes");
            } finally {
                snapshotBuf.release();
            }
            if (!standalone.getIds().equals(payload.snapshot().getIds())
                    || !standalone.getAliases().equals(payload.snapshot().getAliases())) {
                throw new AssertionError("standalone snapshot mismatch for " + registryName);
            }

            // Re-encode through FrozenRegistryPayload and re-decode semantically.
            byte[] reencoded;
            var outBuf = new FriendlyByteBuf(Unpooled.buffer());
            try {
                FrozenRegistryPayload.STREAM_CODEC.encode(outBuf, payload);
                reencoded = new byte[outBuf.readableBytes()];
                outBuf.readBytes(reencoded);
            } finally {
                outBuf.release();
            }
            if (Arrays.equals(reencoded, bytes)) exactRoundtrips++;
            var reBuf = wrapped(reencoded);
            try {
                var again = FrozenRegistryPayload.STREAM_CODEC.decode(reBuf);
                if (reBuf.isReadable()) throw new AssertionError("re-encoded trailing bytes");
                if (again.registryName().equals(payload.registryName())
                        && again.snapshot().getIds().equals(payload.snapshot().getIds())
                        && again.snapshot().getAliases().equals(payload.snapshot().getAliases())) {
                    semanticRoundtrips++;
                }
            } finally {
                reBuf.release();
            }

            var entry = new JsonObject();
            entry.addProperty("packet_index", index);
            entry.addProperty("id_count", payload.snapshot().getIds().size());
            entry.addProperty("alias_count", payload.snapshot().getAliases().size());
            entry.add("ids", idsToJson(payload.snapshot().getIds()));
            entry.add("aliases", aliasesToJson(payload.snapshot().getAliases()));
            registries.put(registryName, entry);
            totalIds += payload.snapshot().getIds().size();
            totalAliases += payload.snapshot().getAliases().size();
        }
        if (frozenPackets == 0) throw new AssertionError("no frozen_registry packets in capture");
        if (itemBytes == null) throw new AssertionError("no minecraft:item frozen packet for malformed controls");

        // Malformed controls derived from the real minecraft:item wire bytes (non-zero input).
        var malformed = new JsonArray();
        malformed.add(malformed("truncated-last-byte", "FrozenRegistryPayload",
                Arrays.copyOf(itemBytes, itemBytes.length - 1), false));
        malformed.add(malformed("truncated-half", "FrozenRegistryPayload",
                Arrays.copyOf(itemBytes, itemBytes.length / 2), false));
        malformed.add(malformed("truncated-varint", "FrozenRegistryPayload", new byte[]{(byte) 0x80}, false));
        malformed.add(malformed("empty", "FrozenRegistryPayload", new byte[0], false));
        byte[] trailing = Arrays.copyOf(itemBytes, itemBytes.length + 1);
        malformed.add(malformed("trailing-byte", "FrozenRegistryPayload", trailing, false));
        var badNameBuf = new FriendlyByteBuf(Unpooled.buffer());
        try {
            badNameBuf.writeUtf("minecraft:ITEM");
            badNameBuf.writeVarInt(0);
            badNameBuf.writeVarInt(0);
            byte[] badName = new byte[badNameBuf.readableBytes()];
            badNameBuf.getBytes(badNameBuf.readerIndex(), badName);
            malformed.add(malformed("invalid-registry-name", "FrozenRegistryPayload", badName, false));
        } finally {
            badNameBuf.release();
        }
        // Snapshot-only control: strip the registry name, then truncate the snapshot itself.
        var nameBuf = wrapped(itemBytes);
        byte[] snapshotBytes;
        try {
            ResourceLocation.STREAM_CODEC.decode(nameBuf);
            snapshotBytes = new byte[nameBuf.readableBytes()];
            nameBuf.readBytes(snapshotBytes);
        } finally {
            nameBuf.release();
        }
        malformed.add(malformed("snapshot-truncated-half", "RegistrySnapshot",
                Arrays.copyOf(snapshotBytes, snapshotBytes.length / 2), true));
        malformed.add(malformed("snapshot-empty", "RegistrySnapshot", new byte[0], true));

        // Positive alias control: this vanilla capture has zero aliases, so drive one alias
        // through RegistrySnapshot decode -> encode -> decode and require it to survive.
        byte[] aliasBytes;
        var aliasBuf = new FriendlyByteBuf(Unpooled.buffer());
        try {
            aliasBuf.writeVarInt(1);
            aliasBuf.writeVarInt(5);
            aliasBuf.writeUtf("probe:thing");
            aliasBuf.writeVarInt(1);
            aliasBuf.writeUtf("probe:old");
            aliasBuf.writeUtf("probe:thing");
            aliasBytes = new byte[aliasBuf.readableBytes()];
            aliasBuf.readBytes(aliasBytes);
        } finally {
            aliasBuf.release();
        }
        malformed.add(malformed("snapshot-alias-truncated", "RegistrySnapshot",
                Arrays.copyOf(aliasBytes, aliasBytes.length - 1), true));
        RegistrySnapshot aliasFirst;
        var aliasRead = wrapped(aliasBytes);
        try {
            aliasFirst = RegistrySnapshot.STREAM_CODEC.decode(aliasRead);
            if (aliasRead.isReadable()) throw new AssertionError("alias control trailing bytes");
        } finally {
            aliasRead.release();
        }
        RegistrySnapshot aliasSecond;
        var aliasOut = new FriendlyByteBuf(Unpooled.buffer());
        byte[] aliasReencoded;
        try {
            RegistrySnapshot.STREAM_CODEC.encode(aliasOut, aliasFirst);
            aliasReencoded = new byte[aliasOut.readableBytes()];
            aliasOut.readBytes(aliasReencoded);
        } finally {
            aliasOut.release();
        }
        var aliasReRead = wrapped(aliasReencoded);
        try {
            aliasSecond = RegistrySnapshot.STREAM_CODEC.decode(aliasReRead);
            if (aliasReRead.isReadable()) throw new AssertionError("alias re-encoded trailing bytes");
        } finally {
            aliasReRead.release();
        }
        boolean aliasRoundtrip = aliasSecond.getIds().equals(aliasFirst.getIds())
                && aliasSecond.getAliases().equals(aliasFirst.getAliases())
                && aliasSecond.getAliases().size() == 1;
        var aliasControl = new JsonObject();
        aliasControl.add("ids", idsToJson(aliasSecond.getIds()));
        aliasControl.add("aliases", aliasesToJson(aliasSecond.getAliases()));
        aliasControl.addProperty("roundtrip", aliasRoundtrip);
        aliasControl.addProperty("exact_bytes", Arrays.equals(aliasReencoded, aliasBytes));

        boolean syncMatches = syncStartPackets == 1 && syncStartNames.size() == registries.size();
        if (syncMatches) {
            var announced = new TreeSet<String>();
            for (var element : syncStartNames) announced.add(element.getAsString());
            syncMatches = announced.equals(registries.keySet());
        }

        var root = new JsonObject();
        root.addProperty("schema", "neoforge-frozen-registry/1");
        root.addProperty("neoforge", "21.1.268");
        root.addProperty("minecraft", "1.21.1");
        var source = new JsonObject();
        source.addProperty("packets", packets.size());
        source.addProperty("frozen_registry_packets", frozenPackets);
        source.addProperty("frozen_registry_sync_start_packets", syncStartPackets);
        if (capture.has("outcome")) source.addProperty("outcome", capture.get("outcome").getAsString());
        root.add("source", source);
        var syncStart = new JsonObject();
        syncStart.add("registries", syncStartNames);
        syncStart.addProperty("count", syncStartNames.size());
        syncStart.addProperty("matches_frozen", syncMatches);
        root.add("sync_start", syncStart);
        var registriesJson = new JsonObject();
        for (var entry : registries.entrySet()) registriesJson.add(entry.getKey(), entry.getValue());
        root.add("registries", registriesJson);
        var totals = new JsonObject();
        totals.addProperty("registries", registries.size());
        totals.addProperty("ids", totalIds);
        totals.addProperty("aliases", totalAliases);
        root.add("totals", totals);
        var roundtrip = new JsonObject();
        roundtrip.addProperty("frozen_packets", frozenPackets);
        roundtrip.addProperty("exact_bytes", exactRoundtrips);
        roundtrip.addProperty("semantic", semanticRoundtrips);
        root.add("roundtrip", roundtrip);
        root.add("alias_control", aliasControl);
        root.add("malformed", malformed);

        System.out.println(new GsonBuilder().setPrettyPrinting().create().toJson(root));
        // Keep the control honest in the exit code too: an accepted malformed case is a failure.
        for (var element : malformed) {
            if (element.getAsJsonObject().get("status").getAsString().equals("accepted")) {
                System.err.println("malformed control accepted: " + element);
                System.exit(2);
            }
        }
        System.err.println("decoded " + frozenPackets + " frozen packets, " + totalIds + " ids, "
                + totalAliases + " aliases; hex item packet " + ByteBufUtil.hexDump(Unpooled.wrappedBuffer(itemBytes)).substring(0, 32));
    }
}
