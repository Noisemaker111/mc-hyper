package mchyper;

import io.netty.buffer.Unpooled;
import io.papermc.paper.adventure.PaperAdventure;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.chat.ComponentSerialization;
import net.minecraft.world.entity.player.Inventory;
import org.bukkit.craftbukkit.CraftRegistry;
import org.bukkit.craftbukkit.entity.CraftHumanEntity;
import org.bukkit.craftbukkit.inventory.CraftContainer;
import org.bukkit.craftbukkit.inventory.CraftInventory;
import org.bukkit.craftbukkit.inventory.CraftInventoryCustom;
import org.bukkit.craftbukkit.inventory.CraftInventoryPlayer;
import org.bukkit.craftbukkit.inventory.CraftItemStack;
import org.bukkit.entity.HumanEntity;
import org.bukkit.event.Event;
import org.bukkit.event.inventory.ClickType;
import org.bukkit.event.inventory.InventoryAction;
import org.bukkit.event.inventory.InventoryClickEvent;
import org.bukkit.event.inventory.InventoryCloseEvent;
import org.bukkit.event.inventory.InventoryOpenEvent;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.InventoryView;
import org.bukkit.inventory.ItemStack;

/**
 * The windows plugins open and the player inventory they read and write. The server owns the player's
 * items and frames the packets; the items themselves are Minecraft's own, encoded by its stream codec.
 * A line to the server is U+0002, player, U+0001, what to do.
 */
public final class Menus {
    /** The window each player has open. */
    private static final Map<PlayerBase, View> open = new LinkedHashMap<>();
    /**
     * The inventories plugins have read. A plugin may keep a stack from one and change it ticks later, so they
     * stay, as CraftBukkit's stacks stay the player's own; {@link #flush} sends back what changed.
     */
    private static final Map<PlayerBase, Items> read = new LinkedHashMap<>();

    private static final int SLOTS = 41;

    static void tell(PlayerBase player, String what) {
        Log.log("\u0002" + player.getName() + "\u0001" + what);
    }

    /** A change to the world itself, applied when the server is next asked to act. */
    static void world(String what) { Log.log("\u0002\u0001" + what); }

    private static RegistryFriendlyByteBuf buffer() {
        return new RegistryFriendlyByteBuf(Unpooled.buffer(), (net.minecraft.core.RegistryAccess) CraftRegistry.getMinecraftRegistry());
    }

    private static final byte[] DIGITS = "0123456789abcdef".getBytes(java.nio.charset.StandardCharsets.ISO_8859_1);

    static String hex(io.netty.buffer.ByteBuf buf) {
        byte[] bytes = new byte[buf.readableBytes()], out = new byte[bytes.length * 2];
        buf.getBytes(buf.readerIndex(), bytes);
        for (int i = 0; i < bytes.length; i++) {
            out[i * 2] = DIGITS[bytes[i] >> 4 & 15];
            out[i * 2 + 1] = DIGITS[bytes[i] & 15];
        }
        return new String(out, java.nio.charset.StandardCharsets.ISO_8859_1);
    }

    private static String hex(net.minecraft.world.item.ItemStack item) {
        RegistryFriendlyByteBuf buf = buffer();
        net.minecraft.world.item.ItemStack.OPTIONAL_STREAM_CODEC.encode(buf, item);
        return hex(buf);
    }

    /** A stack as the game puts it on the wire, in hex. */
    static String wire(ItemStack item) { return hex(org.bukkit.craftbukkit.inventory.CraftItemStack.asNMSCopy(item)); }

    /** What the server holds for one of a player's slots, or for slot -1 the data plugins keep on them. */
    static byte[] fetch(int entity, int slot) { return fetch(Bridge.SLOT, entity, slot); }

