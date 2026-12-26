package mchyper;

import java.util.List;
import java.util.Map;
import java.util.stream.Collectors;
import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.core.LayeredRegistryAccess;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.RegistryLayer;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.server.packs.resources.ResourceManager;
import net.minecraft.tags.TagKey;
import net.minecraft.tags.TagLoader;
import org.bukkit.craftbukkit.CraftRegistry;

/**
 * Minecraft's own registries, run from the server jar, so items, enchantments, tags and Bukkit's
 * {@code Registry} are the real ones. No {@code MinecraftServer} exists behind them. Only plugins whose
 * code refers to these pay for it.
 */
public final class Game {
    /** The steps of the server's start that fill its registries, in its order. "" or why not. */
    public static boolean booted;

    public static String boot() {
        try {
            Host.noRemapper();
            SharedConstants.tryDetectVersion();
            Bootstrap.bootStrap();
            ResourceManager files = new MultiPackResourceManager(PackType.SERVER_DATA,
                    List.of(ServerPacksSource.createVanillaPackSource()));
            LayeredRegistryAccess<RegistryLayer> layers = RegistryLayer.createRegistryAccess();
            var data = RegistryDataLoader.load(files, layers.getAccessForLoading(RegistryLayer.WORLDGEN),
                    RegistryDataLoader.WORLDGEN_REGISTRIES);
            layers = layers.replaceFrom(RegistryLayer.WORLDGEN, data);
            var registries = layers.compositeAccess().freeze();
            CraftRegistry.setMinecraftRegistry(registries);
            // Bukkit's and Paper's registries over the data pack's ones, as the server's registry loading
            // fills them; the built-in ones register themselves.
            var paper = io.papermc.paper.registry.PaperRegistryAccess.instance();
            data.registries().forEach(entry -> {
                if (io.papermc.paper.registry.PaperRegistries.getEntry(entry.key()) != null) register(paper, entry);
            });
            // What Paper's command argument types parse items and blocks with.
            var context = io.papermc.paper.command.brigadier.PaperCommands.class.getDeclaredField("buildContext");
            context.setAccessible(true);
            context.set(io.papermc.paper.command.brigadier.PaperCommands.INSTANCE,
                    net.minecraft.commands.CommandBuildContext.simple(registries, net.minecraft.world.flag.FeatureFlags.DEFAULT_FLAGS));
            bind(BuiltInRegistries.BLOCK, files);
            bind(BuiltInRegistries.ITEM, files);
            bind(BuiltInRegistries.FLUID, files);
            bind(BuiltInRegistries.ENTITY_TYPE, files);
            bind(BuiltInRegistries.GAME_EVENT, files);
            // Paper's table of old and new names, which it reads before the first plugin class.
            Class.forName("io.papermc.paper.pluginremap.reflect.ReflectionRemapper");
            booted = true;
            return "";
        } catch (Throwable t) {
            return Host.report(t);
        }
    }

    private static <T> void register(io.papermc.paper.registry.PaperRegistryAccess paper,
            net.minecraft.core.RegistryAccess.RegistryEntry<T> entry) {
        paper.registerReloadableRegistry(entry.key(), entry.value());
    }

    /** The vanilla data pack's tags for one built-in registry. */
    private static <T> void bind(Registry<T> registry, ResourceManager files) {
        TagLoader<Holder<T>> loader = new TagLoader<>(id -> registry.getHolder(id).map(h -> (Holder<T>) h),
                Registries.tagsDirPath(registry.key()));
        // No event config: plugins do not yet edit tags.
        registry.bindTags(loader.loadAndBuild(files, null).entrySet().stream().collect(Collectors.toMap(
                e -> TagKey.create(registry.key(), e.getKey()), e -> List.copyOf(e.getValue()))));
    }
}
