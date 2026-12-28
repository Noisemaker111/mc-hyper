import java.nio.file.Path;
import java.util.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.inventory.*;
import net.minecraft.world.item.*;

/** Every registered window and ClickType. Each question gives the initial cursor, occupied slots and a sequence
 *  of slot:button pairs. Include the hotbar even in a window that doesn't display it. */
final class AskMenus {
    static String stack(ItemStack s) {
        return s.isEmpty() ? "-" : BuiltInRegistries.ITEM.getId(s.getItem()) + "*" + s.getCount();
    }

    static String state(AbstractContainerMenu m, ServerPlayer p, int hot) {
        var out = new StringBuilder(stack(m.getCarried()));
        for (int i = 0; i < m.slots.size(); i++) {
            if (m.getSlot(i).hasItem()) out.append(",").append(i).append("=").append(stack(m.getSlot(i).getItem()));
        }
        if (hot < 0) {
            for (int i = 0; i < 9; i++) {
                ItemStack s = p.getInventory().getItem(i);
                if (!s.isEmpty()) out.append(",h").append(i).append("=").append(stack(s));
            }
        }
        return out.toString();
    }

    static void ask(MenuType<?> type, ClickType click, int pass, ServerPlayer p) throws Exception {
        var inv = p.getInventory();
        inv.clearContent();
        p.getAbilities().instabuild = click == ClickType.CLONE && pass == 0;
        var m = type.create(1, inv);
        int first = -1, hot = -1;
        for (int i = 0; i < m.slots.size(); i++) {
            var slot = m.getSlot(i);
            if (slot.container != inv) continue;
            if (slot.getContainerSlot() == 9) first = i;
            if (slot.getContainerSlot() == 0) hot = i;
        }
        boolean book = m instanceof LecternMenu;
        if (!book && (first < 0 || hot < 0)) throw new IllegalStateException("No player inventory in " + m);
        int source = book ? 0 : first;
        Item item = book ? Items.WRITTEN_BOOK : pass == 0 ? Items.STONE : Items.ENDER_PEARL;
        m.getSlot(source).set(new ItemStack(item, book ? 1 : 7));
        if (!book) {
            inv.setItem(0, new ItemStack(Items.DIRT, 2));
            if (pass != 0) inv.setItem(1, new ItemStack(item, 14));
        }

        int at = source, button = 0;
        switch (click) {
            case PICKUP -> {
                if (pass == 0) button = 1;
                else m.setCarried(new ItemStack(item, 11));
            }
            case QUICK_MOVE -> { if (pass != 0 && !book) at = hot + 1; }
            case SWAP, THROW -> button = pass;
            case CLONE -> button = 2;
            case QUICK_CRAFT, PICKUP_ALL -> {
                m.setCarried(new ItemStack(book ? Items.STONE : item, 9));
                if (!book) at = first + 1;
                button = pass;
            }
        }
        String before = state(m, p, hot);
        var actions = new StringJoiner(",");
        if (click == ClickType.QUICK_CRAFT) {
            int kind = button << 2;
            actions.add("-999:" + kind).add(at + ":" + (kind + 1));
            if (!book) actions.add((at + 1) + ":" + (kind + 1));
            actions.add("-999:" + (kind + 2));
        } else actions.add(at + ":" + button);
        for (String action : actions.toString().split(",")) {
            String[] pair = action.split(":");
            m.clicked(Integer.parseInt(pair[0]), Integer.parseInt(pair[1]), click, p);
        }
        String name = BuiltInRegistries.MENU.getKey(type).getPath();
        String what = "menu-click/" + name + "/" + click.name().toLowerCase(Locale.ROOT);
        String input = "type=" + BuiltInRegistries.MENU.getId(type) + " mode=" + click.ordinal()
            + " first=" + first + " hot=" + hot + " slots=" + m.slots.size()
            + " creative=" + (p.getAbilities().instabuild ? 1 : 0) + " before=" + before + " clicks=" + actions;
        Scene.question(what, input, state(m, p, hot));
    }

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        AskItems.level = AskMobs.level = Scene.level;
        Scene.open("menus", args[0]);
        Watch.listen();
        var p = AskItems.hero(Scene.seed(0), ItemStack.EMPTY);
        for (var type : BuiltInRegistries.MENU) {
            for (var click : ClickType.values()) {
                for (int pass = 0; pass < 2; pass++) ask(type, click, pass, p);
            }
        }
        Scene.close("menus");
        Runtime.getRuntime().halt(0);
    }
}