    /** Bytes the server answers seven to a reply, their length first. */
    static byte[] fetch(int op, int a, int b) {
        byte[] bytes = new byte[(int) Bridge.ask(op, a, b, -1, 0, 0)];
        for (int at = 0; at < bytes.length; at += 7) {
            long chunk = Bridge.ask(op, a, b, at, 0, 0);
            for (int i = 0; i < 7 && at + i < bytes.length; i++) bytes[at + i] = (byte) (chunk >>> (8 * (6 - i)));
        }
        return bytes;
    }

    /** A stack from the bytes {@link #wire} writes. */
    static net.minecraft.world.item.ItemStack stack(byte[] bytes) {
        if (bytes.length == 0) return net.minecraft.world.item.ItemStack.EMPTY;
        RegistryFriendlyByteBuf buf = buffer();
        buf.writeBytes(bytes);
        return net.minecraft.world.item.ItemStack.OPTIONAL_STREAM_CODEC.decode(buf);
    }

    // ---- the player's own items ----------------------------------------------------------

    /** Bukkit's view of the player's items, as the server holds them when first read in this call. */
    static synchronized Items inventory(PlayerBase player) {
        Items items = read.get(player);
        if (items == null) {
            items = new Items(player);
            read.put(player, items);
        }
        items.refresh();
        return items;
    }

    static final class Items extends CraftInventoryPlayer {
        private final PlayerBase player;
        private final net.minecraft.world.item.ItemStack[] were = new net.minecraft.world.item.ItemStack[SLOTS];
        /** Whether the stacks are what the server holds: read or refreshed since the last {@link #flush}. */
        private boolean current;

        Items(PlayerBase player) {
            super(new Inventory(null));
            this.player = player;
            java.util.Arrays.fill(were, net.minecraft.world.item.ItemStack.EMPTY);
        }

        /**
         * Takes what the server changed since the last look. A stack that is still the same item is changed
         * where it is, so one a plugin kept stays the player's.
         */
        void refresh() {
            if (current) return;
            current = true;
            Inventory held = (Inventory) getInventory();
            held.selected = (int) Bridge.ask(Bridge.PLAYER, player.getEntityId(), 7, 0, 0, 0);
            for (int slot = 0; slot < SLOTS; slot++) {
                net.minecraft.world.item.ItemStack item = fetch(player.getEntityId(), slot);
                if (net.minecraft.world.item.ItemStack.matches(were[slot], item)) continue;
                were[slot] = item.copy();
                net.minecraft.world.item.ItemStack mine = held.getItem(slot);
                if (!mine.isEmpty() && !item.isEmpty() && net.minecraft.world.item.ItemStack.isSameItem(mine, item)) {
                    mine.setCount(item.getCount());
                    ((net.minecraft.core.component.PatchedDataComponentMap) mine.getComponents()).restorePatch(item.getComponentsPatch());
                } else {
                    held.setItem(slot, item);
                }
            }
        }

        private static net.minecraft.world.item.ItemStack fetch(int entity, int slot) {
            return stack(Menus.fetch(entity, slot));
        }

        private void send() {
            Inventory held = (Inventory) getInventory();
            for (int slot = 0; slot < SLOTS; slot++) {
                net.minecraft.world.item.ItemStack now = held.getItem(slot);
                if (net.minecraft.world.item.ItemStack.matches(were[slot], now)) continue;
                were[slot] = now.copy();
                tell(player, "slot " + slot + " " + hex(now));
            }
        }

        @Override public HumanEntity getHolder() { return player; }
        @Override public void setItem(int slot, ItemStack item) {
            ((Inventory) getInventory()).setItem(slot, CraftItemStack.asNMSCopy(item));
        }
        @Override public void setHeldItemSlot(int slot) { throw Log.missing("PlayerInventory.setHeldItemSlot"); }
    }

    // ---- windows -------------------------------------------------------------------------

    static InventoryView current(PlayerBase player) {
        View view = open.get(player);
        if (view != null) return view;
        // With no window open a player looks at their own inventory and its crafting grid.
        return new View(player, new CraftInventoryCustom(null, InventoryType.CRAFTING));
    }

