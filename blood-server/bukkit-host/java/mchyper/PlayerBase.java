package mchyper;

import java.util.UUID;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.GameMode;
import org.bukkit.Location;
import org.bukkit.Server;
import org.bukkit.World;
import org.bukkit.entity.Player;

/** A joined player as plugins see them; {@code HostPlayer} stubs the rest of {@code Player}. */
public abstract class PlayerBase implements Player {
    private final String name;
    private final UUID id;
    private final int entity;
    /** The language the client announced, as {@code en_us}. */
    String locale = "en_us";

    protected PlayerBase(String name, UUID id, int entity) {
        this.name = name;
        this.id = id;
        this.entity = entity;
    }

    private double where(int field) { return Double.longBitsToDouble(Bridge.ask(Bridge.PLAYER, entity, field, 0, 0, 0)); }

    public int getEntityId() { return entity; }
    public World getWorld() { return getServer().getWorlds().get((int) Bridge.ask(Bridge.PLAYER, entity, 5, 0, 0, 0)); }
    @SuppressWarnings("deprecation")
    public GameMode getGameMode() { return GameMode.getByValue((int) Bridge.ask(Bridge.PLAYER, entity, 6, 0, 0, 0)); }

    public io.papermc.paper.threadedregions.scheduler.EntityScheduler getScheduler() {
        return new Regions.OfEntity((Regions.Global) Bukkit.getGlobalRegionScheduler(), () -> Bukkit.getOnlinePlayers().contains(this));
    }

    /** The command tree this server sends does not depend on permissions, so there is nothing to resend. */
    public void updateCommands() { }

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

    public String getName() { return name; }
    public String getDisplayName() { return name; }
    public java.util.Locale locale() { return java.util.Locale.forLanguageTag(locale.replace('_', '-')); }
    @SuppressWarnings("deprecation")
    public String getLocale() { return locale; }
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

    public org.bukkit.inventory.PlayerInventory getInventory() { return Menus.inventory(this); }
    public org.bukkit.inventory.InventoryView openInventory(org.bukkit.inventory.Inventory inventory) { return Menus.open(this, inventory); }
    public org.bukkit.inventory.InventoryView getOpenInventory() { return Menus.current(this); }
    public void closeInventory() { closeInventory(org.bukkit.event.inventory.InventoryCloseEvent.Reason.PLUGIN); }
    public void closeInventory(org.bukkit.event.inventory.InventoryCloseEvent.Reason reason) { Menus.close(this, reason); }
    public org.bukkit.inventory.ItemStack getItemInHand() { return getInventory().getItemInMainHand(); }
    public void setItemInHand(org.bukkit.inventory.ItemStack item) { getInventory().setItemInMainHand(item); }
    /** Nothing leaves a plugin window onto the cursor yet. */
    public org.bukkit.inventory.ItemStack getItemOnCursor() { return new org.bukkit.inventory.ItemStack(org.bukkit.Material.AIR); }
    /** The server sends every change a plugin makes. */
    public void updateInventory() { }

    public boolean isOp() { return Log.ops.contains(name); }
    public void setOp(boolean value) { throw Log.missing("Player.setOp"); }
}
