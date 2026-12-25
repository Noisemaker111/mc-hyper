// Prints what recipes.ts cannot read from Mojang's data files: the item and block rules that live
// in 1.21.1's code. Run by recipes.ts against the named jar; one fact per line.
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Holder;
import net.minecraft.core.component.DataComponents;
import net.minecraft.world.item.alchemy.Potion;
import net.minecraft.world.item.crafting.Ingredient;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.tags.TagKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.item.*;
import net.minecraft.world.item.alchemy.PotionBrewing;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.ShulkerBoxBlock;
import net.minecraft.world.level.block.SuspiciousEffectHolder;
import net.minecraft.world.level.block.entity.AbstractFurnaceBlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.AABB;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;

public class Items {
    static int id(Item item) {
        return BuiltInRegistries.ITEM.getId(item);
    }

    static Object part(Object record, String name) throws Exception {
        var field = record.getClass().getDeclaredField(name);
        field.setAccessible(true);
        return field.get(record);
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        // Most fuels are listed by tag, and tags are empty until data binds them: args[0] holds
        // one "name id id ..." line per item tag.
        Map<TagKey<Item>, List<Holder<Item>>> tags = new HashMap<>();
        for (String line : Files.readAllLines(Path.of(args[0]))) {
            String[] word = line.split(" ");
            List<Holder<Item>> holders = new ArrayList<>();
            for (int i = 1; i < word.length; i++) holders.add(BuiltInRegistries.ITEM.getHolder(Integer.parseInt(word[i])).orElseThrow());
            tags.put(TagKey.create(Registries.ITEM, ResourceLocation.parse(word[0])), holders);
        }
        BuiltInRegistries.ITEM.bindTags(tags);
        AbstractFurnaceBlockEntity.getFuel().forEach((item, ticks) -> System.out.println("fuel " + id(item) + " " + ticks));
        PotionBrewing brewing = PotionBrewing.bootstrap(FeatureFlags.DEFAULT_FLAGS);
        for (Item item : BuiltInRegistries.ITEM) {
            if (brewing.isIngredient(new ItemStack(item))) System.out.println("brew " + id(item));
            Item left = item.getCraftingRemainingItem();
            if (left != null) System.out.println("remainder " + id(item) + " " + id(left));
            if (item.getEnchantmentValue() > 0) System.out.println("enchantability " + id(item) + " " + item.getEnchantmentValue());
            if (item instanceof DyeItem) System.out.println("dye " + id(item));
            if (item instanceof BannerItem) System.out.println("banner " + id(item));
            if (item instanceof BannerPatternItem) System.out.println("banner_pattern " + id(item));
        }
        // What the coded crafting recipes and the loom read off an item.
        for (Item item : BuiltInRegistries.ITEM) {
            if (item instanceof DyeItem dye) {
                DyeColor c = dye.getDyeColor();
                System.out.println("color " + id(item) + " " + c.getId() + " " + (c.getTextureDiffuseColor() & 0xffffff) + " " + c.getFireworkColor());
            }
            if (item instanceof BannerItem banner) System.out.println("banner_color " + id(item) + " " + banner.getColor().getId());
            if (item instanceof BlockItem held && held.getBlock() instanceof ShulkerBoxBlock box) {
                System.out.println("shulker " + id(item) + " " + (box.getColor() == null ? 16 : box.getColor().getId()));
            }
            SuspiciousEffectHolder stew = SuspiciousEffectHolder.tryGet(item);
            if (stew != null) {
                for (var effect : stew.getSuspiciousEffects().effects()) {
                    System.out.println("stew " + id(item) + " " + BuiltInRegistries.MOB_EFFECT.getId(effect.effect().value()) + " " + effect.duration());
                }
            }
        }
        // What wears, what mends it and what a use costs.
        for (Item item : BuiltInRegistries.ITEM) {
            ItemStack stack = new ItemStack(item);
            if (!stack.isDamageableItem()) continue;
            var tool = item.components().get(DataComponents.TOOL);
            int attack = item instanceof DiggerItem ? 2 : item instanceof SwordItem || item instanceof TridentItem || item instanceof MaceItem ? 1 : 0;
            int speedCode = 255;
            var attrs = item.components().get(DataComponents.ATTRIBUTE_MODIFIERS);
            if (attrs != null) {
                for (var entry : attrs.modifiers()) {
                    if (entry.modifier().id().equals(Item.BASE_ATTACK_SPEED_ID)) {
                        speedCode = (int) Math.round(-entry.modifier().amount() * 10.0);
                    }
                }
            }
            System.out.println("wear " + id(item) + " " + stack.getMaxDamage() + " " + (tool == null ? 0 : tool.damagePerBlock()) + " " + attack + " " + speedCode);
            for (Item with : BuiltInRegistries.ITEM) {
                if (item.isValidRepairItem(stack, new ItemStack(with))) System.out.println("repair " + id(item) + " " + id(with));
            }
        }
        // PotionBrewing keeps its mixes to itself.
        for (String kind : new String[] { "containerMixes", "potionMixes" }) {
            var field = PotionBrewing.class.getDeclaredField(kind);
            field.setAccessible(true);
            for (Object mix : (List<?>) field.get(brewing)) {
                Object from = part(mix, "from"), to = part(mix, "to");
                for (ItemStack with : ((Ingredient) part(mix, "ingredient")).getItems()) {
                    boolean potion = kind.equals("potionMixes");
                    int a = potion ? BuiltInRegistries.POTION.getId((Potion) ((Holder<?>) from).value()) : id((Item) ((Holder<?>) from).value());
                    int b = potion ? BuiltInRegistries.POTION.getId((Potion) ((Holder<?>) to).value()) : id((Item) ((Holder<?>) to).value());
                    System.out.println((potion ? "potion_mix " : "container_mix ") + a + " " + id(with.getItem()) + " " + b);
                }
            }
        }
        // ChestBlock.isChestBlockedAt: a full block that conducts redstone keeps a lid shut.
        int lo = -1, last = -1;
        for (BlockState state : Block.BLOCK_STATE_REGISTRY) {
            int at = Block.getId(state);
            if (state.isRedstoneConductor(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)) {
                if (lo < 0) lo = at;
                last = at;
            } else if (lo >= 0) {
                System.out.println("conductor " + lo + " " + last);
                lo = -1;
            }
        }
        if (lo >= 0) System.out.println("conductor " + lo + " " + last);
        // ShulkerBoxBlock.canOpen: the lid sweeps the near half of the cell it opens into. One bit
        // per facing that the state there would stop, in the block report's order.
        Direction[] facings = { Direction.NORTH, Direction.EAST, Direction.SOUTH, Direction.WEST, Direction.UP, Direction.DOWN };
        int from = 0, held = 0, end = -1;
        for (BlockState state : Block.BLOCK_STATE_REGISTRY) {
            int at = Block.getId(state), mask = 0;
            for (AABB box : state.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO).toAabbs()) {
                if (box.maxZ > 0.5) mask |= 1;
                if (box.minX < 0.5) mask |= 2;
                if (box.minZ < 0.5) mask |= 4;
                if (box.maxX > 0.5) mask |= 8;
                if (box.minY < 0.5) mask |= 16;
                if (box.maxY > 0.5) mask |= 32;
            }
            if (mask != held) {
                if (held != 0) System.out.println("lid " + from + " " + end + " " + held);
                from = at;
                held = mask;
            }
            end = at;
        }
        if (held != 0) System.out.println("lid " + from + " " + end + " " + held);
    }
}