    static InventoryView open(PlayerBase player, org.bukkit.inventory.Inventory top) {
        net.minecraft.world.inventory.MenuType<?> menu = CraftContainer.getNotchInventoryType(top);
        if (menu == null) throw Log.missing("HumanEntity.openInventory of " + top.getType());
        if (open.containsKey(player)) closed(player, InventoryCloseEvent.Reason.OPEN_NEW);
        View view = new View(player, top);
        InventoryOpenEvent event = new InventoryOpenEvent(view);
        call(event);
        if (event.isCancelled()) return null;
        open.put(player, view);
        ((CraftInventory) top).getInventory().onOpen((CraftHumanEntity) player);
        RegistryFriendlyByteBuf title = buffer();
        ComponentSerialization.TRUSTED_STREAM_CODEC.encode(title, PaperAdventure.asVanilla(view.title()));
        view.sent = view.items();
        tell(player, "open " + BuiltInRegistries.MENU.getId(menu) + " " + view.sent.size() + " " + hex(title) + " " + encode(view.sent));
        return view;
    }

    private static String encode(List<net.minecraft.world.item.ItemStack> items) {
        StringBuilder out = new StringBuilder();
        // Each stack ends with a dot, so the server can tell them apart even when it cannot read one.
        for (net.minecraft.world.item.ItemStack item : items) out.append(hex(item)).append('.');
        return out.toString();
    }

    /** The plugin, or the server for it, closes the window. */
    static void close(PlayerBase player, InventoryCloseEvent.Reason reason) {
        if (!open.containsKey(player)) return;
        closed(player, reason);
        tell(player, "close");
    }

    /** The window is gone: raise the close event and forget it. */
    static void closed(PlayerBase player, InventoryCloseEvent.Reason reason) {
        View view = open.remove(player);
        if (view == null) return;
        ((CraftInventory) view.top).getInventory().onClose((CraftHumanEntity) player);
        call(new InventoryCloseEvent(view, reason));
    }

    /** A player left. */
    static void forget(PlayerBase player) {
        closed(player, InventoryCloseEvent.Reason.DISCONNECT);
        read.remove(player);
    }

    /** Brings a kept inventory up to date before a kept stack of it is worked on. */
    static void refresh(PlayerBase player) {
        Items items = read.get(player);
        if (items != null) items.refresh();
    }

    /** Sends the server what plugins changed in open windows and inventories since the last call. */
    static synchronized void flush() {
        for (Items items : read.values()) {
            items.send();
            items.current = false;
        }
        for (Map.Entry<PlayerBase, View> entry : open.entrySet()) {
            View view = entry.getValue();
            List<net.minecraft.world.item.ItemStack> now = view.items();
            boolean same = now.size() == view.sent.size();
            for (int i = 0; same && i < now.size(); i++) same = net.minecraft.world.item.ItemStack.matches(now.get(i), view.sent.get(i));
            if (same) continue;
            view.sent = now;
            tell(entry.getKey(), "items " + now.size() + " " + encode(now));
        }
    }

    private static void call(Event event) {
        try {
            org.bukkit.Bukkit.getPluginManager().callEvent(event);
        } catch (Throwable t) {
            Log.report(t);
        }
    }

