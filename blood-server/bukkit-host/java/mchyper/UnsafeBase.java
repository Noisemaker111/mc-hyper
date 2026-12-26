package mchyper;

import io.papermc.paper.plugin.lifecycle.event.LifecycleEventManager;
import io.papermc.paper.plugin.lifecycle.event.PaperLifecycleEventManager;
import java.util.function.BooleanSupplier;
import org.bukkit.UnsafeValues;
import org.bukkit.craftbukkit.util.ApiVersion;
import org.bukkit.craftbukkit.util.Commodore;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.PluginDescriptionFile;
import org.bukkit.plugin.java.JavaPlugin;

/** The server internals the API reaches into while a plugin loads, served by Paper's own code. */
public abstract class UnsafeBase implements UnsafeValues {
    private Commodore commodore;
    private OldCalls oldCalls;

    public LifecycleEventManager<Plugin> createPluginLifecycleEventManager(JavaPlugin plugin, BooleanSupplier check) {
        return new PaperLifecycleEventManager<>(plugin, check);
    }

    /** CraftMagicNumbers.processClass: Paper's rewrite of calls old plugins were compiled against. */
    public byte[] processClass(PluginDescriptionFile pdf, String path, byte[] data) {
        // The predicate names the compatibility modes the server has switched on: none.
        if (commodore == null) {
            commodore = new Commodore(java.util.Set.<String>of()::contains);
            try {
                oldCalls = new OldCalls(commodore);
            } catch (ReflectiveOperationException changed) {
                throw new IllegalStateException("Paper's rewrite of old calls is not the one this server knows", changed);
            }
        }
        try {
            ApiVersion version = ApiVersion.getOrCreateVersion(pdf.getAPIVersion());
            byte[] converted = oldCalls.none(data, version) ? data : commodore.convert(data, pdf.getName(), version, java.util.Set.of());
            if (!pdf.getName().equals("WorldEdit")) return converted;
            // WorldEdit has no adapter for this server; ours goes where it looks for one.
            if (path.endsWith("bukkit/WorldEditPlugin.class")) return WorldEditAdapter.hook(converted);
            return path.endsWith("world/block/BlockState.class") ? WorldEditStates.hook(converted) : converted;
        } catch (Exception failed) {
            // As CraftMagicNumbers: the class loads as compiled (a multi-release jar's newer classes are never used).
            org.bukkit.Bukkit.getLogger().log(java.util.logging.Level.SEVERE, "Fatal error trying to convert " + pdf.getFullName() + ":" + path, failed);
            return data;
        }
    }

    public void checkSupported(PluginDescriptionFile pdf) {}

    public int getDataVersion() { return 3955; }
    public int getProtocolVersion() { return 767; }
}
