package mchyper;

import java.util.ArrayList;
import java.util.HashMap;
import org.bukkit.Server;
import org.bukkit.command.CommandSender;
import org.bukkit.command.ConsoleCommandSender;
import org.bukkit.command.PluginCommand;
import org.bukkit.entity.Player;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.PluginManager;
import org.bukkit.plugin.java.JavaPlugin;

/**
 * The calls MC Hyper makes into the plugin VM. Messages and log lines go back through the server's
 * {@code log} native; a message is U+0001, target name ("*" for everyone, "" for console), U+0001, text.
 */
public final class Host {
    private static final HashMap<String, JavaPlugin> plugins = new HashMap<>();
    private static final HashMap<String, PluginCommand> commands = new HashMap<>();
    private static final ArrayList<HostPlayer> online = new ArrayList<>();
    private static final HostServer server = new HostServer();
    private static int listeners;
    private static final java.util.HashSet<String> ops = new java.util.HashSet<>();
    /** Declared permission name to its plugin.yml default; an undeclared one is "op". */
    private static final HashMap<String, String> defaults = new HashMap<>();

    /** The server's log, as Paper routes java.util.logging: one "[level/logger] message" line per record. */
    static {
        java.util.logging.Logger root = java.util.logging.Logger.getLogger("");
        for (java.util.logging.Handler h : root.getHandlers()) root.removeHandler(h);
        root.addHandler(new java.util.logging.Handler() {
            private final java.util.logging.Formatter formatter = new java.util.logging.SimpleFormatter();

            public void publish(java.util.logging.LogRecord record) {
                String line = "[" + record.getLevel().getName().toLowerCase(java.util.Locale.ROOT) + "/" + record.getLoggerName() + "] " + formatter.formatMessage(record);
                Throwable thrown = record.getThrown();
                log(thrown == null ? line : line + " | " + thrown);
            }

            public void flush() {}
            public void close() {}
        });
    }

    private static native void log(String line);

    public static void op(String name) { ops.add(name); }

    public static void permission(String name, String value) { defaults.put(name, value); }

    static boolean allowed(String name, String permission) {
        String value = defaults.getOrDefault(permission, "op");
        boolean op = ops.contains(name);
        if (value.equals("true")) return true;
        if (value.equals("op")) return op;
        if (value.equals("not op")) return !op;
        return false;
    }

    public static Server server() { return server; }

    static void send(String target, String message) {
        log("\u0001" + target + "\u0001" + message);
    }

    /** Creates the plugin's own command object before onEnable asks for it. */
    public static void declare(JavaPlugin plugin, String name, String usage, String description, String permission) {
        PluginCommand command = new PluginCommand(name, plugin);
        command.setPermission(permission);
        command.setUsage(usage);
        command.setDescription(description);
        commands.put(plugin.getName() + ":" + name, command);
    }

    public static PluginCommand command(JavaPlugin plugin, String name) {
        return commands.get(plugin.getName() + ":" + name);
    }

    /** Returns the number of event listeners the plugin registered. */
    public static int enable(JavaPlugin plugin) {
        listeners = 0;
        plugins.put(plugin.getName(), plugin);
        plugin.onLoad();
        plugin.mchyperSetEnabled(true);
        plugin.onEnable();
        return listeners;
    }

    public static void clearOnline() { online.clear(); }

    public static void join(String name, long high, long low) {
        online.add(new HostPlayer(name, new java.util.UUID(high, low)));
    }

    /** "" sender means the console. Mirrors PluginCommand.execute: usage on a false return. */
    public static void dispatch(String plugin, String name, String sender, String label, String[] args) {
        PluginCommand command = commands.get(plugin + ":" + name);
        CommandSender from = sender.isEmpty() ? server.getConsoleSender() : server.getPlayer(sender);
        String needed = command.getPermission();
        if (!needed.isEmpty() && !(sender.isEmpty() || allowed(sender, needed))) {
            from.sendMessage("\u00a7cI'm sorry, but you do not have permission to perform this command.");
            return;
        }
        boolean ok = command.getExecutor().onCommand(from, command, label, args);
        if (!ok && !command.getUsage().isEmpty()) {
            from.sendMessage(command.getUsage().replace("<command>", label));
        }
    }

    static final class HostPlayer implements Player {
        private final String name;
        private final java.util.UUID id;
        HostPlayer(String name, java.util.UUID id) { this.name = name; this.id = id; }
        public void sendMessage(String message) { send(name, message); }
        public void sendMessage(String... messages) { for (String m : messages) send(name, m); }
        public String getName() { return name; }
        public String getDisplayName() { return name; }
        public java.util.UUID getUniqueId() { return id; }
        public boolean hasPermission(String permission) { return allowed(name, permission); }
        public boolean isOp() { return ops.contains(name); }
        public Server getServer() { return server; }
    }

    static final class Console implements ConsoleCommandSender {
        public void sendMessage(String message) { send("", message); }
        public void sendMessage(String... messages) { for (String m : messages) send("", m); }
        public String getName() { return "CONSOLE"; }
        public boolean hasPermission(String permission) { return true; }
        public boolean isOp() { return true; }
        public Server getServer() { return server; }
    }

    static final class HostServer implements Server, PluginManager {
        private final Console console = new Console();
        public String getName() { return "MC Hyper"; }
        public String getVersion() { return "MC Hyper (MC: 1.21.1)"; }
        public String getBukkitVersion() { return "1.21.1-R0.1-SNAPSHOT"; }
        public java.util.logging.Logger getLogger() { return java.util.logging.Logger.getLogger("Minecraft"); }
        public java.util.Collection<? extends Player> getOnlinePlayers() { return online; }
        public Player getPlayer(String name) {
            for (HostPlayer p : online) {
                if (p.getName().equalsIgnoreCase(name)) return p;
            }
            return null;
        }
        public ConsoleCommandSender getConsoleSender() { return console; }
        public PluginManager getPluginManager() { return this; }
        public int broadcastMessage(String message) { send("*", message); return online.size(); }
        public Plugin getPlugin(String name) { return plugins.get(name); }
        public boolean isPluginEnabled(String name) {
            JavaPlugin p = plugins.get(name);
            return p != null && p.isEnabled();
        }
        public void registerEvents(org.bukkit.event.Listener listener, Plugin plugin) { listeners++; }
    }
}
