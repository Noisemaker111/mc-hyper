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
        // Asked at login, before the server has written this player's file.
        playedBefore = OfflineBase.data(id).exists();
    }

    private final boolean playedBefore;
    public boolean hasPlayedBefore() { return playedBefore; }
    /** The {@code BukkitValues} the server held when the player joined; they are gone from it once they leave. */
    byte[] stored;
    /** The scoreboard shown when it is not the main one. */
    Object board;

    public org.bukkit.scoreboard.Scoreboard getScoreboard() { return Boards.of(this); }
    public void setScoreboard(org.bukkit.scoreboard.Scoreboard board) { Boards.show(this, board); }

    public org.bukkit.persistence.PersistentDataContainer getPersistentDataContainer() { return Data.of(this); }
    public org.bukkit.entity.EntityType getType() { return org.bukkit.entity.EntityType.PLAYER; }
    /** No plugin can hide a player here. */
    public boolean canSee(Player other) { return true; }
    public void showBossBar(net.kyori.adventure.bossbar.BossBar bar) { Bars.show(this, bar); }
    public void hideBossBar(net.kyori.adventure.bossbar.BossBar bar) { Bars.hide(this, bar); }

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

    public double getHealth() { return where(9); }
    public double getMaxHealth() { return 20; }

    public <T> void playEffect(Location at, org.bukkit.Effect effect, T data) {
        int value = data == null ? 0 : org.bukkit.craftbukkit.CraftEffect.getDataValue(effect, data);
        Packets.send(this, new net.minecraft.network.protocol.game.ClientboundLevelEventPacket(effect.getId(),
                new net.minecraft.core.BlockPos(at.getBlockX(), at.getBlockY(), at.getBlockZ()), value, false));
    }

    /** Nothing gives a player their own time or weather, or a mount. */
    public boolean isPlayerTimeRelative() { return true; }
    public long getPlayerTimeOffset() { return 0; }
    public org.bukkit.WeatherType getPlayerWeather() { return null; }
    public org.bukkit.entity.Entity getVehicle() { return null; }
    public int getFoodLevel() { return (int) Bridge.ask(Bridge.PLAYER, entity, 10, 0, 0, 0); }
    public int getLevel() { return (int) Bridge.ask(Bridge.PLAYER, entity, 12, 0, 0, 0); }
    /** Who last hurt this player, since they last respawned. */
    Player killer;
    public Player getKiller() { return killer; }
    public void setHealth(double health) {
        if (health < 0 || health > getMaxHealth()) throw new IllegalArgumentException("Health must be between 0 and 20: " + health);
        Menus.tell(this, "vitals " + (float) health + " " + getFoodLevel());
        Bridge.ask(Bridge.ACT, 0, 0, 0, 0, 0);
    }
    public void setFoodLevel(int food) {
        Menus.tell(this, "vitals " + (float) getHealth() + " " + food);
        Bridge.ask(Bridge.ACT, 0, 0, 0, 0, 0);
    }

    /** What plugins hang on a player, kept by id until the server stops, as CraftBukkit keeps it. */
    private static final org.bukkit.metadata.MetadataStoreBase<Player> metadata = new org.bukkit.metadata.MetadataStoreBase<>() {
        protected String disambiguate(Player player, String key) { return player.getUniqueId() + ":" + key; }
    };
    public void setMetadata(String key, org.bukkit.metadata.MetadataValue value) { metadata.setMetadata(this, key, value); }
    public java.util.List<org.bukkit.metadata.MetadataValue> getMetadata(String key) { return metadata.getMetadata(this, key); }
    public boolean hasMetadata(String key) { return metadata.hasMetadata(this, key); }
    public void removeMetadata(String key, org.bukkit.plugin.Plugin plugin) { metadata.removeMetadata(this, key, plugin); }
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
    public org.bukkit.inventory.ItemStack getItemOnCursor() {
        return Menus.cursor(this);
    }
    public void setItemOnCursor(org.bukkit.inventory.ItemStack item) {
        Menus.tell(this, "cursor " + Menus.wire(item == null ? new org.bukkit.inventory.ItemStack(org.bukkit.Material.AIR) : item));
        Bridge.ask(Bridge.ACT, 0, 0, 0, 0, 0);
    }
    /** The server sends every change a plugin makes. */
    public void updateInventory() { }

    // ---- what the player sees and hears --------------------------------------------------

    public void sendActionBar(Component text) { Packets.actionBar(this, text); }
    @SuppressWarnings("deprecation")
    public void sendActionBar(String text) { Packets.actionBar(this, Packets.legacy(text)); }
    @SuppressWarnings("deprecation")
    public void sendActionBar(char code, String text) { sendActionBar(org.bukkit.ChatColor.translateAlternateColorCodes(code, text)); }
    public void sendActionBar(net.md_5.bungee.api.chat.BaseComponent... text) {
        sendActionBar(net.md_5.bungee.api.chat.BaseComponent.toLegacyText(text));
    }

    public <T> void sendTitlePart(net.kyori.adventure.title.TitlePart<T> part, T value) {
        if (part == net.kyori.adventure.title.TitlePart.TITLE) {
            Packets.send(this, new net.minecraft.network.protocol.game.ClientboundSetTitleTextPacket(Packets.vanilla((Component) value)));
        } else if (part == net.kyori.adventure.title.TitlePart.SUBTITLE) {
            Packets.send(this, new net.minecraft.network.protocol.game.ClientboundSetSubtitleTextPacket(Packets.vanilla((Component) value)));
        } else {
            net.kyori.adventure.title.Title.Times times = (net.kyori.adventure.title.Title.Times) value;
            titleTimes((int) (times.fadeIn().toMillis() / 50), (int) (times.stay().toMillis() / 50), (int) (times.fadeOut().toMillis() / 50));
        }
    }

    private void titleTimes(int fadeIn, int stay, int fadeOut) {
        Packets.send(this, new net.minecraft.network.protocol.game.ClientboundSetTitlesAnimationPacket(fadeIn, stay, fadeOut));
    }

    @SuppressWarnings("deprecation")
    public void sendTitle(String title, String subtitle, int fadeIn, int stay, int fadeOut) {
        titleTimes(fadeIn, stay, fadeOut);
        sendTitlePart(net.kyori.adventure.title.TitlePart.SUBTITLE, Packets.legacy(subtitle));
        sendTitlePart(net.kyori.adventure.title.TitlePart.TITLE, Packets.legacy(title));
    }

    @SuppressWarnings("deprecation")
    public void sendTitle(String title, String subtitle) { sendTitle(title, subtitle, 10, 70, 20); }
    public void clearTitle() { Packets.send(this, new net.minecraft.network.protocol.game.ClientboundClearTitlesPacket(false)); }
    public void resetTitle() { Packets.send(this, new net.minecraft.network.protocol.game.ClientboundClearTitlesPacket(true)); }

    public void sendPlayerListHeaderAndFooter(Component header, Component footer) {
        Packets.send(this, new net.minecraft.network.protocol.game.ClientboundTabListPacket(Packets.vanilla(header), Packets.vanilla(footer)));
    }

    @SuppressWarnings("deprecation")
    public void setPlayerListHeaderFooter(String header, String footer) {
        sendPlayerListHeaderAndFooter(Packets.legacy(header), Packets.legacy(footer));
    }

    private void sound(String key, org.bukkit.SoundCategory category, Location at, float volume, float pitch, long seed) {
        Packets.sound(this, key, net.minecraft.sounds.SoundSource.valueOf(category.name()), at.getX(), at.getY(), at.getZ(), volume, pitch, seed);
    }

    private static long seed() { return java.util.concurrent.ThreadLocalRandom.current().nextLong(); }

    public void playSound(Location at, org.bukkit.Sound sound, float volume, float pitch) {
        sound(sound.getKey().toString(), org.bukkit.SoundCategory.MASTER, at, volume, pitch, seed());
    }
    public void playSound(Location at, String sound, float volume, float pitch) {
        sound(sound, org.bukkit.SoundCategory.MASTER, at, volume, pitch, seed());
    }
    public void playSound(Location at, org.bukkit.Sound sound, org.bukkit.SoundCategory category, float volume, float pitch) {
        sound(sound.getKey().toString(), category, at, volume, pitch, seed());
    }
    public void playSound(Location at, String sound, org.bukkit.SoundCategory category, float volume, float pitch) {
        sound(sound, category, at, volume, pitch, seed());
    }
    public void playSound(Location at, org.bukkit.Sound sound, org.bukkit.SoundCategory category, float volume, float pitch, long seed) {
        sound(sound.getKey().toString(), category, at, volume, pitch, seed);
    }
    public void playSound(Location at, String sound, org.bukkit.SoundCategory category, float volume, float pitch, long seed) {
        sound(sound, category, at, volume, pitch, seed);
    }

    /** Bytes for a mod or proxy on the other end of one of the plugin's channels. */
    public void sendPluginMessage(org.bukkit.plugin.Plugin source, String channel, byte[] message) {
        org.bukkit.plugin.messaging.StandardMessenger.validatePluginMessage(Bukkit.getMessenger(), source, channel, message);
        StringBuilder hex = new StringBuilder(message.length * 2);
        for (byte b : message) hex.append(Character.forDigit(b >> 4 & 15, 16)).append(Character.forDigit(b & 15, 16));
        Menus.tell(this, "channel " + channel + " " + hex);
    }

    private final Player.Spigot spigot = new Player.Spigot() {
        @Override public void sendMessage(net.md_5.bungee.api.chat.BaseComponent component) {
            PlayerBase.this.sendMessage(component.toLegacyText());
        }
        @Override public void sendMessage(net.md_5.bungee.api.chat.BaseComponent... components) {
            PlayerBase.this.sendMessage(net.md_5.bungee.api.chat.BaseComponent.toLegacyText(components));
        }
        @Override public void sendMessage(net.md_5.bungee.api.ChatMessageType where, net.md_5.bungee.api.chat.BaseComponent... components) {
            if (where == net.md_5.bungee.api.ChatMessageType.ACTION_BAR) sendActionBar(components);
            else sendMessage(components);
        }
    };
    public Player.Spigot spigot() { return spigot; }

    // ---- where the player is -------------------------------------------------------------

    public boolean isSneaking() { return Bridge.ask(Bridge.PLAYER, entity, 8, 0, 0, 0) != 0; }
    public double getEyeHeight() { return isSneaking() ? 1.27 : 1.62; }
    public Location getEyeLocation() { return getLocation().add(0, getEyeHeight(), 0); }

    public boolean teleport(Location to) {
        return teleport(to, org.bukkit.event.player.PlayerTeleportEvent.TeleportCause.PLUGIN);
    }

    /** The server moves the player before this returns, so the plugin reads the new place at once. */
    public boolean teleport(Location to, org.bukkit.event.player.PlayerTeleportEvent.TeleportCause cause) {
        org.bukkit.event.player.PlayerTeleportEvent event =
                new org.bukkit.event.player.PlayerTeleportEvent(this, getLocation(), to.clone(), cause);
        Bukkit.getPluginManager().callEvent(event);
        if (event.isCancelled()) return false;
        move(event.getTo());
        return true;
    }

    /** {@link #teleport} without its event, as a respawn moves the player. */
    void move(Location end) {
        int dim = end.getWorld() == null ? getWorld().getEnvironment().ordinal() : Bukkit.getWorlds().indexOf(end.getWorld());
        if (end.getWorld() != null && !end.getWorld().equals(getWorld())) {
            closeInventory(org.bukkit.event.inventory.InventoryCloseEvent.Reason.TELEPORT);
        }
        Menus.tell(this, "teleport " + dim + " " + end.getX() + " " + end.getY() + " " + end.getZ() + " " + end.getYaw() + " " + end.getPitch());
        Bridge.ask(Bridge.ACT, 0, 0, 0, 0, 0);
    }

    public boolean teleport(org.bukkit.entity.Entity to) { return teleport(to.getLocation()); }

    public java.util.concurrent.CompletableFuture<Boolean> teleportAsync(Location to,
            org.bukkit.event.player.PlayerTeleportEvent.TeleportCause cause, io.papermc.paper.entity.TeleportFlag... flags) {
        return java.util.concurrent.CompletableFuture.completedFuture(teleport(to, cause));
    }

    public boolean isOp() { return Log.ops.contains(name); }
    public void setOp(boolean value) { throw Log.missing("Player.setOp"); }
}
