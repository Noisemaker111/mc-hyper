package mchyper;

import io.papermc.paper.plugin.manager.PaperPluginManagerImpl;
import java.util.LinkedHashMap;
import java.util.Locale;
import org.bukkit.Server;
import org.bukkit.command.CommandMap;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.PluginManager;
import org.bukkit.plugin.SimplePluginManager;

/**
 * Paper's plugin manager does the events, permissions and enabling ({@code HostPluginManager}
 * forwards to it); only the plugin list is ours, because MC Hyper loads the jars itself.
 */
public abstract class PluginManagerBase implements PluginManager {
    protected final PaperPluginManagerImpl real;
    final LinkedHashMap<String, Plugin> loaded = new LinkedHashMap<>();

    /** As on Paper, permissions live in {@code bukkit}'s own maps: permission plugins swap those for theirs. */
    protected PluginManagerBase(Server server, CommandMap commands, SimplePluginManager bukkit) {
        real = new PaperPluginManagerImpl(server, commands, bukkit);
    }

    public Plugin getPlugin(String name) { return loaded.get(name.replace(' ', '_').toLowerCase(Locale.ENGLISH)); }
    public Plugin[] getPlugins() { return loaded.values().toArray(new Plugin[0]); }
    public boolean isPluginEnabled(String name) { return isPluginEnabled(getPlugin(name)); }
    public boolean isPluginEnabled(Plugin plugin) { return plugin != null && plugin.isEnabled(); }
}
