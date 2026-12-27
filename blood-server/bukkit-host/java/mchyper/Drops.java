package mchyper;

import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.function.Consumer;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.Item;
import org.bukkit.inventory.ItemStack;
import org.bukkit.util.Vector;

/**
 * The server's dropped items as plugins see them: a proxy for {@link Item} over {@link Drop}; what is not
 * written there or in the API as a default method throws by name.
 */
final class Drops {
    /** One object per item on the ground, as plugins keep them in maps. */
    private static final Map<Integer, Item> seen = new HashMap<>();

    /** What plugins hang on a dropped item, as CraftBukkit keeps it. */
    private static final org.bukkit.metadata.MetadataStoreBase<Item> metadata = new org.bukkit.metadata.MetadataStoreBase<>() {
        protected String disambiguate(Item item, String key) { return item.getUniqueId() + ":" + key; }
    };

    static Item of(int id) {
        return seen.computeIfAbsent(id, i -> (Item) Proxy.newProxyInstance(Drops.class.getClassLoader(),
                new Class<?>[] {Item.class}, new Drop(i)));
    }

    /** The items lying in dimension {@code dim} now. */
    static List<Item> all(int dim) {
        List<Item> found = new ArrayList<>();
        for (int at = 0; ; at++) {
            long id = ask(dim, 11, at, 0, 0);
            if (id < 0) return found;
            if (ask((int) id, 4, 0, 0, 0) == dim) found.add(of((int) id));
        }
    }

    /**
     * {@code World.dropItem}: the server reserves the entity, then takes the stack as its next action, so the
     * item is whole before the plugin touches it. {@code scattered} is {@code dropItemNaturally}'s nudge.
     */
    static Item drop(World world, Location at, ItemStack stack, Consumer<? super Item> before, boolean scattered) {
        if (stack == null || stack.getType().isAir()) throw new IllegalArgumentException("Cannot drop air");
        double x = at.getX(), y = at.getY(), z = at.getZ();
        if (scattered) {
            java.util.concurrent.ThreadLocalRandom random = java.util.concurrent.ThreadLocalRandom.current();
            x += random.nextDouble(-0.25, 0.25);
            y += random.nextDouble(-0.25, 0.25);
            z += random.nextDouble(-0.25, 0.25);
        }
        int dim = world.getEnvironment() == World.Environment.NETHER ? 1 : world.getEnvironment() == World.Environment.THE_END ? 2 : 0;
        int id = (int) ask(dim, 12, (int) Math.round(x * 32), (int) Math.round(y * 32), (int) Math.round(z * 32));
        Item item = of(id);
        load(id, stack);
        if (before != null) before.accept(item);
        return item;
    }

    private static void load(int id, ItemStack stack) {
        Log.log("\u0002\u0001item " + id + " " + Menus.wire(stack));
        Bridge.ask(Bridge.ACT, 0, 0, 0, 0, 0);
    }

    private static long ask(int id, int field, int c, int d, int e) { return Bridge.ask(Bridge.ITEM, id, field, c, d, e); }

    public static final class Drop implements InvocationHandler {
        private final int id;

        private Drop(int id) { this.id = id; }

        public Object invoke(Object self, Method method, Object[] args) throws Throwable {
            if (method.getDeclaringClass() == Object.class) {
                return switch (method.getName()) {
                    case "equals" -> self == args[0];
                    case "hashCode" -> id;
                    default -> "CraftItem";
                };
            }
            Method own;
            try {
                own = Drop.class.getMethod(method.getName(), method.getParameterTypes());
            } catch (NoSuchMethodException none) {
                if (method.isDefault()) return InvocationHandler.invokeDefault(self, method, args);
                throw Log.missing("Item." + method.getName());
            }
            try {
                return own.invoke(this, args);
            } catch (InvocationTargetException failed) {
                throw failed.getCause();
            }
        }

        private long get(int field) { return ask(id, field, 0, 0, 0); }

        public EntityType getType() { return EntityType.ITEM; }
        public int getEntityId() { return id; }
        public UUID getUniqueId() { return new UUID(0x4d43487970657201L, id); }
        public org.bukkit.persistence.PersistentDataContainer getPersistentDataContainer() { return Data.of(id); }
        public String getName() { return getItemStack().getType().getKey().getKey(); }
        public boolean isDead() { return get(0) == 0; }
        public boolean isValid() { return get(0) != 0; }
        public World getWorld() { return org.bukkit.Bukkit.getWorlds().get((int) get(4)); }
        public Location getLocation() {
            return new Location(getWorld(), Double.longBitsToDouble(get(1)), Double.longBitsToDouble(get(2)),
                    Double.longBitsToDouble(get(3)));
        }
        public int getPickupDelay() { return (int) get(5); }
        public void setPickupDelay(int delay) { ask(id, 8, delay, 0, 0); }
        public int getTicksLived() { return (int) get(6); }
        public void remove() { get(7); }
        public void setMetadata(String key, org.bukkit.metadata.MetadataValue value) { metadata.setMetadata((Item) seen.get(id), key, value); }
        public List<org.bukkit.metadata.MetadataValue> getMetadata(String key) { return metadata.getMetadata((Item) seen.get(id), key); }
        public boolean hasMetadata(String key) { return metadata.hasMetadata((Item) seen.get(id), key); }
        public void removeMetadata(String key, org.bukkit.plugin.Plugin plugin) { metadata.removeMetadata((Item) seen.get(id), key, plugin); }
        public ItemStack getItemStack() {
            return org.bukkit.craftbukkit.inventory.CraftItemStack.asBukkitCopy(Menus.stack(Menus.fetch(Bridge.ITEM, id, 9)));
        }
        public void setItemStack(ItemStack stack) { load(id, stack); }
        public void setVelocity(Vector velocity) {
            if (velocity.getX() != 0 || velocity.getZ() != 0) Log.once("Item.setVelocity moves dropped items only up and down here");
            ask(id, 14, (int) Math.round(velocity.getY() * 1000), 0, 0);
        }
    }
}
