package mchyper;

import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.HashMap;
import java.util.Map;
import java.util.UUID;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.bukkit.event.entity.EntityDamageEvent;

/**
 * The server's mobs as plugins see them. A mob implements its own Bukkit interface through a proxy, so
 * {@code instanceof Zombie} holds; what is not written on {@link Mob} or in the API as a default method
 * throws by name.
 */
final class Mobs {
    /** The interfaces in the order of the server's {@code MOB_KIND_*}. */
    private static final Class<?>[] KINDS = {
        org.bukkit.entity.Cow.class, org.bukkit.entity.Sheep.class, org.bukkit.entity.Pig.class,
        org.bukkit.entity.Zombie.class, org.bukkit.entity.Skeleton.class, org.bukkit.entity.Creeper.class,
        org.bukkit.entity.Chicken.class, org.bukkit.entity.Villager.class, org.bukkit.entity.Wolf.class,
        org.bukkit.entity.Horse.class, org.bukkit.entity.Rabbit.class, org.bukkit.entity.Armadillo.class,
        org.bukkit.entity.Turtle.class, org.bukkit.entity.Parrot.class, org.bukkit.entity.Cat.class,
        org.bukkit.entity.Enderman.class,
    };
    private static final EntityType[] TYPES = {
        EntityType.COW, EntityType.SHEEP, EntityType.PIG, EntityType.ZOMBIE, EntityType.SKELETON, EntityType.CREEPER,
        EntityType.CHICKEN, EntityType.VILLAGER, EntityType.WOLF, EntityType.HORSE, EntityType.RABBIT,
        EntityType.ARMADILLO, EntityType.TURTLE, EntityType.PARROT, EntityType.CAT, EntityType.ENDERMAN,
    };
    /** One object per mob, as plugins keep them in maps. */
    private static final Map<Integer, LivingEntity> seen = new HashMap<>();

    static LivingEntity of(int id, int kind) {
        return seen.computeIfAbsent(id, i -> (LivingEntity) Proxy.newProxyInstance(Mobs.class.getClassLoader(),
                new Class<?>[] {KINDS[kind]}, new Mob(i, kind)));
    }

    static Mob handle(Entity mob) { return (Mob) Proxy.getInvocationHandler(mob); }

    /** The mobs the server holds now. */
    static java.util.List<LivingEntity> all() {
        java.util.List<LivingEntity> found = new java.util.ArrayList<>();
        long slots = ask(0, 9);
        for (int at = 0; at < slots; at++) {
            long one = ask(at, 10);
            if (one >= 0) found.add(of((int) (one >>> 8), (int) (one & 255)));
        }
        return found;
    }

    static LivingEntity spawn(World world, Location at, EntityType type) {
        for (int kind = 0; kind < TYPES.length; kind++) {
            if (TYPES[kind] != type) continue;
            // The server's mobs live in the overworld; thirty-seconds of a block, as the protocol counts.
            if (world.getEnvironment() != World.Environment.NORMAL) throw Log.missing("World.spawnEntity outside the overworld");
            long id = Bridge.ask(Bridge.MOB, kind, 11, (int) Math.round(at.getX() * 32), (int) Math.round(at.getY() * 32),
                    (int) Math.round(at.getZ() * 32));
            return of((int) id, kind);
        }
        throw Log.missing("World.spawnEntity " + type);
    }

    private static long ask(int id, int field) { return Bridge.ask(Bridge.MOB, id, field, 0, 0, 0); }

    public static final class Mob implements InvocationHandler {
        private final int id;
        private final int kind;
        Player killer;
        EntityDamageEvent lastDamage;

        private Mob(int id, int kind) {
            this.id = id;
            this.kind = kind;
        }

        public Object invoke(Object self, Method method, Object[] args) throws Throwable {
            if (method.getDeclaringClass() == Object.class) {
                return switch (method.getName()) {
                    case "equals" -> self == args[0];
                    case "hashCode" -> id;
                    default -> "Craft" + getName();
                };
            }
            Method own;
            try {
                own = Mob.class.getMethod(method.getName(), method.getParameterTypes());
            } catch (NoSuchMethodException none) {
                if (method.isDefault()) return InvocationHandler.invokeDefault(self, method, args);
                throw Log.missing(KINDS[kind].getSimpleName() + "." + method.getName());
            }
            try {
                return own.invoke(this, args);
            } catch (InvocationTargetException failed) {
                throw failed.getCause();
            }
        }

        public EntityType getType() { return TYPES[kind]; }
        public int getEntityId() { return id; }
        public UUID getUniqueId() { return new UUID(0x4d43487970657200L, id); }
        public org.bukkit.persistence.PersistentDataContainer getPersistentDataContainer() { return Data.of(id); }
        public String getName() { return KINDS[kind].getSimpleName(); }
        public String getCustomName() { return null; }
        public net.kyori.adventure.text.Component customName() { return null; }
        public boolean isDead() { return ask(id, 0) == 0; }
        public boolean isValid() { return ask(id, 0) != 0; }
        public World getWorld() { return org.bukkit.Bukkit.getWorlds().get(0); }
        public Location getLocation() {
            return new Location(getWorld(), Double.longBitsToDouble(ask(id, 1)), Double.longBitsToDouble(ask(id, 2)),
                    Double.longBitsToDouble(ask(id, 3)), (float) Double.longBitsToDouble(ask(id, 4)),
                    (float) Double.longBitsToDouble(ask(id, 5)));
        }
        public double getHealth() { return Double.longBitsToDouble(ask(id, 6)); }
        public void setHealth(double health) { Bridge.ask(Bridge.MOB, id, 8, Float.floatToRawIntBits((float) health), 0, 0); }
        public void remove() { ask(id, 7); }
        public Player getKiller() { return killer; }
        public EntityDamageEvent getLastDamageCause() { return lastDamage; }
    }
}
