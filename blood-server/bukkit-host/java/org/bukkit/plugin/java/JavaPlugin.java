package org.bukkit.plugin.java;

import org.bukkit.Server;
import org.bukkit.command.Command;
import org.bukkit.command.CommandSender;
import org.bukkit.command.PluginCommand;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.PluginDescriptionFile;

/** MC Hyper's server side of JavaPlugin; the host fills the fields before onLoad. */
public abstract class JavaPlugin implements Plugin {
    private PluginDescriptionFile description;
    private java.util.logging.Logger logger;
    private java.io.File dataFolder;
    private boolean enabled;

    public JavaPlugin() {
    }

    public final void mchyperInit(String name, String version, String pluginsDir) {
        description = new PluginDescriptionFile(name, version);
        logger = java.util.logging.Logger.getLogger(name);
        dataFolder = new java.io.File(pluginsDir, name);
    }

    public final void mchyperSetEnabled(boolean value) { enabled = value; }

    public final String getName() { return description.getName(); }
    public java.util.logging.Logger getLogger() { return logger; }
    public final java.io.File getDataFolder() { return dataFolder; }
    public final boolean isEnabled() { return enabled; }
    public final Server getServer() { return org.bukkit.Bukkit.getServer(); }
    public final PluginDescriptionFile getDescription() { return description; }

    public PluginCommand getCommand(String name) {
        return mchyper.Host.command(this, name);
    }

    public void onLoad() {
    }

    public void onEnable() {
    }

    public void onDisable() {
    }

    public boolean onCommand(CommandSender sender, Command command, String label, String[] args) {
        return false;
    }

    public java.util.List<String> onTabComplete(CommandSender sender, Command command, String alias, String[] args) {
        return null;
    }
}
