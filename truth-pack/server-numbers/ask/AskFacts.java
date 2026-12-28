import java.nio.file.Path;
import net.minecraft.core.registries.*;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.ai.attributes.DefaultAttributes;
import net.minecraft.world.item.*;
import net.minecraft.world.item.alchemy.*;

/** What needs no scene: what a brewing stand makes of each bottle (`Q brewing/<potion>~+~<item> <bottle> <potion> <item>`), and what each living
 *  thing's attributes are when it is made (`Q attribute/<kind>~<attribute> <kind> <the attribute's number>`). A `~` is a space of the name. */
final class AskFacts {
    @SuppressWarnings("unchecked")
    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        Scene.open("facts", args[0]);
        var brewing = Vanilla.server.potionBrewing();
        for (var potion : BuiltInRegistries.POTION.holders().toList()) for (Item with : BuiltInRegistries.ITEM) {
            var one = PotionContents.createItemStack(Items.POTION, potion);
            if (!brewing.hasPotionMix(one, new ItemStack(with))) continue;
            String of = potion.key().location().getPath(), item = AskRecipes.name(with);
            for (Item bottle : new Item[] { Items.POTION, Items.SPLASH_POTION, Items.LINGERING_POTION, Items.TIPPED_ARROW, Items.GLASS_BOTTLE }) {
                var in = PotionContents.createItemStack(bottle, potion);
                Scene.question("brewing/" + of + "~+~" + item, AskRecipes.name(bottle) + " " + of + " " + item, brewing.hasMix(in, new ItemStack(with)) ? AskRecipes.said(brewing.mix(new ItemStack(with), in)) : "");
            }
        }
        for (var type : BuiltInRegistries.ENTITY_TYPE) {
            // The player's are not on the list, which has the mobs'.
            if (!DefaultAttributes.hasSupplier(type) || type == EntityType.PLAYER) continue;
            var has = DefaultAttributes.getSupplier((EntityType<? extends LivingEntity>) type);
            String kind = BuiltInRegistries.ENTITY_TYPE.getKey(type).getPath();
            for (var a : BuiltInRegistries.ATTRIBUTE.holders().toList())
                if (has.hasAttribute(a)) Scene.question("attribute/" + kind + "~" + a.key().location().getPath(), kind + " " + BuiltInRegistries.ATTRIBUTE.getId(a.value()), has.getBaseValue(a) + "d");
        }
        Scene.close("facts");
        System.exit(0);
    }
}
