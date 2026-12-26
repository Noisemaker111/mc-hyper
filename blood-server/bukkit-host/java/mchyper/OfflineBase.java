package mchyper;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.UUID;
import org.bukkit.Bukkit;
import org.bukkit.OfflinePlayer;
import org.bukkit.entity.Player;

/**
 * A player who may not be online, known from the server's {@code usercache.json} and playerdata files;
 * {@code HostOfflinePlayer} stubs the rest of {@code OfflinePlayer}.
 */
public abstract class OfflineBase implements OfflinePlayer {
    private final UUID id;
    private final String name;

    /** Makes a {@code HostOfflinePlayer}, which is generated from this class. */
    static java.util.function.BiFunction<UUID, String, OfflinePlayer> make;

    protected OfflineBase(UUID id, String name) {
        this.id = id;
        this.name = name;
    }

    public UUID getUniqueId() { return id; }
    public String getName() { return name; }
    public boolean isOnline() { return Bukkit.getPlayer(id) != null; }
    public boolean isConnected() { return isOnline(); }
    public Player getPlayer() { return Bukkit.getPlayer(id); }
    public boolean hasPlayedBefore() { return data(id).exists(); }
    /** When the server last saved the player; 0 for one it never saw. */
    /** Where the server last saved the player; null for one it never saw. */
    public org.bukkit.Location getLocation() {
        File saved = data(id);
        if (!saved.exists()) return null;
        try {
            var tag = net.minecraft.nbt.NbtIo.readCompressed(saved.toPath(), net.minecraft.nbt.NbtAccounter.unlimitedHeap());
            var at = tag.getList("Pos", 6);
            var turned = tag.getList("Rotation", 5);
            int dim = switch (tag.getString("Dimension")) { case "minecraft:the_nether" -> 1; case "minecraft:the_end" -> 2; default -> 0; };
            return new org.bukkit.Location(Bukkit.getWorlds().get(dim), at.getDouble(0), at.getDouble(1), at.getDouble(2),
                    turned.getFloat(0), turned.getFloat(1));
        } catch (java.io.IOException e) {
            throw new java.io.UncheckedIOException(e);
        }
    }
    public long getLastPlayed() { return data(id).lastModified(); }
    public boolean isOp() { return name != null && Log.ops.contains(name); }
    public com.destroystokyo.paper.profile.PlayerProfile getPlayerProfile() { return Bukkit.createProfile(id, name); }

    @Override public boolean equals(Object other) { return other instanceof OfflinePlayer player && player.getUniqueId().equals(id); }
    @Override public int hashCode() { return id.hashCode(); }
    @Override public String toString() { return "OfflinePlayer[" + id + "]"; }

    static File data(UUID id) {
        return new File(Bukkit.getWorlds().get(0).getWorldFolder(), "playerdata/" + id + ".dat");
    }

    /** The name and id `usercache.json` holds for this name or, when the name is null, this id. */
    static JsonObject cached(File server, String name, UUID id) {
        File cache = new File(server, "usercache.json");
        if (!cache.isFile()) return null;
        try {
            JsonArray entries = JsonParser.parseString(Files.readString(cache.toPath(), StandardCharsets.UTF_8)).getAsJsonArray();
            for (var element : entries) {
                JsonObject entry = element.getAsJsonObject();
                if (name != null ? entry.get("name").getAsString().equalsIgnoreCase(name)
                        : entry.get("uuid").getAsString().equals(id.toString())) return entry;
            }
            return null;
        } catch (IOException e) {
            throw new java.io.UncheckedIOException(e);
        }
    }
}
