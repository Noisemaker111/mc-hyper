package org.bukkit.plugin;

public interface Plugin extends org.bukkit.command.TabExecutor {
    String getName();
    java.util.logging.Logger getLogger();
    java.io.File getDataFolder();
    boolean isEnabled();
    org.bukkit.Server getServer();
    PluginDescriptionFile getDescription();
    void onLoad();
    void onEnable();
    void onDisable();
}
