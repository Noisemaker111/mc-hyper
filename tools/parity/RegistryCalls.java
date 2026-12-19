import net.minecraft.core.Registry;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceKey;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.item.Item;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockBehaviour;

// One compiled body, with registry and value objects supplied by each runtime.
public class RegistryCalls {
    static int trace;
    public void onInitialize() {
        trace = run(BuiltInRegistries.ITEM, BuiltInRegistries.BLOCK,
            new Item(new Item.Properties()), new Item(new Item.Properties()),
            new Block(BlockBehaviour.Properties.of()));
    }

    static <I, B> int run(Registry<I> items, Registry<B> blocks, I first, I second, B stone) {
        var id = ResourceLocation.fromNamespaceAndPath("probe", "switch");
        I item = Registry.register(items, id, first);
        B block = Registry.register(blocks, "probe:switch", stone);
        var key = ResourceKey.create(items.key(), ResourceLocation.parse("probe:other"));
        I other = Registry.register(items, key, second);
        if (items.get(id) != item || item != first || blocks.get(id) != block ||
            block != stone || items.get(key.location()) != other || other != second ||
            !items.getKey(other).equals(key.location()) || !blocks.containsKey(id))
            throw new IllegalStateException();
        try {
            Registry.register(items, "probe:null", null);
            return -1;
        } catch (NullPointerException expected) {
            if (items.containsKey(ResourceLocation.parse("probe:null"))) return -2;
        }
        try {
            Registry.register(items, "probe:BAD ID", first);
            return -3;
        } catch (net.minecraft.ResourceLocationException expected) {
            return 37;
        }
    }

    public static void exercise() { new RegistryCalls().onInitialize(); }

    public static int snapshot() { return trace; }

    static <I> void only(Registry<I> items, I value) {
        Registry.register(items, "probe:other", value);
    }

    public static class Omitted {
        public void onInitialize() {
            only(BuiltInRegistries.ITEM, new Item(new Item.Properties()));
        }
    }

    public static class Broken extends Omitted {
        public void onInitialize() {
            super.onInitialize();
            throw new IllegalStateException();
        }
    }
}
