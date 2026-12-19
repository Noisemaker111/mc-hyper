package proof;

import net.fabricmc.api.ModInitializer;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.Item;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockBehaviour;

// The same jar runs in stock Fabric, the Rust server, and Horizon.
public final class Placeable implements ModInitializer {
    @Override
    public void onInitialize() {
        var id = ResourceLocation.fromNamespaceAndPath("probe", "switch");
        var block = new Block(BlockBehaviour.Properties.of());
        Registry.register(BuiltInRegistries.BLOCK, id, block);
        Registry.register(BuiltInRegistries.ITEM, id, new BlockItem(block, new Item.Properties()));
        Registry.register(BuiltInRegistries.ITEM, "probe:other", new Item(new Item.Properties()));
    }
}
