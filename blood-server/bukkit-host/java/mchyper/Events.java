package mchyper;

import io.papermc.paper.chat.ChatRenderer;
import io.papermc.paper.event.player.AsyncChatEvent;
import java.util.HashSet;
import java.util.Set;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import net.kyori.adventure.audience.Audience;
import net.kyori.adventure.chat.SignedMessage;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.TranslatableComponent;
import net.kyori.adventure.text.serializer.legacy.LegacyComponentSerializer;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.entity.Player;
import org.bukkit.event.Event;
import org.bukkit.event.HandlerList;
import org.bukkit.event.block.Action;
import org.bukkit.event.block.BlockBreakEvent;
import org.bukkit.event.block.BlockPlaceEvent;
import org.bukkit.event.player.AsyncPlayerChatEvent;
import org.bukkit.event.player.PlayerCommandPreprocessEvent;
import org.bukkit.event.player.PlayerInteractEvent;
import org.bukkit.event.player.PlayerMoveEvent;
import net.minecraft.core.registries.Registries;
import org.bukkit.Location;
import org.bukkit.craftbukkit.CraftRegistry;
import org.bukkit.craftbukkit.damage.CraftDamageSource;
import org.bukkit.event.entity.EntityDamageByEntityEvent;
import org.bukkit.event.entity.EntityDamageEvent;
import org.bukkit.event.entity.EntityDamageEvent.DamageCause;
import org.bukkit.event.player.PlayerItemHeldEvent;
import org.bukkit.event.player.PlayerRespawnEvent;
import com.google.common.base.Function;
import java.util.ArrayList;
import java.util.EnumMap;
import java.util.List;
import java.util.Map;
import java.util.stream.Collectors;
import org.bukkit.entity.Entity;
import org.bukkit.entity.LivingEntity;
import org.bukkit.event.entity.CreatureSpawnEvent;
import org.bukkit.event.entity.EntitySpawnEvent;
import org.bukkit.event.player.PlayerInteractAtEntityEvent;
import org.bukkit.event.player.PlayerInteractEntityEvent;
import org.bukkit.event.entity.EntityDamageEvent.DamageModifier;
import org.bukkit.event.entity.EntityDeathEvent;
import org.bukkit.event.entity.PlayerDeathEvent;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;

/** The game events the server raises. Only those someone listens to are asked for ({@link #listening()}). */
public final class Events {
    private static final String CHAT_FORMAT = "<%1$s> %2$s";
    static final ExecutorService async = Executors.newCachedThreadPool(run -> {
        Thread thread = new Thread(run, "Async Event Thread");
        thread.setDaemon(true);
        return thread;
    });

    /** Bit per event family with a registered listener: the server's `PLUGIN_EVENT_*`. */
    static int listening() {
        return (heard(AsyncPlayerChatEvent.getHandlerList(), AsyncChatEvent.getHandlerList()) ? 1 : 0)
                | (heard(PlayerCommandPreprocessEvent.getHandlerList()) ? 2 : 0)
                | (heard(BlockBreakEvent.getHandlerList()) ? 4 : 0)
                | (heard(BlockPlaceEvent.getHandlerList()) ? 8 : 0)
                | (heard(PlayerInteractEvent.getHandlerList()) ? 16 : 0)
                | (heard(PlayerMoveEvent.getHandlerList()) ? 32 : 0)
                | (heard(EntityDamageEvent.getHandlerList()) ? 64 : 0)
                | (heard(PlayerItemHeldEvent.getHandlerList()) ? 128 : 0)
                | (heard(PlayerRespawnEvent.getHandlerList()) ? 256 : 0)
                | (heard(EntityDeathEvent.getHandlerList()) ? 512 : 0)
                | (heard(EntitySpawnEvent.getHandlerList(), CreatureSpawnEvent.getHandlerList()) ? 1024 : 0)
                | (heard(PlayerInteractEntityEvent.getHandlerList(), PlayerInteractAtEntityEvent.getHandlerList()) ? 2048 : 0)
                | (heard(org.bukkit.event.block.SignChangeEvent.getHandlerList()) ? 4096 : 0)
                | (heard(org.bukkit.event.world.ChunkLoadEvent.getHandlerList(),
                        org.bukkit.event.world.ChunkUnloadEvent.getHandlerList()) ? 8192 : 0)
                | (heard(org.bukkit.event.player.PlayerDropItemEvent.getHandlerList()) ? 16384 : 0)
                | (heard(org.bukkit.event.player.PlayerPickupItemEvent.getHandlerList(),
                        org.bukkit.event.entity.EntityPickupItemEvent.getHandlerList()) ? 32768 : 0)
                | (heard(org.bukkit.event.entity.ItemSpawnEvent.getHandlerList()) ? 65536 : 0)
                | (heard(org.bukkit.event.player.PlayerGameModeChangeEvent.getHandlerList()) ? 131072 : 0)
                | (heard(org.bukkit.event.entity.EntityExplodeEvent.getHandlerList()) ? 262144 : 0);
    }

