package mchyper;

import io.papermc.paper.threadedregions.scheduler.AsyncScheduler;
import io.papermc.paper.threadedregions.scheduler.GlobalRegionScheduler;
import java.io.File;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.UUID;
import java.util.logging.Logger;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.minimessage.MiniMessage;
import org.bukkit.Material;
import org.bukkit.Server;
import org.bukkit.UnsafeValues;
import org.bukkit.World;
import org.bukkit.block.data.BlockData;
import org.bukkit.command.CommandException;
import org.bukkit.command.CommandSender;
import org.bukkit.command.ConsoleCommandSender;
import org.bukkit.command.PluginCommand;
import org.bukkit.command.SimpleCommandMap;
import org.bukkit.configuration.file.YamlConfiguration;
import org.bukkit.entity.Player;
import org.bukkit.plugin.PluginManager;
import org.bukkit.plugin.ServicesManager;
import org.bukkit.plugin.SimpleServicesManager;
import org.bukkit.scheduler.BukkitScheduler;

/** What MC Hyper serves of {@code org.bukkit.Server}; {@code CraftServer} stubs the rest. */
public abstract class ServerBase implements Server {
    final ArrayList<Player> online = new ArrayList<>();
    private final Logger logger = Logger.getLogger("Minecraft");
    private final ServicesManager services = new SimpleServicesManager();
    private final File pluginsDir;
    SimpleCommandMap commandMap;
    PluginManager pluginManager;
    ConsoleCommandSender console;
    final ArrayList<World> worlds = new ArrayList<>();
    BukkitScheduler scheduler;
    UnsafeValues unsafe;
    AsyncScheduler asyncScheduler;
    GlobalRegionScheduler globalScheduler;
    private final Server.Spigot spigot = new Server.Spigot() {
        public YamlConfiguration getConfig() { return yaml("spigot.yml"); }
        public YamlConfiguration getSpigotConfig() { return yaml("spigot.yml"); }
        public YamlConfiguration getBukkitConfig() { return yaml("bukkit.yml"); }
        public YamlConfiguration getPaperConfig() { return yaml("config/paper-global.yml"); }
    };

    protected ServerBase(File pluginsDir) { this.pluginsDir = pluginsDir; }

    private YamlConfiguration yaml(String path) {
        return YamlConfiguration.loadConfiguration(new File(pluginsDir.getAbsoluteFile().getParentFile(), path));
    }

    /** `messages.no-permission` of the server folder's paper-global.yml, else Paper's default. */
    public Component permissionMessage() {
        String fallback = "<red>I'm sorry, but you do not have permission to perform this command. Please contact the server administrators if you believe that this is in error.";
        return MiniMessage.miniMessage().deserialize(yaml("config/paper-global.yml").getString("messages.no-permission", fallback));
    }

    public String getName() { return "MC Hyper"; }

    /** Set while the plugins are being disabled. */
    boolean stopping;

    public boolean isStopping() { return stopping; }

    String property(String key, String fallback) {
        java.util.Properties properties = new java.util.Properties();
        File file = new File(pluginsDir.getAbsoluteFile().getParentFile(), "server.properties");
        try (java.io.FileInputStream in = new java.io.FileInputStream(file)) {
            properties.load(in);
        } catch (java.io.IOException e) {
            throw new java.io.UncheckedIOException(e);
        }
        return properties.getProperty(key, fallback);
    }

    /** bukkit.yml's {@code settings.deprecated-verbose}: whether registering a deprecated event warns. */
    public org.bukkit.Warning.WarningState getWarningState() {
        return org.bukkit.Warning.WarningState.value(yaml("bukkit.yml").getString("settings.deprecated-verbose", "default"));
    }

    private final Help help = new Help();

    public org.bukkit.help.HelpMap getHelpMap() { return help; }

    private final org.bukkit.plugin.messaging.Messenger messenger = new org.bukkit.plugin.messaging.StandardMessenger();

    /** Plugin channels register as on CraftBukkit; no client payload is sent on them yet. */
    public org.bukkit.plugin.messaging.Messenger getMessenger() { return messenger; }

