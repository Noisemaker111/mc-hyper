package org.bukkit.command;

public final class PluginCommand extends Command {
    private final org.bukkit.plugin.Plugin owner;
    private CommandExecutor executor;
    private TabCompleter completer;

    public PluginCommand(String name, org.bukkit.plugin.Plugin owner) {
        super(name);
        this.owner = owner;
        this.executor = owner;
    }

    public org.bukkit.plugin.Plugin getPlugin() { return owner; }
    public CommandExecutor getExecutor() { return executor; }
    public void setExecutor(CommandExecutor value) { executor = value == null ? owner : value; }
    public void setTabCompleter(TabCompleter value) { completer = value; }
    public TabCompleter getTabCompleter() { return completer; }
}