    private static boolean heard(HandlerList... lists) {
        for (HandlerList list : lists) if (list.getRegisteredListeners().length > 0) return true;
        return false;
    }

    /** A plugin's listener that fails is logged by Paper's event manager and the others still run. */
    private static void call(Event event) {
        try {
            Host.manager.callEvent(event);
        } catch (Throwable t) {
            Host.report(t);
        }
    }

    private static Player player(String name) { return Host.server.getPlayerExact(name); }

    private static Block block(int dim, int x, int y, int z) { return Host.server.getWorlds().get(dim).getBlockAt(x, y, z); }

    /** The held stack an event hands a plugin: the real one once the item registry is filled. */
    private static ItemStack item(String name, String key, int count) {
        if (key.isEmpty()) return null;
        if (Game.booted) return player(name).getInventory().getItemInMainHand();
        return new Item(Material.matchMaterial(key), count);
    }

    /**
     * Fired off the main thread, the legacy event first and the Paper one over its result, as
     * {@code ChatProcessor} does; the message then goes to the viewers the listeners left.
     */
    public static void chat(String name, String message) throws Exception {
        Player from = player(name);
        async.submit(() -> say(from, message)).get();
    }

    private static void say(Player from, String message) {
        LegacyComponentSerializer legacy = LegacyComponentSerializer.legacySection();
        AsyncPlayerChatEvent old = new AsyncPlayerChatEvent(true, from, message, new HashSet<>(Host.server.online));
        call(old);
        if (old.isCancelled()) return;
        Set<Audience> viewers = new HashSet<>(old.getRecipients());
        viewers.add(Host.server.getConsoleSender());
        ChatRenderer plain = ChatRenderer.defaultRenderer();
        ChatRenderer renderer = plain;
        String format = old.getFormat();
        if (!format.equals(CHAT_FORMAT)) {
            String text = old.getMessage();
            renderer = (source, shown, said, viewer) -> legacy.deserialize(String.format(format, source.getDisplayName(), text));
        }
        Component original = Component.text(message);
        AsyncChatEvent modern = new AsyncChatEvent(true, from, viewers, renderer, legacy.deserialize(old.getMessage()),
                original, SignedMessage.system(message, original));
        call(modern);
        if (modern.isCancelled()) return;
        for (Audience viewer : modern.viewers()) {
            Component line = modern.renderer().render(from, from.displayName(), modern.message(), viewer);
            // The default renderer names the client's translation; this server sends the line it stands for.
            if (line instanceof TranslatableComponent t && t.key().equals("chat.type.text")) {
                line = Component.text("<").append(t.arguments().get(0).asComponent()).append(Component.text("> "))
                        .append(t.arguments().get(1).asComponent());
            }
            if (viewer instanceof Player to) to.sendMessage(legacy.serialize(line));
            else Log.log("[info/Minecraft] " + legacy.serialize(line));
        }
    }

    /** The command line to run, without its slash, or null when a listener cancelled it. */
    public static String command(String name, String line) {
        PlayerCommandPreprocessEvent event = new PlayerCommandPreprocessEvent(player(name), "/" + line, new HashSet<>(Host.server.online));
        call(event);
        if (event.isCancelled()) return null;
        String said = event.getMessage();
        return said.startsWith("/") ? said.substring(1) : said;
    }

