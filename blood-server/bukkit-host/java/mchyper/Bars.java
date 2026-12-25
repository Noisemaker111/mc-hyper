package mchyper;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.function.Function;
import net.minecraft.network.protocol.game.ClientboundBossEventPacket;
import net.minecraft.world.BossEvent;
import org.bukkit.boss.BarColor;
import org.bukkit.boss.BarFlag;
import org.bukkit.boss.BarStyle;
import org.bukkit.boss.BossBar;
import org.bukkit.entity.Player;

/** Boss bars, Bukkit's and Adventure's, drawn with Minecraft's own boss event packets. */
final class Bars {
    private static final Set<Bar> bukkit = new LinkedHashSet<>();
    private static final Map<net.kyori.adventure.bossbar.BossBar, Shown> adventure = new LinkedHashMap<>();

    private static final class Event extends BossEvent {
        Event(String title) {
            super(UUID.randomUUID(), Packets.vanilla(Packets.legacy(title)), BossBarColor.PINK, BossBarOverlay.PROGRESS);
        }
    }

    private static void send(Set<PlayerBase> viewers, Function<BossEvent, ClientboundBossEventPacket> packet, BossEvent event) {
        for (PlayerBase viewer : viewers) Packets.send(viewer, packet.apply(event));
    }

    static BossBar create(String title, BarColor color, BarStyle style, BarFlag[] flags) {
        Bar bar = new Bar(title);
        bar.setColor(color);
        bar.setStyle(style);
        for (BarFlag flag : flags) bar.addFlag(flag);
        bukkit.add(bar);
        return bar;
    }

    private static final class Bar implements BossBar {
        private final Event event;
        private String title;
        private BarColor color = BarColor.PINK;
        private BarStyle style = BarStyle.SOLID;
        private final Set<BarFlag> flags = java.util.EnumSet.noneOf(BarFlag.class);
        private boolean visible = true;
        private final Set<PlayerBase> viewers = new LinkedHashSet<>();

        Bar(String title) {
            this.title = title;
            event = new Event(title);
        }

        private void update(Function<BossEvent, ClientboundBossEventPacket> packet) {
            if (visible) send(viewers, packet, event);
        }

        public String getTitle() { return title; }
        public void setTitle(String text) {
            title = text;
            event.setName(Packets.vanilla(Packets.legacy(text)));
            update(ClientboundBossEventPacket::createUpdateNamePacket);
        }
        public BarColor getColor() { return color; }
        public void setColor(BarColor to) {
            color = to;
            event.setColor(BossEvent.BossBarColor.valueOf(to.name()));
            update(ClientboundBossEventPacket::createUpdateStylePacket);
        }
        public BarStyle getStyle() { return style; }
        public void setStyle(BarStyle to) {
            style = to;
            event.setOverlay(BossEvent.BossBarOverlay.valueOf(to == BarStyle.SOLID ? "PROGRESS" : to.name().replace("SEGMENTED", "NOTCHED")));
            update(ClientboundBossEventPacket::createUpdateStylePacket);
        }
        public void addFlag(BarFlag flag) { flags.add(flag); applyFlags(); }
        public void removeFlag(BarFlag flag) { flags.remove(flag); applyFlags(); }
        private void applyFlags() {
            event.setDarkenScreen(flags.contains(BarFlag.DARKEN_SKY));
            event.setPlayBossMusic(flags.contains(BarFlag.PLAY_BOSS_MUSIC));
            event.setCreateWorldFog(flags.contains(BarFlag.CREATE_FOG));
            update(ClientboundBossEventPacket::createUpdatePropertiesPacket);
        }
        public boolean hasFlag(BarFlag flag) { return flags.contains(flag); }
        public void setProgress(double progress) {
            if (!(progress >= 0 && progress <= 1)) throw new IllegalArgumentException("Progress must be between 0.0 and 1.0 (" + progress + ")");
            event.setProgress((float) progress);
            update(ClientboundBossEventPacket::createUpdateProgressPacket);
        }
        public double getProgress() { return event.getProgress(); }
        public void addPlayer(Player player) {
            if (viewers.add((PlayerBase) player) && visible) Packets.send((PlayerBase) player, ClientboundBossEventPacket.createAddPacket(event));
        }
        public void removePlayer(Player player) {
            if (viewers.remove(player) && visible) Packets.send((PlayerBase) player, ClientboundBossEventPacket.createRemovePacket(event.getId()));
        }
        public void removeAll() { for (Player player : getPlayers()) removePlayer(player); }
        public List<Player> getPlayers() { return new ArrayList<>(viewers); }
        public void setVisible(boolean to) {
            if (to == visible) return;
            visible = to;
            send(viewers, to ? ClientboundBossEventPacket::createAddPacket : e -> ClientboundBossEventPacket.createRemovePacket(e.getId()), event);
        }
        public boolean isVisible() { return visible; }
        @SuppressWarnings("deprecation") public void show() { setVisible(true); }
        @SuppressWarnings("deprecation") public void hide() { setVisible(false); }
    }

