import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashSet;
import java.util.HashMap;
import java.util.Set;
import java.util.TreeSet;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.ResourceKey;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.item.CreativeModeTabs;

// Run after stock bootstrap. Access transformers can expose private fields to callers.
public final class StockRegistries {
    private static boolean matches(Field field, Class<?> type) {
        int flags = field.getModifiers();
        return Modifier.isStatic(flags) && Modifier.isFinal(flags) && type.isAssignableFrom(field.getType());
    }

    private static String row(Field field, ResourceLocation id) {
        return field.getName() + "\t" + field.getType().descriptorString() + "\t" + id;
    }

    public static void write() throws Exception {
        var root = BuiltInRegistries.REGISTRY;
        var remaining = new HashSet<>(root.keySet());
        var aliases = new TreeSet<String>();
        var byId = new HashMap<ResourceLocation, String>();
        var rootRows = new TreeSet<String>();
        for (var field : BuiltInRegistries.class.getDeclaredFields()) {
            if (!matches(field, Registry.class)) continue;
            field.setAccessible(true);
            var registry = (Registry<?>)field.get(null);
            var id = registry.key().location();
            if (ResourceKey.createRegistryKey(id) != registry.key())
                throw new AssertionError("Registry key not interned: " + field);
            // The root is not an entry in itself. Both descriptors expose one object.
            if (registry == root) {
                aliases.add(field.getName());
                rootRows.add(row(field, id));
            } else if (root.get(id) != registry || !remaining.remove(id)) {
                throw new AssertionError("Unregistered or aliased registry: " + field);
            } else {
                byId.put(id, row(field, id));
            }
        }
        if (!root.key().location().equals(Registries.ROOT_REGISTRY_NAME)
                || !aliases.equals(Set.of("REGISTRY", "WRITABLE_REGISTRY")) || !remaining.isEmpty())
            throw new AssertionError("Root " + root.key() + ", aliases " + aliases + ", missing " + remaining);

        var tabs = BuiltInRegistries.CREATIVE_MODE_TAB;
        var missing = new HashSet<>(tabs.keySet());
        var keys = new TreeSet<String>();
        for (var field : CreativeModeTabs.class.getDeclaredFields()) {
            if (!matches(field, ResourceKey.class)) continue;
            field.setAccessible(true);
            var key = (ResourceKey<?>)field.get(null);
            var id = key.location();
            var tab = tabs.get(id);
            if (ResourceKey.create(Registries.CREATIVE_MODE_TAB, id) != key || tab == null
                    || tabs.getResourceKey(tab).orElseThrow() != key || !missing.remove(id))
                throw new AssertionError("Wrong or aliased creative tab key: " + field);
            keys.add(row(field, id));
        }
        if (keys.isEmpty() || !missing.isEmpty())
            throw new AssertionError("Incomplete creative tab fields, missing " + missing);

        var registries = new java.util.ArrayList<String>();
        for (var registry : root) registries.add(byId.get(registry.key().location()));
        if (registries.contains(null) || registries.size() != byId.size())
            throw new AssertionError("Root iteration differs from registered fields");
        registries.addAll(rootRows);
        Files.writeString(Path.of("builtin_registries_1_21_1.tsv"), String.join("\n", registries) + "\n");
        Files.writeString(Path.of("creative_tabs_1_21_1.tsv"), String.join("\n", keys) + "\n");
    }
}
