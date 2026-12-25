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
                | (heard(PlayerRespawnEvent.getHandlerList()) ? 256 : 0);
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
     * What is about to hurt a player, before their armour: {@code type} is the damage type's network id and
     * {@code attacker} the player who dealt it, if one did. The damage to deal, or -1 when cancelled.
     */
    public static double damage(String name, int type, String attacker, double amount) {
        DamageType kind = ((net.minecraft.core.RegistryAccess) CraftRegistry.getMinecraftRegistry())
                .registryOrThrow(Registries.DAMAGE_TYPE).getHolder(type).map(holder -> {
                    var source = new net.minecraft.world.damagesource.DamageSource(holder);
                    return new DamageType(holder.key().location().getPath(), new CraftDamageSource(source));
                }).orElseThrow();
        DamageCause cause = switch (kind.key()) {
            case "player_attack", "mob_attack" -> DamageCause.ENTITY_ATTACK;
            case "arrow" -> DamageCause.PROJECTILE;
            case "explosion" -> DamageCause.ENTITY_EXPLOSION;
            case "lava" -> DamageCause.LAVA;
            case "starve" -> DamageCause.STARVATION;
            case "magic" -> DamageCause.MAGIC;
            case "wither" -> DamageCause.WITHER;
            case "generic_kill" -> DamageCause.KILL;
            default -> DamageCause.CUSTOM;
        };
        // An arrow has no entity here, so its shooter is not named as the damager.
        EntityDamageEvent event = attacker.isEmpty() || !kind.key().equals("player_attack")
                ? new EntityDamageEvent(player(name), cause, kind.source(), amount)
                : new EntityDamageByEntityEvent(player(attacker), player(name), cause, kind.source(), amount);
        call(event);
        return event.isCancelled() ? -1 : event.getDamage();
    }

    private record DamageType(String key, CraftDamageSource source) {}

    public static boolean held(String name, int from, int to) {
        PlayerItemHeldEvent event = new PlayerItemHeldEvent(player(name), from, to);
        call(event);
        return !event.isCancelled();
    }

    /** The server has put the player at the spawn point; a listener may send them elsewhere. */
    public static void respawned(String name) {
        Player who = player(name);
        Location at = who.getLocation();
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