    public com.destroystokyo.paper.profile.PlayerProfile createProfile(java.util.UUID id, String name) {
        return new com.destroystokyo.paper.profile.CraftPlayerProfile(id, name);
    }

    public boolean getOnlineMode() { return !property("online-mode", "true").equals("false"); }
    public String getVersion() { return "MC Hyper (MC: 1.21.1)"; }
    public String getBukkitVersion() { return "1.21.1-R0.1-SNAPSHOT"; }
    public String getMinecraftVersion() { return "1.21.1"; }
    public Logger getLogger() { return logger; }
    public File getPluginsFolder() { return pluginsDir; }
    public String getUpdateFolder() { return "update"; }
    public File getUpdateFolderFile() { return new File(pluginsDir, "update"); }
    /** The thread that started the host is the server's. */
    private final Thread primary = Thread.currentThread();
    public boolean isPrimaryThread() { return Thread.currentThread() == primary; }
    public UnsafeValues getUnsafe() { return unsafe; }
    public PluginManager getPluginManager() { return pluginManager; }
    public ServicesManager getServicesManager() { return services; }
    public BukkitScheduler getScheduler() { return scheduler; }
    public ConsoleCommandSender getConsoleSender() { return console; }
    public SimpleCommandMap getCommandMap() { return commandMap; }

    public java.util.List<Player> matchPlayer(String part) {
        var exact = getPlayerExact(part);
        if (exact != null) return java.util.List.of(exact);
        String wanted = part.toLowerCase(java.util.Locale.ENGLISH);
        return getOnlinePlayers().stream().filter(p -> p.getName().toLowerCase(java.util.Locale.ENGLISH).contains(wanted))
                .map(p -> (Player) p).toList();
    }
    public Collection<? extends Player> getOnlinePlayers() { return online; }
    public List<World> getWorlds() { return new ArrayList<>(worlds); }

    public World getWorld(String name) {
        for (World w : worlds) if (w.getName().equalsIgnoreCase(name)) return w;
        return null;
    }

    public World getWorld(UUID id) {
        for (World w : worlds) if (w.getUID().equals(id)) return w;
        return null;
    }

    public World getWorld(Key key) {
        for (World w : worlds) if (w.getKey().asString().equals(key.asString())) return w;
        return null;
    }

    public BlockData createBlockData(Material type) { return Blocks.data(Blocks.state(type)); }
    public BlockData createBlockData(String data) { return Blocks.data(BlockTable.parse(data)); }

    public BlockData createBlockData(Material type, String data) {
        if (data == null) return createBlockData(type);
        String text = data.startsWith("[") ? type.getKey() + data : data;
        BlockData made = createBlockData(text);
        if (made.getMaterial() != type) throw new IllegalArgumentException(data + " is not a state of " + type);
        return made;
    }
    public io.papermc.paper.threadedregions.scheduler.RegionScheduler getRegionScheduler() {
        return new Regions.Region((Regions.Global) globalScheduler);
    }
    // One region, ticked by the server thread, owns everything.
    public boolean isGlobalTickThread() { return isPrimaryThread(); }
    public boolean isOwnedByCurrentRegion(World world, io.papermc.paper.math.Position at) { return isPrimaryThread(); }
    public boolean isOwnedByCurrentRegion(World world, io.papermc.paper.math.Position at, int radius) { return isPrimaryThread(); }
    public boolean isOwnedByCurrentRegion(org.bukkit.Location at) { return isPrimaryThread(); }
    public boolean isOwnedByCurrentRegion(org.bukkit.Location at, int radius) { return isPrimaryThread(); }
    public boolean isOwnedByCurrentRegion(World world, int x, int z) { return isPrimaryThread(); }
    public boolean isOwnedByCurrentRegion(World world, int x, int z, int radius) { return isPrimaryThread(); }
    public boolean isOwnedByCurrentRegion(org.bukkit.entity.Entity entity) { return isPrimaryThread(); }