    /**
     * What is about to hurt a player: {@code type} is the damage type's network id and {@code attacker} the
     * player behind it, if one is. The damage left after armour, or -1 when cancelled.
     */
    public static double damage(String name, int type, String attacker, double amount) {
        Player victim = player(name);
        String kind = kind(type);
        DamageCause cause = cause(kind);
        Map<DamageModifier, Double> parts = new EnumMap<>(DamageModifier.class);
        Map<DamageModifier, Function<? super Double, Double>> how = new EnumMap<>(DamageModifier.class);
        parts.put(DamageModifier.BASE, amount);
        how.put(DamageModifier.BASE, f -> -0.0);
        // Resistance and armour together, as the server works them.
        Function<Double, Double> armour = f -> Double.longBitsToDouble(
                Bridge.ask(Bridge.PLAYER, victim.getEntityId(), 11, type, Float.floatToRawIntBits(f.floatValue()), 0)) - f;
        parts.put(DamageModifier.ARMOR, armour.apply(amount));
        how.put(DamageModifier.ARMOR, armour);
        // A mob behind a hit is named as `#id:kind`.
        Entity damager = attacker.isEmpty() ? null : attacker.startsWith("#") ? mob(attacker) : switch (kind) {
            case "player_attack" -> player(attacker);
            // At the moment it strikes, an arrow is where its victim is.
            case "arrow" -> new HostArrow(player(attacker), victim.getLocation());
            default -> null;
        };
        EntityDamageEvent event = damager == null
                ? new EntityDamageEvent(victim, cause, source(type), parts, how)
                : new EntityDamageByEntityEvent(damager, victim, cause, source(type), parts, how);
        call(event);
        if (event.isCancelled()) return -1;
        if (damager instanceof Player by) ((PlayerBase) victim).killer = by;
        else if (damager instanceof HostArrow arrow) ((PlayerBase) victim).killer = (Player) arrow.getShooter();
        return event.getFinalDamage();
    }

    private static DamageCause cause(String kind) {
        return switch (kind) {
            case "player_attack", "mob_attack" -> DamageCause.ENTITY_ATTACK;
            case "arrow" -> DamageCause.PROJECTILE;
            case "explosion" -> DamageCause.ENTITY_EXPLOSION;
            case "lava" -> DamageCause.LAVA;
            case "in_fire" -> DamageCause.FIRE;
            case "on_fire" -> DamageCause.FIRE_TICK;
            case "starve" -> DamageCause.STARVATION;
            case "magic" -> DamageCause.MAGIC;
            case "wither" -> DamageCause.WITHER;
            case "generic_kill" -> DamageCause.KILL;
            case "fall" -> DamageCause.FALL;
            case "drown" -> DamageCause.DROWNING;
            case "in_wall" -> DamageCause.SUFFOCATION;
            case "out_of_world" -> DamageCause.VOID;
            case "cactus", "sweet_berry_bush" -> DamageCause.CONTACT;
            case "hot_floor" -> DamageCause.HOT_FLOOR;
            case "campfire" -> DamageCause.CAMPFIRE;
            default -> DamageCause.CUSTOM;
        };
    }

    private static LivingEntity mob(String named) {
        int colon = named.indexOf(':');
        return Mobs.of(Integer.parseInt(named.substring(1, colon)), Integer.parseInt(named.substring(colon + 1)));
    }

    /** A mob has appeared; whether a listener cancelled it. {@code reason} is natural, command or plugin. */
    public static boolean spawned(int id, int kind, int reason) {
        CreatureSpawnEvent event = new CreatureSpawnEvent(Mobs.of(id, kind), switch (reason) {
            case 0 -> CreatureSpawnEvent.SpawnReason.NATURAL;
            case 1 -> CreatureSpawnEvent.SpawnReason.COMMAND;
            default -> CreatureSpawnEvent.SpawnReason.CUSTOM;
        });
        call(event);
        return event.isCancelled();
    }

    /**
     * What an explosion is about to take, each block as {@code x,y,z;}. The yield and the blocks the listeners
     * left, or empty when cancelled. {@code source} is the creeper, or 0 for TNT.
     */
    public static String explode(int source, int kind, int dim, double x, double y, double z, String blocks, double yield) {
        org.bukkit.World world = Host.server.getWorlds().get(dim);
        org.bukkit.Location at = new org.bukkit.Location(world, x, y, z);
        List<Block> list = new ArrayList<>();
        for (String one : blocks.split(";")) {
            if (one.isEmpty()) continue;
            String[] p = one.split(",");
            list.add(world.getBlockAt(Integer.parseInt(p[0]), Integer.parseInt(p[1]), Integer.parseInt(p[2])));
        }
        Entity who = source == 0 ? tnt(at) : Mobs.of(source, kind);
        var event = new org.bukkit.event.entity.EntityExplodeEvent(who, at, list, (float) yield,
                org.bukkit.ExplosionResult.DESTROY);
        call(event);
        if (event.isCancelled()) return "";
        StringBuilder left = new StringBuilder().append(event.getYield()).append(';');
        for (Block b : event.blockList()) left.append(b.getX()).append(',').append(b.getY()).append(',').append(b.getZ()).append(';');
        return left.toString();
    }