    /**
     * One click in the player's open plugin window, numbered as the protocol does. 1 when a listener
     * cancelled it, 0 when it may happen, -1 when no window is open.
     */
    static int click(PlayerBase player, int slot, int button, int mode, boolean creative) {
        View view = open.get(player);
        if (view == null) return -1;
        boolean outside = slot < 0;
        ItemStack at = outside ? null : view.getItem(slot);
        boolean empty = at == null || at.getType().isAir();
        ClickType click;
        InventoryAction action;
        switch (mode) {
            case 0 -> {
                click = button == 0 ? ClickType.LEFT : ClickType.RIGHT;
                if (slot == -999) click = button == 0 ? ClickType.WINDOW_BORDER_LEFT : ClickType.WINDOW_BORDER_RIGHT;
                ItemStack cursor = view.getCursor();
                action = cursor.getType().isAir()
                        ? empty ? InventoryAction.NOTHING : button == 0 ? InventoryAction.PICKUP_ALL : InventoryAction.PICKUP_HALF
                        : outside ? button == 0 ? InventoryAction.DROP_ALL_CURSOR : InventoryAction.DROP_ONE_CURSOR
                        : empty || at.isSimilar(cursor) ? button == 0 ? InventoryAction.PLACE_ALL : InventoryAction.PLACE_ONE
                        : InventoryAction.SWAP_WITH_CURSOR;
            }
            case 1 -> {
                click = button == 0 ? ClickType.SHIFT_LEFT : ClickType.SHIFT_RIGHT;
                action = empty ? InventoryAction.NOTHING : InventoryAction.MOVE_TO_OTHER_INVENTORY;
            }
            case 2 -> {
                click = button == 40 ? ClickType.SWAP_OFFHAND : ClickType.NUMBER_KEY;
                action = InventoryAction.HOTBAR_SWAP;
            }
            case 3 -> {
                click = ClickType.MIDDLE;
                action = !empty && creative ? InventoryAction.CLONE_STACK : InventoryAction.NOTHING;
            }
            case 4 -> {
                click = button == 0 ? ClickType.DROP : ClickType.CONTROL_DROP;
                action = empty ? InventoryAction.NOTHING : button == 0 ? InventoryAction.DROP_ONE_SLOT : InventoryAction.DROP_ALL_SLOT;
            }
            default -> {
                click = ClickType.DOUBLE_CLICK;
                action = InventoryAction.NOTHING;
            }
        }
        InventoryType.SlotType type = outside ? InventoryType.SlotType.OUTSIDE : view.getSlotType(slot);
        InventoryClickEvent event = click == ClickType.NUMBER_KEY
                ? new InventoryClickEvent(view, type, slot, click, action, button)
                : new InventoryClickEvent(view, type, slot, click, action);
        call(event);
        return event.isCancelled() || action == InventoryAction.NOTHING ? 1 : 0;
    }

    static net.minecraft.world.item.ItemStack read(RegistryFriendlyByteBuf buf) {
        return net.minecraft.world.item.ItemStack.OPTIONAL_STREAM_CODEC.decode(buf);
    }

    static RegistryFriendlyByteBuf bytes(String hex) {
        RegistryFriendlyByteBuf buf = buffer();
        buf.writeBytes(java.util.HexFormat.of().parseHex(hex));
        return buf;
    }

    static ItemStack cursor(PlayerBase player) {
        byte[] held = fetch(player.getEntityId(), -2);
        RegistryFriendlyByteBuf buf = buffer();
        buf.writeBytes(held);
        return org.bukkit.craftbukkit.inventory.CraftItemStack.asCraftMirror(read(buf));
    }

    /** What the player moved in the open window, which the plugin's inventory now holds. */
    static void moved(PlayerBase player, String items) {
        View view = open.get(player);
        if (view == null) return;
        net.minecraft.world.Container held = ((CraftInventory) view.top).getInventory();
        RegistryFriendlyByteBuf buf = bytes(items.replace(".", ""));
        for (int i = 0; i < held.getContainerSize(); i++) held.setItem(i, read(buf));
        view.sent = view.items();
    }