    private int number(String key, int fallback) { return Integer.parseInt(property(key, "" + fallback).trim()); }
    private boolean flag(String key, boolean fallback) { return Boolean.parseBoolean(property(key, "" + fallback).trim()); }

    public String getIp() { return property("server-ip", ""); }
    public int getPort() { return number("server-port", 25565); }
    public int getMaxPlayers() { return number("max-players", 20); }
    public int getViewDistance() { return number("view-distance", 10); }
    public int getSimulationDistance() { return number("simulation-distance", 10); }
    public int getMaxWorldSize() { return number("max-world-size", 29999984); }
    public int getSpawnRadius() { return number("spawn-protection", 16); }
    public boolean getAllowFlight() { return flag("allow-flight", false); }
    public boolean getAllowNether() { return flag("allow-nether", true); }
    public boolean getAllowEnd() { return yaml("bukkit.yml").getBoolean("settings.allow-end", true); }
    public boolean getGenerateStructures() { return flag("generate-structures", true); }
    public boolean isHardcore() { return flag("hardcore", false); }
    public boolean hasWhitelist() { return flag("white-list", false); }
    public String getWorldType() { return property("level-type", "minecraft:normal").toUpperCase(java.util.Locale.ROOT); }
    public String getMotd() { return property("motd", "A Minecraft Server"); }
    public Component motd() { return net.kyori.adventure.text.serializer.legacy.LegacyComponentSerializer.legacySection().deserialize(getMotd()); }
    public org.bukkit.GameMode getDefaultGameMode() {
        return org.bukkit.GameMode.valueOf(property("gamemode", "survival").trim().toUpperCase(java.util.Locale.ROOT));
    }
    /** The folder holding the world folders: the server's own. */
    public File getWorldContainer() { return pluginsDir.getAbsoluteFile().getParentFile(); }

    // Items and inventories are CraftBukkit's own, over the registries {@link Game} fills.
    public org.bukkit.inventory.ItemFactory getItemFactory() { return org.bukkit.craftbukkit.inventory.CraftItemFactory.instance(); }
    public org.bukkit.inventory.Inventory createInventory(org.bukkit.inventory.InventoryHolder owner, org.bukkit.event.inventory.InventoryType type) {
        return new org.bukkit.craftbukkit.inventory.CraftInventoryCustom(owner, type);
    }
    public org.bukkit.inventory.Inventory createInventory(org.bukkit.inventory.InventoryHolder owner, org.bukkit.event.inventory.InventoryType type, Component title) {
        return new org.bukkit.craftbukkit.inventory.CraftInventoryCustom(owner, type, title);
    }
    public org.bukkit.inventory.Inventory createInventory(org.bukkit.inventory.InventoryHolder owner, org.bukkit.event.inventory.InventoryType type, String title) {
        return new org.bukkit.craftbukkit.inventory.CraftInventoryCustom(owner, type, title);
    }
    public org.bukkit.inventory.Inventory createInventory(org.bukkit.inventory.InventoryHolder owner, int size) {
        return new org.bukkit.craftbukkit.inventory.CraftInventoryCustom(owner, size);
    }
    public org.bukkit.inventory.Inventory createInventory(org.bukkit.inventory.InventoryHolder owner, int size, Component title) {
        return new org.bukkit.craftbukkit.inventory.CraftInventoryCustom(owner, size, title);
    }
    public org.bukkit.inventory.Inventory createInventory(org.bukkit.inventory.InventoryHolder owner, int size, String title) {
        return new org.bukkit.craftbukkit.inventory.CraftInventoryCustom(owner, size, title);
    }

    public <T extends org.bukkit.Keyed> org.bukkit.Registry<T> getRegistry(Class<T> type) {
        return io.papermc.paper.registry.RegistryAccess.registryAccess().getRegistry(type);
    }