    /** The TNT that has just gone off: what protection plugins ask an explosion's entity. */
    private static Entity tnt(org.bukkit.Location at) {
        return (Entity) java.lang.reflect.Proxy.newProxyInstance(Events.class.getClassLoader(),
                new Class<?>[] {org.bukkit.entity.TNTPrimed.class}, (self, method, args) -> switch (method.getName()) {
                    case "getType" -> org.bukkit.entity.EntityType.TNT;
                    case "getLocation" -> at.clone();
                    case "getWorld" -> at.getWorld();
                    case "getUniqueId" -> new java.util.UUID(0x4d43487970657202L, 0);
                    case "getEntityId" -> 0;
                    case "getSource" -> null;
                    case "hashCode" -> 0;
                    case "equals" -> self == args[0];
                    case "toString" -> "CraftTNTPrimed";
                    default -> throw Log.missing("TNTPrimed." + method.getName());
                });
    }

    /** What is about to hurt a mob. The damage it takes, or -1 when cancelled. */
    public static double mobDamage(int id, int kind, int type, String attacker, double amount) {
        LivingEntity victim = Mobs.of(id, kind);
        String what = kind(type);
        Map<DamageModifier, Double> parts = new EnumMap<>(DamageModifier.class);
        Map<DamageModifier, Function<? super Double, Double>> how = new EnumMap<>(DamageModifier.class);
        parts.put(DamageModifier.BASE, amount);
        how.put(DamageModifier.BASE, f -> -0.0);
        Player from = attacker.isEmpty() ? null : player(attacker);
        Entity damager = from == null ? null : what.equals("arrow") ? new HostArrow(from, victim.getLocation()) : from;
        EntityDamageEvent event = damager == null
                ? new EntityDamageEvent(victim, cause(what), source(type), parts, how)
                : new EntityDamageByEntityEvent(damager, victim, cause(what), source(type), parts, how);
        call(event);
        if (event.isCancelled()) return -1;
        Mobs.handle(victim).lastDamage = event;
        Mobs.handle(victim).killer = from;
        return event.getFinalDamage();
    }

    /**
     * A mob about to die, with what it would drop (each stack ends with a dot). The experience and the drops
     * the listeners left, as {@code xp\u0001drops}.
     */
    public static String mobDeath(int id, int kind, int type, int xp, String drops) {
        List<ItemStack> fall = new ArrayList<>();
        for (String one : drops.split("\\.")) {
            if (!one.isEmpty()) fall.add(org.bukkit.craftbukkit.inventory.CraftItemStack.asCraftMirror(Menus.read(Menus.bytes(one))));
        }
        EntityDeathEvent event = new EntityDeathEvent(Mobs.of(id, kind), source(type), fall, xp);
        call(event);
        StringBuilder out = new StringBuilder().append(event.getDroppedExp()).append('\u0001');
        for (ItemStack stack : event.getDrops()) {
            if (stack != null && !stack.getType().isAir()) out.append(Menus.wire(stack)).append('.');
        }
        return out.toString();
    }

    /** A sign's text about to change: the lines to keep, joined by {@code \u0001}, or null when cancelled. */
    public static String sign(String name, int dim, int x, int y, int z, String lines, int front) {
        LegacyComponentSerializer legacy = LegacyComponentSerializer.legacySection();
        List<Component> typed = new ArrayList<>();
        for (String line : lines.split("\u0001", -1)) typed.add(legacy.deserialize(line));
        org.bukkit.event.block.SignChangeEvent event = new org.bukkit.event.block.SignChangeEvent(block(dim, x, y, z),
                player(name), typed, front != 0 ? org.bukkit.block.sign.Side.FRONT : org.bukkit.block.sign.Side.BACK);
        call(event);
        if (event.isCancelled()) return null;
        return event.lines().stream().map(line -> line == null ? "" : legacy.serialize(line)).collect(Collectors.joining("\u0001"));
    }

