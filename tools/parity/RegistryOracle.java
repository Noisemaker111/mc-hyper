import com.mojang.serialization.Lifecycle;
import net.minecraft.core.MappedRegistry;
import net.minecraft.resources.ResourceKey;
import net.minecraft.resources.ResourceLocation;

public class RegistryOracle {
    static MappedRegistry<Object> registry(String name, Object... values) {
        ResourceKey<net.minecraft.core.Registry<Object>> key =
            ResourceKey.createRegistryKey(ResourceLocation.parse(name));
        var registry = new MappedRegistry<>(key, Lifecycle.stable(), true);
        for (Object value : values) registry.createIntrusiveHolder(value);
        return registry;
    }

    public static void main(String[] args) {
        Object first = new Object(), second = new Object(), block = new Object();
        var items = registry("minecraft:item", first, second);
        var blocks = registry("minecraft:block", block);
        int trace = RegistryCalls.run(items, blocks, first, second, block);
        System.out.println("TRACE=" + trace);
        for (var item : items) System.out.println("ITEM=" + items.getKey(item));
        for (var value : blocks) System.out.println("BLOCK=" + blocks.getKey(value));
        var reduced = registry("minecraft:item", second);
        RegistryCalls.only(reduced, second);
        for (var item : reduced) System.out.println("REDUCED=" + reduced.getKey(item));
    }
}