    /** As CraftServer.getTag, over the tags {@link Game} bound. */
    @SuppressWarnings("unchecked")
    // Profiles (player heads and their textures) are CraftBukkit's own.
    public com.destroystokyo.paper.profile.PlayerProfile createProfile(java.util.UUID id) { return createProfile(id, null); }
    public com.destroystokyo.paper.profile.PlayerProfile createProfile(String name) { return createProfile(null, name); }
    public com.destroystokyo.paper.profile.PlayerProfile createProfileExact(java.util.UUID id, String name) { return createProfile(id, name); }

    /**
     * The vanilla feature set is what this server runs, so a type is enabled when the game's registry says
     * vanilla's flags allow it. The data packs themselves are not listed.
     */
    public org.bukkit.packs.DataPackManager getDataPackManager() {
        var flags = net.minecraft.world.flag.FeatureFlags.VANILLA_SET;
        return (org.bukkit.packs.DataPackManager) java.lang.reflect.Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[] {org.bukkit.packs.DataPackManager.class}, (self, method, args) -> {
                    if (method.getName().equals("isEnabledByFeature")) {
                        var key = net.minecraft.resources.ResourceLocation.parse(((org.bukkit.Keyed) args[0]).getKey().toString());
                        if (args[0] instanceof org.bukkit.entity.EntityType) {
                            return net.minecraft.core.registries.BuiltInRegistries.ENTITY_TYPE.get(key).isEnabled(flags);
                        }
                        return ((org.bukkit.Material) args[0]).isBlock()
                                ? net.minecraft.core.registries.BuiltInRegistries.BLOCK.get(key).isEnabled(flags)
                                : net.minecraft.core.registries.BuiltInRegistries.ITEM.get(key).isEnabled(flags);
                    }
                    throw Log.missing("DataPackManager." + method.getName());
                });
    }

    public <T extends org.bukkit.Keyed> org.bukkit.Tag<T> getTag(String registry, org.bukkit.NamespacedKey tag, Class<T> type) {
        var id = org.bukkit.craftbukkit.util.CraftNamespacedKey.toMinecraft(tag);
        var found = switch (registry) {
            case org.bukkit.Tag.REGISTRY_BLOCKS -> {
                var key = net.minecraft.tags.TagKey.create(net.minecraft.core.registries.Registries.BLOCK, id);
                yield net.minecraft.core.registries.BuiltInRegistries.BLOCK.getTag(key).isPresent()
                        ? new org.bukkit.craftbukkit.tag.CraftBlockTag(net.minecraft.core.registries.BuiltInRegistries.BLOCK, key) : null;
            }
            case org.bukkit.Tag.REGISTRY_ITEMS -> {
                var key = net.minecraft.tags.TagKey.create(net.minecraft.core.registries.Registries.ITEM, id);
                yield net.minecraft.core.registries.BuiltInRegistries.ITEM.getTag(key).isPresent()
                        ? new org.bukkit.craftbukkit.tag.CraftItemTag(net.minecraft.core.registries.BuiltInRegistries.ITEM, key) : null;
            }
            case org.bukkit.Tag.REGISTRY_FLUIDS -> {
                var key = net.minecraft.tags.TagKey.create(net.minecraft.core.registries.Registries.FLUID, id);
                yield net.minecraft.core.registries.BuiltInRegistries.FLUID.getTag(key).isPresent()
                        ? new org.bukkit.craftbukkit.tag.CraftFluidTag(net.minecraft.core.registries.BuiltInRegistries.FLUID, key) : null;
            }
            case org.bukkit.Tag.REGISTRY_ENTITY_TYPES -> {
                var key = net.minecraft.tags.TagKey.create(net.minecraft.core.registries.Registries.ENTITY_TYPE, id);
                yield net.minecraft.core.registries.BuiltInRegistries.ENTITY_TYPE.getTag(key).isPresent()
                        ? new org.bukkit.craftbukkit.tag.CraftEntityTag(net.minecraft.core.registries.BuiltInRegistries.ENTITY_TYPE, key) : null;
            }
            case org.bukkit.Tag.REGISTRY_GAME_EVENTS -> {
                var key = net.minecraft.tags.TagKey.create(net.minecraft.core.registries.Registries.GAME_EVENT, id);
                yield net.minecraft.core.registries.BuiltInRegistries.GAME_EVENT.getTag(key).isPresent()
                        ? new io.papermc.paper.CraftGameEventTag(net.minecraft.core.registries.BuiltInRegistries.GAME_EVENT, key) : null;
            }
            default -> throw Log.missing("Server.getTag(" + registry + ")");
        };
        return (org.bukkit.Tag<T>) found;
    }

    @SuppressWarnings("unchecked")
    public <T extends org.bukkit.Keyed> Iterable<org.bukkit.Tag<T>> getTags(String registry, Class<T> type) {
        var names = switch (registry) {
            case org.bukkit.Tag.REGISTRY_BLOCKS -> net.minecraft.core.registries.BuiltInRegistries.BLOCK.getTagNames();
            case org.bukkit.Tag.REGISTRY_ITEMS -> net.minecraft.core.registries.BuiltInRegistries.ITEM.getTagNames();
            case org.bukkit.Tag.REGISTRY_FLUIDS -> net.minecraft.core.registries.BuiltInRegistries.FLUID.getTagNames();
            case org.bukkit.Tag.REGISTRY_ENTITY_TYPES -> net.minecraft.core.registries.BuiltInRegistries.ENTITY_TYPE.getTagNames();
            case org.bukkit.Tag.REGISTRY_GAME_EVENTS -> net.minecraft.core.registries.BuiltInRegistries.GAME_EVENT.getTagNames();
            default -> throw Log.missing("Server.getTags(" + registry + ")");
        };
        return names.map(key -> getTag(registry, org.bukkit.craftbukkit.util.CraftNamespacedKey.fromMinecraft(key.location()), type))
                .toList();
    }

    public org.bukkit.profile.PlayerProfile createPlayerProfile(UUID id, String name) {
        return new com.destroystokyo.paper.profile.CraftPlayerProfile(id, name);
    }
    public org.bukkit.profile.PlayerProfile createPlayerProfile(UUID id) { return createPlayerProfile(id, null); }
    public org.bukkit.profile.PlayerProfile createPlayerProfile(String name) { return createPlayerProfile(null, name); }

    public AsyncScheduler getAsyncScheduler() { return asyncScheduler; }
    public GlobalRegionScheduler getGlobalRegionScheduler() { return globalScheduler; }
    public Server.Spigot spigot() { return spigot; }

    public org.bukkit.OfflinePlayer getOfflinePlayer(String name) {
        Player online = getPlayerExact(name);
        if (online != null) return online;
        var entry = OfflineBase.cached(pluginsDir.getAbsoluteFile().getParentFile(), name, null);
        if (entry != null) return OfflineBase.make.apply(UUID.fromString(entry.get("uuid").getAsString()), entry.get("name").getAsString());
        // As CraftServer when no profile is found for the name.
        return OfflineBase.make.apply(UUID.nameUUIDFromBytes(("OfflinePlayer:" + name).getBytes(java.nio.charset.StandardCharsets.UTF_8)), name);
    }

    public org.bukkit.OfflinePlayer getOfflinePlayerIfCached(String name) {
        return OfflineBase.cached(pluginsDir.getAbsoluteFile().getParentFile(), name, null) == null ? getPlayerExact(name) : getOfflinePlayer(name);
    }

    public org.bukkit.OfflinePlayer getOfflinePlayer(UUID id) {
        Player online = getPlayer(id);
        if (online != null) return online;
        var entry = OfflineBase.cached(pluginsDir.getAbsoluteFile().getParentFile(), null, id);
        return OfflineBase.make.apply(id, entry == null ? null : entry.get("name").getAsString());
    }

    public org.bukkit.OfflinePlayer[] getOfflinePlayers() {
        java.util.Set<org.bukkit.OfflinePlayer> all = new java.util.LinkedHashSet<>(online);
        String[] files = new java.io.File(worlds.get(0).getWorldFolder(), "playerdata").list();
        if (files != null) {
            for (String file : files) {
                if (file.endsWith(".dat")) all.add(getOfflinePlayer(UUID.fromString(file.substring(0, file.length() - 4))));
            }
        }
        return all.toArray(new org.bukkit.OfflinePlayer[0]);
    }

    public int getCurrentTick() { return ((SchedulerBase) getScheduler()).ticks(); }

    public org.bukkit.scoreboard.ScoreboardManager getScoreboardManager() { return Boards.manager; }

    public org.bukkit.scoreboard.Criteria getScoreboardCriteria(String name) {
        return org.bukkit.craftbukkit.scoreboard.CraftCriteria.getFromBukkit(name);
    }

    public org.bukkit.boss.BossBar createBossBar(String title, org.bukkit.boss.BarColor color, org.bukkit.boss.BarStyle style,
            org.bukkit.boss.BarFlag... flags) {
        return Bars.create(title, color, style, flags);
    }

    /** One rolling window of recent ticks, given for each of Paper's three averaging spans. */
    public double[] getTPS() {
        double tps = Bridge.world(Bridge.TPS, 0, 0, 0) / 10.0;
        return new double[] {tps, tps, tps};
    }

    public double getAverageTickTime() { return Bridge.world(Bridge.TICK_TIME, 0, 0, 0) / 1000.0; }

    public Player getPlayerExact(String name) {
        for (Player p : online) if (p.getName().equalsIgnoreCase(name)) return p;
        return null;
    }

    /** As CraftServer: an exact name first, else the shortest name starting with it. */
    public Player getPlayer(String name) {
        Player exact = getPlayerExact(name);
        if (exact != null) return exact;
        String prefix = name.toLowerCase(java.util.Locale.ENGLISH);
        Player found = null;
        for (Player p : online) {
            String candidate = p.getName().toLowerCase(java.util.Locale.ENGLISH);
            if (candidate.startsWith(prefix) && (found == null || candidate.length() < found.getName().length())) found = p;
        }
        return found;
    }

    public Player getPlayer(UUID id) {
        for (Player p : online) if (p.getUniqueId().equals(id)) return p;
        return null;
    }

    public int broadcastMessage(String message) {
        Log.send("*", message);
        return online.size();
    }

    public PluginCommand getPluginCommand(String name) {
        return commandMap.getCommand(name) instanceof PluginCommand c ? c : null;
    }

    public boolean dispatchCommand(CommandSender sender, String commandLine) throws CommandException {
        if (commandMap.dispatch(sender, commandLine)) return true;
        sender.sendMessage("Unknown or incomplete command: " + commandLine);
        return false;
    }


    public int broadcast(Component message) { return broadcast(message, "bukkit.broadcast.user"); }
    public int broadcast(Component message, String permission) {
        int heard = 0;
        for (org.bukkit.entity.Player p : online) {
            if (!p.hasPermission(permission)) continue;
            p.sendMessage(message);
            heard++;
        }
        if (console.hasPermission(permission)) {
            console.sendMessage(message);
            heard++;
        }
        return heard;
    }
    @SuppressWarnings("deprecation")
    public int broadcast(String message, String permission) {
        return broadcast(net.kyori.adventure.text.serializer.legacy.LegacyComponentSerializer.legacySection().deserialize(message), permission);
    }
    public org.bukkit.block.data.BlockData createBlockData(org.bukkit.Material material,
            java.util.function.Consumer<? super org.bukkit.block.data.BlockData> change) {
        org.bukkit.block.data.BlockData data = createBlockData(material);
        if (change != null) change.accept(data);
        return data;
    }
    public org.bukkit.entity.Entity getEntity(java.util.UUID id) {
        for (org.bukkit.entity.Player p : online) if (p.getUniqueId().equals(id)) return p;
        for (org.bukkit.World w : getWorlds()) for (org.bukkit.entity.Entity e : w.getEntities()) if (e.getUniqueId().equals(id)) return e;
        return null;
    }
    public java.util.Set<org.bukkit.OfflinePlayer> getOperators() {
        return Log.ops.stream().map(this::getOfflinePlayer).collect(java.util.stream.Collectors.toSet());
    }
}
