package org.bukkit;

public interface Server {
    String getName();
    String getVersion();
    String getBukkitVersion();
    java.util.logging.Logger getLogger();
    java.util.Collection<? extends org.bukkit.entity.Player> getOnlinePlayers();
    org.bukkit.entity.Player getPlayer(String name);
    org.bukkit.command.ConsoleCommandSender getConsoleSender();
    org.bukkit.plugin.PluginManager getPluginManager();
    int broadcastMessage(String message);
}