    /** An Adventure bar as its viewers see it; the bar tells it every change. */
    private static final class Shown implements net.kyori.adventure.bossbar.BossBar.Listener {
        final Event event = new Event("");
        final Set<PlayerBase> viewers = new LinkedHashSet<>();

        void copy(net.kyori.adventure.bossbar.BossBar bar) {
            event.setName(Packets.vanilla(bar.name()));
            event.setProgress(bar.progress());
            event.setColor(BossEvent.BossBarColor.valueOf(bar.color().name()));
            event.setOverlay(BossEvent.BossBarOverlay.valueOf(bar.overlay().name()));
            event.setDarkenScreen(bar.hasFlag(net.kyori.adventure.bossbar.BossBar.Flag.DARKEN_SCREEN));
            event.setPlayBossMusic(bar.hasFlag(net.kyori.adventure.bossbar.BossBar.Flag.PLAY_BOSS_MUSIC));
            event.setCreateWorldFog(bar.hasFlag(net.kyori.adventure.bossbar.BossBar.Flag.CREATE_WORLD_FOG));
        }

        private void changed(net.kyori.adventure.bossbar.BossBar bar, Function<BossEvent, ClientboundBossEventPacket> packet) {
            copy(bar);
            send(viewers, packet, event);
        }

        public void bossBarNameChanged(net.kyori.adventure.bossbar.BossBar bar, net.kyori.adventure.text.Component was,
                net.kyori.adventure.text.Component now) {
            changed(bar, ClientboundBossEventPacket::createUpdateNamePacket);
        }
        public void bossBarProgressChanged(net.kyori.adventure.bossbar.BossBar bar, float was, float now) {
            changed(bar, ClientboundBossEventPacket::createUpdateProgressPacket);
        }
        public void bossBarColorChanged(net.kyori.adventure.bossbar.BossBar bar, net.kyori.adventure.bossbar.BossBar.Color was,
                net.kyori.adventure.bossbar.BossBar.Color now) {
            changed(bar, ClientboundBossEventPacket::createUpdateStylePacket);
        }
        public void bossBarOverlayChanged(net.kyori.adventure.bossbar.BossBar bar, net.kyori.adventure.bossbar.BossBar.Overlay was,
                net.kyori.adventure.bossbar.BossBar.Overlay now) {
            changed(bar, ClientboundBossEventPacket::createUpdateStylePacket);
        }
        public void bossBarFlagsChanged(net.kyori.adventure.bossbar.BossBar bar, Set<net.kyori.adventure.bossbar.BossBar.Flag> added,
                Set<net.kyori.adventure.bossbar.BossBar.Flag> removed) {
            changed(bar, ClientboundBossEventPacket::createUpdatePropertiesPacket);
        }
    }

    static void show(PlayerBase player, net.kyori.adventure.bossbar.BossBar bar) {
        Shown shown = adventure.get(bar);
        if (shown == null) {
            shown = new Shown();
            adventure.put(bar, shown);
            bar.addListener(shown);
        }
        shown.copy(bar);
        if (shown.viewers.add(player)) Packets.send(player, ClientboundBossEventPacket.createAddPacket(shown.event));
    }

    static void hide(PlayerBase player, net.kyori.adventure.bossbar.BossBar bar) {
        Shown shown = adventure.get(bar);
        if (shown == null || !shown.viewers.remove(player)) return;
        Packets.send(player, ClientboundBossEventPacket.createRemovePacket(shown.event.getId()));
        if (shown.viewers.isEmpty()) {
            bar.removeListener(shown);
            adventure.remove(bar);
        }
    }

    /** A player left: the bars forget them without sending anything. */
    static void forget(PlayerBase player) {
        for (Bar bar : bukkit) bar.viewers.remove(player);
        adventure.entrySet().removeIf(entry -> {
            Shown shown = entry.getValue();
            shown.viewers.remove(player);
            if (!shown.viewers.isEmpty()) return false;
            entry.getKey().removeListener(shown);
            return true;
        });
    }
}