    /** A chunk the server now holds, or no longer does. */
    public static void chunk(int dim, int x, int z, boolean loaded) {
        org.bukkit.Chunk chunk = Host.server.getWorlds().get(dim).getChunkAt(x, z, false);
        call(loaded ? new org.bukkit.event.world.ChunkLoadEvent(chunk, false) : new org.bukkit.event.world.ChunkUnloadEvent(chunk));
    }

    /** The server's own command changing a game mode; whether a listener cancelled it. */
    public static boolean gameMode(String name, int mode) {
        @SuppressWarnings("deprecation") org.bukkit.GameMode to = org.bukkit.GameMode.getByValue(mode);
        var event = new org.bukkit.event.player.PlayerGameModeChangeEvent(player(name), to,
                org.bukkit.event.player.PlayerGameModeChangeEvent.Cause.COMMAND, null);
        call(event);
        return event.isCancelled();
    }

    /** A player throwing a stack from their hand; whether a listener cancelled it. */
    public static boolean drop(String name, int item) {
        org.bukkit.event.player.PlayerDropItemEvent event =
                new org.bukkit.event.player.PlayerDropItemEvent(player(name), Drops.of(item));
        call(event);
        return event.isCancelled();
    }

    /** A player walking onto an item; whether a listener of either pickup event cancelled it. */
    @SuppressWarnings("deprecation")
    public static boolean pickup(String name, int item) {
        org.bukkit.event.player.PlayerPickupItemEvent old =
                new org.bukkit.event.player.PlayerPickupItemEvent(player(name), Drops.of(item), 0);
        call(old);
        org.bukkit.event.entity.EntityPickupItemEvent event =
                new org.bukkit.event.entity.EntityPickupItemEvent(player(name), Drops.of(item), 0);
        event.setCancelled(old.isCancelled());
        call(event);
        return event.isCancelled();
    }

    /** An item new to the world; whether a listener cancelled it. */
    public static boolean itemSpawn(int item) {
        org.bukkit.event.entity.ItemSpawnEvent event = new org.bukkit.event.entity.ItemSpawnEvent(Drops.of(item));
        call(event);
        return event.isCancelled();
    }

    /** A right click on a player ({@code target}) or a mob; whether a listener cancelled it. */
    public static boolean interactEntity(String name, String target, int id, int kind, boolean at) {
        Entity clicked = target.isEmpty() ? Mobs.of(id, kind) : player(target);
        org.bukkit.event.player.PlayerInteractEntityEvent event = at
                ? new PlayerInteractAtEntityEvent(player(name), clicked, new org.bukkit.util.Vector(), EquipmentSlot.HAND)
                : new PlayerInteractEntityEvent(player(name), clicked, EquipmentSlot.HAND);
        call(event);
        return event.isCancelled();
    }

    private static net.minecraft.core.Holder.Reference<net.minecraft.world.damagesource.DamageType> holder(int type) {
        return ((net.minecraft.core.RegistryAccess) CraftRegistry.getMinecraftRegistry())
                .registryOrThrow(Registries.DAMAGE_TYPE).getHolder(type).orElseThrow();
    }

    private static String kind(int type) { return holder(type).key().location().getPath(); }

    private static CraftDamageSource source(int type) {
        return new CraftDamageSource(new net.minecraft.world.damagesource.DamageSource(holder(type)));
    }

    /**
     * A player is about to die. {@code keep}, the message and the drops as the listeners leave them, joined
     * by U+0001; the drops are {@code -} when untouched, else the stacks that fall instead.
     */
    public static String death(String name, int type, String attacker, String message, boolean keep) {
        Player who = player(name);
        List<ItemStack> drops = new ArrayList<>();
        if (!keep) {
            for (ItemStack item : who.getInventory().getContents()) {
                if (item != null && item.getType() != Material.AIR) drops.add(item.clone());
            }
        }
        List<ItemStack> before = drops.stream().map(ItemStack::clone).toList();
        PlayerDeathEvent event = new PlayerDeathEvent(who, source(type), drops, 0,
                LegacyComponentSerializer.legacySection().deserialize(message));
        event.setKeepInventory(keep);
        call(event);
        String said = event.deathMessage() == null ? "" : LegacyComponentSerializer.legacySection().serialize(event.deathMessage());
        String falls = event.getDrops().equals(before) ? "-"
                : event.getDrops().stream().filter(item -> item != null && item.getType() != Material.AIR)
                        .map(Menus::wire).collect(Collectors.joining(","));
        return (event.getKeepInventory() ? "1" : "0") + "\u0001" + said + "\u0001" + falls;
    }

