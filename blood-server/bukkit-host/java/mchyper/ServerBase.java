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

    private String property(String key, String fallback) {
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
    public AsyncScheduler getAsyncScheduler() { return asyncScheduler; }
    public GlobalRegionScheduler getGlobalRegionScheduler() { return globalScheduler; }
    public Server.Spigot spigot() { return spigot; }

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
}
