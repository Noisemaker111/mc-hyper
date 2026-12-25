package mchyper;

import org.bukkit.Material;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.meta.ItemMeta;

/**
 * The stack an event hands a plugin: its type and count. CraftBukkit's stacks delegate to the item registry,
 * which MC Hyper does not serve yet, so anything that needs item data says so.
 */
public final class Item extends ItemStack {
    private Material type;
    private int amount;

    Item(Material type, int amount) {
        this.type = type;
        this.amount = amount;
    }

    @Override public Material getType() { return type; }
    @Override public void setType(Material type) { this.type = type; }
    @Override public int getAmount() { return amount; }
    @Override public void setAmount(int amount) { this.amount = amount; }
    @Override public boolean isEmpty() { return type == Material.AIR || amount <= 0; }
    @Override public ItemStack clone() { return new Item(type, amount); }
    @Override public boolean isSimilar(ItemStack other) { return other != null && other.getType() == type; }
    @Override public boolean equals(Object other) { return other instanceof Item i && i.type == type && i.amount == amount; }
    @Override public int hashCode() { return type.hashCode() * 31 + amount; }
    @Override public String toString() { return "ItemStack{" + type + " x " + amount + "}"; }
    @Override public boolean hasItemMeta() { throw Log.missing("ItemStack.hasItemMeta"); }
    @Override public ItemMeta getItemMeta() { throw Log.missing("ItemStack.getItemMeta"); }
}
