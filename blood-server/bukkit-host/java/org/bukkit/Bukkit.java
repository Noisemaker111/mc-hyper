package org.bukkit;

public final class Bukkit {
    public static Server getServer() { return mchyper.Host.server(); }
    public static String getName() { return getServer().getName(); }
    public static String getVersion() { return getServer().getVersion(); }
    public static String getBukkitVersion() { return getServer().getBukkitVersion(); }
    public static java.util.logging.Logger getLogger() { return getServer().getLogger(); }
    public static java.util.Collection<? extends org.bukkit.entity.Player> getOnlinePlayers() { return getServer().getOnlinePlayers(); }
    public static org.bukkit.entity.Player getPlayer(String name) { return getServer().getPlayer(name); }
    public static org.bukkit.command.ConsoleCommandSender getConsoleSender() { return getServer().getConsoleSender(); }
    public static org.bukkit.plugin.PluginManager getPluginManager() { return getServer().getPluginManager(); }
    public static int broadcastMessage(String message) { return getServer().broadcastMessage(message); }
}
