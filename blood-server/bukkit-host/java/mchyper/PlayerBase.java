package mchyper;

import java.util.UUID;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.GameMode;
import org.bukkit.Location;
import org.bukkit.Server;
import org.bukkit.World;
import org.bukkit.entity.Player;

/** A joined player as plugins see them; {@code CraftPlayer} stubs the rest of {@code Player}. */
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
        lastPlayed = OfflineBase.data(id).lastModified();
    }

    private final boolean playedBefore;
    private final long lastPlayed;
    public boolean hasPlayedBefore() { return playedBefore; }
    public long getLastPlayed() { return lastPlayed; }
    /** The {@code BukkitValues} the server held when the player joined; they are gone from it once they leave. */
    byte[] stored;
    /** The scoreboard shown when it is not the main one. */
    Object board;
    /** Minecraft's own player for this one ({@link HostPlayer}), once a plugin has asked. */
    Object handle;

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
    private String shownName;
    public String getDisplayName() { return shownName == null ? name : shownName; }
    public void setDisplayName(String to) { shownName = to; }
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
    public void sendMessage(String message) {
        // CraftPlayer.sendRawMessage: the text's colour codes become components, a message a line.
        for (net.minecraft.network.chat.Component line : org.bukkit.craftbukkit.util.CraftChatMessage.fromString(message)) {
            system(line);
        }
    }
    public void sendMessage(String... messages) { for (String m : messages) sendMessage(m); }
    public void sendMessage(UUID sender, String message) { sendMessage(message); }
    public void sendMessage(UUID sender, String... messages) { sendMessage(messages); }
    /** CraftPlayer.sendMessage: an Adventure message goes out as it was built. */
    @Override public void sendMessage(net.kyori.adventure.identity.Identity from, Component message, net.kyori.adventure.audience.MessageType type) {
        system(Packets.vanilla(message));
    }
    private void system(net.minecraft.network.chat.Component line) {
        Packets.send(this, new net.minecraft.network.protocol.game.ClientboundSystemChatPacket(line, false));
    }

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
        this.header = header;
        this.footer = footer;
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
            sendMessage(new net.md_5.bungee.api.chat.BaseComponent[] {component});
        }
        @Override public void sendMessage(net.md_5.bungee.api.chat.BaseComponent... components) {
            system(org.bukkit.craftbukkit.util.CraftChatMessage.fromJSON(net.md_5.bungee.chat.ComponentSerializer.toString(components)));
        }
        @Override public void sendMessage(net.md_5.bungee.api.ChatMessageType where, net.md_5.bungee.api.chat.BaseComponent... components) {
            if (where == net.md_5.bungee.api.ChatMessageType.ACTION_BAR) sendActionBar(components);
            else sendMessage(components);
        }
    };
    public Player.Spigot spigot() { return spigot; }

    // ---- where the player is -------------------------------------------------------------

    private org.bukkit.craftbukkit.attribute.CraftAttributeMap attributes;
    /** Stock's player attributes in Paper's own classes. What a plugin changes is read back, not yet played. */
    public org.bukkit.attribute.AttributeInstance getAttribute(org.bukkit.attribute.Attribute attribute) {
        if (attributes == null) {
            attributes = new org.bukkit.craftbukkit.attribute.CraftAttributeMap(new net.minecraft.world.entity.ai.attributes.AttributeMap(
                    net.minecraft.world.entity.player.Player.createAttributes().build()));
        }
        Log.once("a plugin's changes to player attributes are kept for plugins but not applied to play");
        return attributes.getAttribute(attribute);
    }
    public boolean isSprinting() { return Bridge.ask(Bridge.PLAYER, entity, 21, 0, 0, 0) != 0; }
    public boolean isGliding() { return Bridge.ask(Bridge.PLAYER, entity, 22, 0, 0, 0) != 0; }
    public boolean isSwimming() { return Bridge.ask(Bridge.PLAYER, entity, 23, 0, 0, 0) != 0; }
    public boolean isSneaking() { return Bridge.ask(Bridge.PLAYER, entity, 8, 0, 0, 0) != 0; }
    public double getEyeHeight() { return isSneaking() ? 1.27 : 1.62; }
    public double getEyeHeight(boolean ignorePose) { return ignorePose ? 1.62 : getEyeHeight(); }
    public org.bukkit.util.BoundingBox getBoundingBox() {
        Location at = getLocation();
        double tall = isGliding() || isSwimming() ? 0.6 : isSneaking() ? 1.5 : 1.8;
        return new org.bukkit.util.BoundingBox(at.getX() - 0.3, at.getY(), at.getZ() - 0.3, at.getX() + 0.3, at.getY() + tall, at.getZ() + 0.3);
    }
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
    public void setOp(boolean value) {
        if (value == isOp()) return;
        if (value) Log.ops.add(name);
        else Log.ops.remove(name);
        recalculatePermissions();
        act("op " + (value ? 1 : 0));
    }

    // ---- kicking, game mode, commands --------------------------------------------------

    private void act(String what) {
        Menus.tell(this, what);
        Bridge.ask(Bridge.ACT, 0, 0, 0, 0, 0);
    }

    private static String hex(String text) { return java.util.HexFormat.of().formatHex(text.getBytes(java.nio.charset.StandardCharsets.UTF_8)); }

    public void kickPlayer(String reason) { kick(net.kyori.adventure.text.serializer.legacy.LegacyComponentSerializer.legacySection().deserialize(reason == null ? "" : reason)); }
    public void kick() { kick(Component.translatable("multiplayer.disconnect.kicked")); }
    public void kick(Component reason) { kick(reason, org.bukkit.event.player.PlayerKickEvent.Cause.PLUGIN); }
    public void kick(Component reason, org.bukkit.event.player.PlayerKickEvent.Cause cause) {
        Component said = reason == null ? Component.translatable("multiplayer.disconnect.kicked") : reason;
        var event = new org.bukkit.event.player.PlayerKickEvent(this, said,
                Component.translatable("multiplayer.player.left", Component.text(name)), cause);
        org.bukkit.Bukkit.getPluginManager().callEvent(event);
        if (!event.isCancelled()) act("kick " + hex(net.kyori.adventure.text.serializer.legacy.LegacyComponentSerializer.legacySection().serialize(event.reason())));
    }

    public void setGameMode(org.bukkit.GameMode mode) {
        if (mode == getGameMode()) return;
        var event = new org.bukkit.event.player.PlayerGameModeChangeEvent(this, mode,
                org.bukkit.event.player.PlayerGameModeChangeEvent.Cause.PLUGIN, null);
        org.bukkit.Bukkit.getPluginManager().callEvent(event);
        @SuppressWarnings("deprecation") int value = mode.getValue();
        if (!event.isCancelled()) act("gamemode " + value);
    }

    /** A plugin's or Bukkit's command runs now; one of the server's own runs on the next tick. */
    /**
     * Whether this player may run one of the server's own commands, by the permissions CraftBukkit gives
     * vanilla's: operators have them all, and anyone those that ask for no level. An alias asks for the
     * permission of the command it stands for.
     */
    boolean may(String label) {
        String command = switch (label) {
            case "pl" -> "plugins";
            case "xp" -> "experience";
            case "tp" -> "teleport";
            case "tell", "w" -> "msg";
            case "tm" -> "teammsg";
            default -> label;
        };
        String node = (command.equals("tps") || command.equals("plugins") ? "bukkit.command." : "minecraft.command.") + command;
        boolean everyone = switch (command) {
            case "plugins", "list", "help", "me", "msg", "random", "teammsg", "trigger" -> true;
            default -> false;
        };
        return everyone && !isPermissionSet(node) || hasPermission(node);
    }

    public boolean performCommand(String line) {
        if (getServer().getCommandMap().getCommand(line.split(" ", 2)[0].toLowerCase(java.util.Locale.ENGLISH)) != null) return getServer().dispatchCommand(this, line);
        // Asked now, not when the server runs it: a plugin may lend a player `op` for this one call.
        if (!may(line.split(" ", 2)[0].toLowerCase(java.util.Locale.ENGLISH))) {
            sendMessage("Unknown or incomplete command, see below for error");
            return false;
        }
        act("command " + hex(line));
        return true;
    }

    // ---- body -----------------------------------------------------------------------------

    public boolean isDead() { return getHealth() <= 0; }
    public boolean isValid() { return isOnline(); }
    /** This server has no vehicles, and sleeping in a bed sets no spawn point. */
    public boolean isInsideVehicle() { return false; }
    public Location getBedSpawnLocation() { return null; }
    public Location getRespawnLocation() { return null; }
    public Location getPotentialBedLocation() { return null; }

    private double reply(int field) { return Double.longBitsToDouble(Bridge.ask(Bridge.PLAYER, entity, field, 0, 0, 0)); }
    public float getSaturation() { return (float) reply(14); }
    public float getExhaustion() { return (float) reply(15); }
    public void setSaturation(float level) { act("hunger " + level + " " + getExhaustion()); }
    public void setExhaustion(float level) { act("hunger " + getSaturation() + " " + level); }

    public void setVelocity(org.bukkit.util.Vector velocity) {
        Packets.send(this, new net.minecraft.network.protocol.game.ClientboundSetEntityMotionPacket(entity,
                new net.minecraft.world.phys.Vec3(velocity.getX(), velocity.getY(), velocity.getZ())));
    }

    public org.bukkit.inventory.EntityEquipment getEquipment() {
        return (org.bukkit.inventory.EntityEquipment) java.lang.reflect.Proxy.newProxyInstance(PlayerBase.class.getClassLoader(),
                new Class<?>[] {org.bukkit.inventory.EntityEquipment.class}, (self, method, args) -> {
                    if (method.getName().equals("getHolder")) return this;
                    if (method.getName().equals("hashCode")) return entity;
                    if (method.getName().equals("equals")) return self == args[0];
                    if (method.getName().equals("toString")) return "CraftEntityEquipment";
                    java.lang.reflect.Method same;
                    try {
                        same = org.bukkit.inventory.PlayerInventory.class.getMethod(method.getName(), method.getParameterTypes());
                    } catch (NoSuchMethodException none) {
                        throw Log.missing("EntityEquipment." + method.getName());
                    }
                    try {
                        return same.invoke(getInventory(), args);
                    } catch (java.lang.reflect.InvocationTargetException failed) {
                        throw failed.getCause();
                    }
                });
    }

    // ---- potion effects -------------------------------------------------------------------

    private static int effectId(org.bukkit.potion.PotionEffectType type) {
        return net.minecraft.core.registries.BuiltInRegistries.MOB_EFFECT
                .getId(org.bukkit.craftbukkit.potion.CraftPotionEffectType.bukkitToMinecraft(type));
    }

    public boolean addPotionEffect(org.bukkit.potion.PotionEffect effect) {
        act("effect " + effectId(effect.getType()) + " " + effect.getAmplifier() + " "
                + (effect.getDuration() < 0 ? Integer.MAX_VALUE : effect.getDuration()));
        return true;
    }
    @SuppressWarnings("deprecation")
    public boolean addPotionEffect(org.bukkit.potion.PotionEffect effect, boolean force) {
        if (force) removePotionEffect(effect.getType());
        return addPotionEffect(effect);
    }
    public boolean addPotionEffects(java.util.Collection<org.bukkit.potion.PotionEffect> effects) {
        for (var effect : effects) addPotionEffect(effect);
        return true;
    }
    public void removePotionEffect(org.bukkit.potion.PotionEffectType type) { act("uneffect " + effectId(type)); }
    public org.bukkit.potion.PotionEffect getPotionEffect(org.bukkit.potion.PotionEffectType type) {
        long held = Bridge.ask(Bridge.PLAYER, entity, 13, effectId(type), 0, 0);
        if (held == 0) return null;
        int ticks = (int) (held >>> 32);
        return new org.bukkit.potion.PotionEffect(type, ticks == Integer.MAX_VALUE ? -1 : ticks, (int) held - 1);
    }
    public boolean hasPotionEffect(org.bukkit.potion.PotionEffectType type) { return getPotionEffect(type) != null; }
    public java.util.Collection<org.bukkit.potion.PotionEffect> getActivePotionEffects() {
        var found = new java.util.ArrayList<org.bukkit.potion.PotionEffect>();
        for (int at = 0; ; at++) {
            long id = Bridge.ask(Bridge.PLAYER, entity, 16, at, 0, 0);
            if (id < 0) return found;
            found.add(getPotionEffect(org.bukkit.craftbukkit.potion.CraftPotionEffectType.minecraftHolderToBukkit(
                    net.minecraft.core.registries.BuiltInRegistries.MOB_EFFECT.getHolder((int) id).orElseThrow())));
        }
    }

    // ---- what only the client sees ----------------------------------------------------

    private void stop(net.minecraft.resources.ResourceLocation sound, org.bukkit.SoundCategory category) {
        Packets.send(this, new net.minecraft.network.protocol.game.ClientboundStopSoundPacket(sound,
                category == null ? null : net.minecraft.sounds.SoundSource.valueOf(category.name())));
    }
    public void stopSound(org.bukkit.Sound sound) { stopSound(sound.getKey().toString(), null); }
    public void stopSound(String sound) { stopSound(sound, null); }
    public void stopSound(org.bukkit.Sound sound, org.bukkit.SoundCategory category) { stopSound(sound.getKey().toString(), category); }
    public void stopSound(String sound, org.bukkit.SoundCategory category) { stop(net.minecraft.resources.ResourceLocation.parse(sound), category); }
    public void stopSound(org.bukkit.SoundCategory category) { stop(null, category); }
    public void stopAllSounds() { stop(null, null); }
    public void hideTitle() { clearTitle(); }

    public void sendBlockChange(Location at, org.bukkit.block.data.BlockData data) {
        Packets.send(this, new net.minecraft.network.protocol.game.ClientboundBlockUpdatePacket(
                new net.minecraft.core.BlockPos(at.getBlockX(), at.getBlockY(), at.getBlockZ()),
                net.minecraft.world.level.block.Block.stateById(Blocks.state(data))));
    }

    private Component header = Component.empty(), footer = Component.empty();
    public void setPlayerListHeader(String text) { setPlayerListHeaderFooter(text, null, false); }
    public void setPlayerListFooter(String text) { setPlayerListHeaderFooter(null, text, true); }
    private void setPlayerListHeaderFooter(String top, String bottom, boolean foot) {
        Component part = net.kyori.adventure.text.serializer.legacy.LegacyComponentSerializer.legacySection().deserialize(java.util.Objects.requireNonNullElse(foot ? bottom : top, ""));
        sendPlayerListHeaderAndFooter(foot ? header : part, foot ? part : footer);
    }

    // ---- passengers, fire, falls, experience --------------------------------------------

    /** Nothing can ride a player here. */
    public boolean isEmpty() { return true; }
    public java.util.List<org.bukkit.entity.Entity> getPassengers() { return java.util.List.of(); }
    public boolean eject() { return false; }
    /** The server does not damage falls, so there is no fall to carry. */
    public float getFallDistance() { return 0; }
    public void setFallDistance(float distance) {}
    public int getMaximumAir() { return 300; }
    /** Nobody drowns here, so a player's air is always full. */
    public int getRemainingAir() { return 300; }
    public void setRemainingAir(int ticks) {}
    /** No night is slept through, so this only remembers what a plugin said. */
    private boolean sleepIgnored;
    public boolean isSleepingIgnored() { return sleepIgnored; }
    public void setSleepingIgnored(boolean ignored) { sleepIgnored = ignored; }
    public int getMaxFreezeTicks() { return 140; }
    public int getFreezeTicks() { return 0; }
    public boolean isInWater() { return getLocation().getBlock().getType() == org.bukkit.Material.WATER; }

    public int getFireTicks() { return (int) Bridge.ask(Bridge.PLAYER, entity, 18, 0, 0, 0); }
    public void setFireTicks(int ticks) { act("fire " + ticks); }
    public void damage(double amount) { act("damage " + (float) amount); }

    public float getExp() { return (float) reply(19); }
    public int getTotalExperience() { return (int) Bridge.ask(Bridge.PLAYER, entity, 20, 0, 0, 0); }
    private void xp(int level, float progress, int total) { act("xp " + level + " " + progress + " " + total); }
    public void setLevel(int level) { xp(level, getExp(), getTotalExperience()); }
    public void setExp(float progress) {
        if (progress < 0 || progress > 1) throw new IllegalArgumentException("Experience progress must be between 0.0 and 1.0: " + progress);
        xp(getLevel(), progress, getTotalExperience());
    }
    public void setTotalExperience(int total) { xp(getLevel(), getExp(), total); }
    public void giveExp(int amount) { act("givexp " + amount); }
    public void giveExp(int amount, boolean mending) { giveExp(amount); }
    public void giveExpLevels(int levels) { setLevel(Math.max(0, getLevel() + levels)); }

    // ---- flight -----------------------------------------------------------------------

    private boolean mayFly;
    private float flySpeed = 0.1f, walkSpeed = 0.2f;

    private boolean creative() { var mode = getGameMode(); return mode == org.bukkit.GameMode.CREATIVE || mode == org.bukkit.GameMode.SPECTATOR; }
    private void abilities(boolean flying) {
        var all = new net.minecraft.world.entity.player.Abilities();
        all.mayfly = getAllowFlight();
        all.flying = flying;
        all.instabuild = getGameMode() == org.bukkit.GameMode.CREATIVE;
        all.invulnerable = creative();
        all.setFlyingSpeed(flySpeed / 2);
        all.setWalkingSpeed(walkSpeed / 2);
        Packets.send(this, new net.minecraft.network.protocol.game.ClientboundPlayerAbilitiesPacket(all));
    }
    public boolean getAllowFlight() { return mayFly || creative(); }
    public void setAllowFlight(boolean allow) {
        mayFly = allow;
        boolean flying = isFlying() && getAllowFlight();
        if (!flying) act("flying 0");
        abilities(flying);
    }
    public boolean isFlying() { return Bridge.ask(Bridge.PLAYER, entity, 17, 0, 0, 0) != 0; }
    public void setFlying(boolean fly) {
        if (fly && !getAllowFlight()) throw new IllegalArgumentException("Player is not allowed to fly (check #getAllowFlight())");
        act("flying " + (fly ? 1 : 0));
        abilities(fly);
    }
    private static float speed(float value) {
        if (value < -1 || value > 1) throw new IllegalArgumentException("Speed must be between -1 and 1: " + value);
        return value;
    }
    public float getFlySpeed() { return flySpeed; }
    public float getWalkSpeed() { return walkSpeed; }
    public void setFlySpeed(float value) { flySpeed = speed(value); abilities(isFlying()); }
    public void setWalkSpeed(float value) { walkSpeed = speed(value); abilities(isFlying()); }

    // ---- looking around -----------------------------------------------------------------

    /** The first block along the look, within {@code reach}, that is not air (or not one of {@code through}). */
    private org.bukkit.block.Block looking(double reach, java.util.Set<org.bukkit.Material> through) {
        var ray = new org.bukkit.util.BlockIterator(getEyeLocation(), 0, (int) Math.ceil(reach));
        org.bukkit.block.Block last = null;
        while (ray.hasNext()) {
            last = ray.next();
            if (through == null ? !last.getType().isAir() : !through.contains(last.getType())) return last;
        }
        return last;
    }
    public org.bukkit.block.Block getTargetBlock(java.util.Set<org.bukkit.Material> through, int reach) { return looking(reach, through); }
    public org.bukkit.block.Block getTargetBlockExact(int reach) {
        var found = looking(reach, null);
        return found == null || found.getType().isAir() ? null : found;
    }

    public void setCompassTarget(Location at) {
        Packets.send(this, new net.minecraft.network.protocol.game.ClientboundSetDefaultSpawnPositionPacket(
                new net.minecraft.core.BlockPos(at.getBlockX(), at.getBlockY(), at.getBlockZ()), at.getYaw()));
    }

    /** The server does not keep connections' addresses, so plugins see none. */
    public java.net.InetSocketAddress getAddress() { return null; }


    public boolean teleport(org.bukkit.entity.Entity to, org.bukkit.event.player.PlayerTeleportEvent.TeleportCause cause) {
        return teleport(to.getLocation(), cause);
    }
    public boolean teleport(Location to, org.bukkit.event.player.PlayerTeleportEvent.TeleportCause cause,
            io.papermc.paper.entity.TeleportFlag... flags) {
        return teleport(to, cause);
    }
    /** Wear on a stack this player uses: Unbreaking spares it as for tools and armour, and it breaks when spent. */
    @SuppressWarnings("deprecation")
    public org.bukkit.inventory.ItemStack damageItemStack(org.bukkit.inventory.ItemStack stack, int amount) {
        Menus.refresh(this);
        int most = stack == null ? 0 : stack.getType().getMaxDurability();
        if (most == 0 || amount <= 0 || creative()) return stack;
        if (!(stack.getItemMeta() instanceof org.bukkit.inventory.meta.Damageable meta) || meta.isUnbreakable()) return stack;
        int unbreaking = stack.getEnchantmentLevel(org.bukkit.enchantments.Enchantment.UNBREAKING);
        String name = stack.getType().name();
        boolean armour = name.endsWith("_HELMET") || name.endsWith("_CHESTPLATE") || name.endsWith("_LEGGINGS") || name.endsWith("_BOOTS");
        var random = java.util.concurrent.ThreadLocalRandom.current();
        int lost = 0;
        for (int i = 0; i < amount; i++) {
            if (unbreaking == 0 || (armour && random.nextFloat() < 0.6f) || random.nextInt(unbreaking + 1) == 0) lost++;
        }
        var event = new org.bukkit.event.player.PlayerItemDamageEvent(this, stack, lost, amount);
        Bukkit.getPluginManager().callEvent(event);
        if (event.isCancelled() || event.getDamage() <= 0) return stack;
        int now = meta.getDamage() + event.getDamage();
        if (now < most) {
            meta.setDamage(now);
            stack.setItemMeta(meta);
        } else {
            Bukkit.getPluginManager().callEvent(new org.bukkit.event.player.PlayerItemBreakEvent(this, stack));
            meta.setDamage(0);
            stack.setItemMeta(meta);
            stack.setAmount(stack.getAmount() - 1);
        }
        return stack;
    }

    // The server counts nothing itself yet, so a stats file holds what plugins added and reading one stays refused.
    public void incrementStatistic(org.bukkit.Statistic what) { incrementStatistic(what, 1); }
    public void incrementStatistic(org.bukkit.Statistic what, int by) { count(org.bukkit.craftbukkit.CraftStatistic.getNMSStatistic(what), by); }
    public void incrementStatistic(org.bukkit.Statistic what, org.bukkit.Material of) { incrementStatistic(what, of, 1); }
    public void incrementStatistic(org.bukkit.Statistic what, org.bukkit.Material of, int by) {
        count(org.bukkit.craftbukkit.CraftStatistic.getMaterialStatistic(what, of), by);
    }
    public void incrementStatistic(org.bukkit.Statistic what, org.bukkit.entity.EntityType of) { incrementStatistic(what, of, 1); }
    public void incrementStatistic(org.bukkit.Statistic what, org.bukkit.entity.EntityType of, int by) {
        count(org.bukkit.craftbukkit.CraftStatistic.getEntityStatistic(what, of), by);
    }

    /** Adds to {@code stats/<uuid>.json} in the world's folder, as Minecraft writes it. */
    @SuppressWarnings("unchecked")
    private <T> void count(net.minecraft.stats.Stat<T> stat, int by) {
        if (by <= 0) throw new IllegalArgumentException("Amount must be greater than 0");
        Log.once("Player statistics hold only what plugins add; the server does not count play yet");
        String type = net.minecraft.core.registries.BuiltInRegistries.STAT_TYPE.getKey(stat.getType()).toString();
        String value = stat.getType().getRegistry().getKey(stat.getValue()).toString();
        var file = new java.io.File(getWorld().getWorldFolder(), "stats/" + getUniqueId() + ".json").toPath();
        try {
            var all = java.nio.file.Files.exists(file)
                    ? com.google.gson.JsonParser.parseString(java.nio.file.Files.readString(file)).getAsJsonObject()
                    : new com.google.gson.JsonObject();
            if (!all.has("stats")) all.add("stats", new com.google.gson.JsonObject());
            var stats = all.getAsJsonObject("stats");
            if (!stats.has(type)) stats.add(type, new com.google.gson.JsonObject());
            var counts = stats.getAsJsonObject(type);
            counts.addProperty(value, (counts.has(value) ? counts.get(value).getAsInt() : 0) + by);
            all.addProperty("DataVersion", net.minecraft.SharedConstants.getCurrentVersion().getDataVersion().getVersion());
            java.nio.file.Files.createDirectories(file.getParent());
            java.nio.file.Files.writeString(file, all.toString());
        } catch (java.io.IOException e) {
            throw new java.io.UncheckedIOException(e);
        }
    }

    public void setRotation(float yaw, float pitch) {
        Location at = getLocation();
        at.setYaw(yaw);
        at.setPitch(pitch);
        move(at);
    }
    public boolean canSee(org.bukkit.entity.Entity other) { return true; }

    private Component customName;
    public Component customName() { return customName; }
    public void customName(Component name) { customName = name; }
    public String getCustomName() {
        return customName == null ? null : net.kyori.adventure.text.serializer.legacy.LegacyComponentSerializer.legacySection().serialize(customName);
    }
    public void setCustomName(String name) {
        if (name != null && name.length() > 256) name = name.substring(0, 256);
        customName = name == null || name.isEmpty() ? null : net.kyori.adventure.text.serializer.legacy.LegacyComponentSerializer.legacySection().deserialize(name);
    }

    @SuppressWarnings("deprecation")
    public void sendTitle(com.destroystokyo.paper.Title title) {
        titleTimes(title.getFadeIn(), title.getStay(), title.getFadeOut());
        if (title.getSubtitle() != null) sendTitlePart(net.kyori.adventure.title.TitlePart.SUBTITLE, component(title.getSubtitle()));
        sendTitlePart(net.kyori.adventure.title.TitlePart.TITLE, component(title.getTitle()));
    }
    public void setPlayerListHeaderFooter(net.md_5.bungee.api.chat.BaseComponent[] header, net.md_5.bungee.api.chat.BaseComponent[] footer) {
        sendPlayerListHeaderAndFooter(header == null ? Component.empty() : component(header), footer == null ? Component.empty() : component(footer));
    }
    public void setPlayerListHeaderFooter(net.md_5.bungee.api.chat.BaseComponent header, net.md_5.bungee.api.chat.BaseComponent footer) {
        setPlayerListHeaderFooter(header == null ? null : new net.md_5.bungee.api.chat.BaseComponent[] {header},
                footer == null ? null : new net.md_5.bungee.api.chat.BaseComponent[] {footer});
    }
    private static Component component(net.md_5.bungee.api.chat.BaseComponent[] parts) {
        return net.kyori.adventure.text.serializer.gson.GsonComponentSerializer.gson()
                .deserialize(net.md_5.bungee.chat.ComponentSerializer.toString(parts));
    }

    public void playEffect(Location at, org.bukkit.Effect effect, int data) {
        Packets.send(this, new net.minecraft.network.protocol.game.ClientboundLevelEventPacket(effect.getId(),
                new net.minecraft.core.BlockPos(at.getBlockX(), at.getBlockY(), at.getBlockZ()), data, false));
    }
}