    public static boolean held(String name, int from, int to) {
        PlayerItemHeldEvent event = new PlayerItemHeldEvent(player(name), from, to);
        call(event);
        return !event.isCancelled();
    }

    /** The server has put the player at the spawn point; a listener may send them elsewhere. */
    public static void respawned(String name) {
        Player who = player(name);
        Location at = who.getLocation();
        ((PlayerBase) who).killer = null;
        PlayerRespawnEvent event = new PlayerRespawnEvent(who, at.clone(), false);
        call(event);
        if (!event.getRespawnLocation().equals(at)) ((PlayerBase) who).move(event.getRespawnLocation());
    }

    /** A player now stands in another dimension than when last looked. */
    public static void changedWorld(String name, int from) {
        call(new org.bukkit.event.player.PlayerChangedWorldEvent(player(name), Host.server.getWorlds().get(from)));
    }

    public static boolean blockBreak(String name, int dim, int x, int y, int z) {
        BlockBreakEvent event = new BlockBreakEvent(block(dim, x, y, z), player(name));
        call(event);
        return !event.isCancelled();
    }

    /** Raised with the block already placed, {@code replaced} being what stood there. */
    public static boolean blockPlace(String name, int dim, int x, int y, int z, int againstX, int againstY, int againstZ,
            int replaced, String key, int count) {
        Block placed = block(dim, x, y, z);
        BlockPlaceEvent event = new BlockPlaceEvent(placed, Blocks.snapshot((BlockBase) placed, replaced),
                block(dim, againstX, againstY, againstZ), item(name, key, count), player(name), true, EquipmentSlot.HAND);
        call(event);
        return !event.isCancelled() && event.canBuild();
    }

    /**
     * {@code action} is 0 left-click block, 1 right-click block, 2 right-click air; {@code face} is the
     * protocol's (down, up, north, south, west, east). Answers 1 to leave the block alone, 2 the held item.
     */
    public static int interact(String name, int action, int dim, int x, int y, int z, int face, String key, int count) {
        Action what = action == 0 ? Action.LEFT_CLICK_BLOCK : action == 1 ? Action.RIGHT_CLICK_BLOCK : Action.RIGHT_CLICK_AIR;
        BlockFace[] faces = {BlockFace.DOWN, BlockFace.UP, BlockFace.NORTH, BlockFace.SOUTH, BlockFace.WEST, BlockFace.EAST};
        boolean air = what == Action.RIGHT_CLICK_AIR;
        PlayerInteractEvent event = new PlayerInteractEvent(player(name), what, item(name, key, count),
                air ? null : block(dim, x, y, z), air ? BlockFace.SOUTH : faces[face], EquipmentSlot.HAND);
        call(event);
        return (!air && event.useInteractedBlock() == Event.Result.DENY ? 1 : 0)
                | (event.useItemInHand() == Event.Result.DENY ? 2 : 0);
    }

    /** Where a move ends up: null when unchanged, else {@code "x y z yaw pitch"} to put the player back to. */
    public static String move(String name, double fromX, double fromY, double fromZ, float fromYaw, float fromPitch,
            double toX, double toY, double toZ, float toYaw, float toPitch) {
        Player player = player(name);
        Location from = new Location(player.getWorld(), fromX, fromY, fromZ, fromYaw, fromPitch);
        Location to = new Location(player.getWorld(), toX, toY, toZ, toYaw, toPitch);
        PlayerMoveEvent event = new PlayerMoveEvent(player, from, to.clone());
        call(event);
        Location end = event.isCancelled() ? event.getFrom() : event.getTo();
        if (end.equals(to)) return null;
        return end.getX() + " " + end.getY() + " " + end.getZ() + " " + end.getYaw() + " " + end.getPitch();
    }
}