    /** A drag about to spread the cursor: {@code changes} is {@code slot:stack,} for each slot it would fill. */
    static boolean drag(PlayerBase player, String changes, String cursor, int button) {
        View view = open.get(player);
        if (view == null) return false;
        Map<Integer, ItemStack> spread = new LinkedHashMap<>();
        for (String change : changes.split(",")) {
            if (change.isEmpty()) continue;
            int colon = change.indexOf(':');
            spread.put(Integer.parseInt(change.substring(0, colon)),
                    org.bukkit.craftbukkit.inventory.CraftItemStack.asCraftMirror(read(bytes(change.substring(colon + 1)))));
        }
        ItemStack left = org.bukkit.craftbukkit.inventory.CraftItemStack.asCraftMirror(read(bytes(cursor)));
        org.bukkit.event.inventory.InventoryDragEvent event = new org.bukkit.event.inventory.InventoryDragEvent(view,
                left.getType().isAir() ? null : left, view.getCursor(), ((button >> 2) & 3) == 1, spread);
        call(event);
        return !event.isCancelled();
    }

    /** A window: the plugin's inventory on top, the player's main slots and hotbar below. */
    static final class View implements InventoryView {
        final PlayerBase player;
        final org.bukkit.inventory.Inventory top;
        List<net.minecraft.world.item.ItemStack> sent = new ArrayList<>();

        View(PlayerBase player, org.bukkit.inventory.Inventory top) {
            this.player = player;
            this.top = top;
        }

        List<net.minecraft.world.item.ItemStack> items() {
            net.minecraft.world.Container held = ((CraftInventory) top).getInventory();
            List<net.minecraft.world.item.ItemStack> out = new ArrayList<>(held.getContainerSize());
            for (int i = 0; i < held.getContainerSize(); i++) out.add(held.getItem(i).copy());
            return out;
        }

        public org.bukkit.inventory.Inventory getTopInventory() { return top; }
        public org.bukkit.inventory.Inventory getBottomInventory() { return inventory(player); }
        public HumanEntity getPlayer() { return player; }
        public InventoryType getType() { return top.getType(); }

        public org.bukkit.inventory.Inventory getInventory(int raw) {
            if (raw < 0 || raw >= countSlots()) return null;
            return raw < top.getSize() ? top : getBottomInventory();
        }

        public int convertSlot(int raw) {
            if (raw < top.getSize()) return raw;
            int below = raw - top.getSize();
            return below < 27 ? below + 9 : below - 27;
        }

        public ItemStack getItem(int raw) {
            org.bukkit.inventory.Inventory in = getInventory(raw);
            return in == null ? null : in.getItem(convertSlot(raw));
        }

        public void setItem(int raw, ItemStack item) {
            org.bukkit.inventory.Inventory in = getInventory(raw);
            if (in != null) in.setItem(convertSlot(raw), item);
        }

        public InventoryType.SlotType getSlotType(int raw) {
            if (raw < 0) return InventoryType.SlotType.OUTSIDE;
            return raw - top.getSize() >= 27 ? InventoryType.SlotType.QUICKBAR : InventoryType.SlotType.CONTAINER;
        }

        public void setCursor(ItemStack item) { player.setItemOnCursor(item); }
        public ItemStack getCursor() { return player.getItemOnCursor(); }
        public void close() { Menus.close(player, InventoryCloseEvent.Reason.PLUGIN); }
        public int countSlots() { return top.getSize() + 36; }
        public boolean setProperty(InventoryView.Property property, int value) { throw Log.missing("InventoryView.setProperty"); }

        @Override public net.kyori.adventure.text.Component title() {
            return top instanceof CraftInventoryCustom custom ? titled(custom) : top.getType().defaultTitle();
        }

        private static net.kyori.adventure.text.Component titled(CraftInventoryCustom custom) {
            try {
                Object held = ((CraftInventory) custom).getInventory();
                java.lang.reflect.Method title = held.getClass().getMethod("title");
                title.setAccessible(true);
                return (net.kyori.adventure.text.Component) title.invoke(held);
            } catch (ReflectiveOperationException e) {
                throw new IllegalStateException(e);
            }
        }

        public String getTitle() {
            return net.kyori.adventure.text.serializer.legacy.LegacyComponentSerializer.legacySection().serialize(title());
        }

        public String getOriginalTitle() { return getTitle(); }
        public void setTitle(String title) { throw Log.missing("InventoryView.setTitle"); }
    }
}
