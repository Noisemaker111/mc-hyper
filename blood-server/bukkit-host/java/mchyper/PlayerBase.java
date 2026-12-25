package mchyper;

import java.util.Set;
import java.util.UUID;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.Server;
import org.bukkit.World;
import org.bukkit.entity.Player;
import org.bukkit.permissions.PermissibleBase;
import org.bukkit.permissions.Permission;
import org.bukkit.permissions.PermissionAttachment;
import org.bukkit.permissions.PermissionAttachmentInfo;
import org.bukkit.plugin.Plugin;

/** A joined player as plugins see them; {@code HostPlayer} stubs the rest of {@code Player}. */
public abstract class PlayerBase implements Player {
    private final String name;
    private final UUID id;
    private final int entity;
    private PermissibleBase permissions;

    protected PlayerBase(String name, UUID id, int entity) {
        this.name = name;
        this.id = id;
        this.entity = entity;
    }

    private double where(int field) { return Double.longBitsToDouble(Bridge.ask(Bridge.PLAYER, entity, field, 0, 0, 0)); }

    public int getEntityId() { return entity; }
    public World getWorld() { return getServer().getWorlds().get((int) Bridge.ask(Bridge.PLAYER, entity, 5, 0, 0, 0)); }
    public Location getLocation() {
        return new Location(getWorld(), where(0), where(1), where(2), (float) where(3), (float) where(4));
    }

    public Location getLocation(Location into) {
        if (into != null) {
            Location at = getLocation();
            into.setWorld(at.getWorld());
            into.set(at.getX(), at.getY(), at.getZ());
            into.setYaw(at.getYaw());
            into.setPitch(at.getPitch());
        }
        return into;
    }

    private PermissibleBase perms() {
        if (permissions == null) permissions = new PermissibleBase(this);
        return permissions;
    }

    public String getName() { return name; }
    public String getDisplayName() { return name; }
    public Component displayName() { return Component.text(name); }
    public UUID getUniqueId() { return id; }
    public Component name() { return Component.text(name); }
    public Server getServer() { return Bukkit.getServer(); }
    public boolean isOnline() { return true; }
    public Player getPlayer() { return this; }
    public void sendMessage(String message) { Log.send(name, message); }
    public void sendMessage(String... messages) { for (String m : messages) Log.send(name, m); }
    public void sendMessage(UUID sender, String message) { Log.send(name, message); }
    public void sendMessage(UUID sender, String... messages) { sendMessage(messages); }

    public boolean isOp() { return Log.ops.contains(name); }
    public void setOp(boolean value) { throw Log.missing("Player.setOp"); }
    public boolean isPermissionSet(String p) { return perms().isPermissionSet(p); }
    public boolean isPermissionSet(Permission p) { return perms().isPermissionSet(p); }
    public boolean hasPermission(String p) { return perms().hasPermission(p); }
    public boolean hasPermission(Permission p) { return perms().hasPermission(p); }
    public PermissionAttachment addAttachment(Plugin plugin, String n, boolean v) { return perms().addAttachment(plugin, n, v); }
    public PermissionAttachment addAttachment(Plugin plugin) { return perms().addAttachment(plugin); }
    public PermissionAttachment addAttachment(Plugin plugin, String n, boolean v, int ticks) { return perms().addAttachment(plugin, n, v, ticks); }
    public PermissionAttachment addAttachment(Plugin plugin, int ticks) { return perms().addAttachment(plugin, ticks); }
    public void removeAttachment(PermissionAttachment a) { perms().removeAttachment(a); }
    public void recalculatePermissions() { perms().recalculatePermissions(); }
    public Set<PermissionAttachmentInfo> getEffectivePermissions() { return perms().getEffectivePermissions(); }
}
