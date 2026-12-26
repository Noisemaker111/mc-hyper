package mchyper;

import com.mojang.authlib.GameProfile;
import io.netty.channel.ChannelInboundHandlerAdapter;
import io.netty.channel.embedded.EmbeddedChannel;
import java.util.UUID;
import net.minecraft.network.Connection;
import net.minecraft.network.PacketSendListener;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.PacketFlow;
import net.minecraft.network.protocol.game.ClientGamePacketListener;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.server.network.ServerGamePacketListenerImpl;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.entity.CraftPlayer;

/**
 * A player as Minecraft's own code knows them: {@code CraftPlayer.getHandle()}. Plugins send packets through its
 * connection. Like {@link HostLevel} it is made without its constructor, which wants a running Minecraft server, so
 * whatever else is asked of it fails at that call.
 */
public final class HostPlayer extends ServerPlayer {
    private CraftPlayer player;
    private GameProfile profile;

    private HostPlayer() { super(null, null, null, null); }

    /** {@code player}'s handle, the same one each time. */
    public static ServerPlayer of(CraftPlayer player) {
        synchronized (player) {
            if (((PlayerBase) player).handle instanceof HostPlayer made) return made;
            HostPlayer handle = blank(HostPlayer.class);
            handle.player = player;
            handle.profile = new GameProfile(player.getUniqueId(), player.getName());
            handle.connection = Link.to(player);
            ((PlayerBase) player).handle = handle;
            return handle;
        }
    }

    @Override public GameProfile getGameProfile() { return profile; }
    @Override public UUID getUUID() { return player.getUniqueId(); }
    @Override public String getScoreboardName() { return player.getName(); }
    @Override public ServerLevel serverLevel() { return ((CraftWorld) player.getWorld()).getHandle(); }

    private static final sun.misc.Unsafe UNSAFE = unsafe();

    private static sun.misc.Unsafe unsafe() {
        try {
            var field = Class.forName("sun.misc.Unsafe").getDeclaredField("theUnsafe");
            field.setAccessible(true);
            return (sun.misc.Unsafe) field.get(null);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
    }

    private static <T> T blank(Class<T> type) {
        try {
            return type.cast(UNSAFE.allocateInstance(type));
        } catch (InstantiationException e) {
            throw new IllegalStateException(e);
        }
    }

    /**
     * The player's connection. A packet goes through its channel's handlers, where plugins put theirs before
     * {@code packet_handler} to see and change what other plugins send, and what comes out is sent.
     */
    private static final class Link extends ServerGamePacketListenerImpl {
        private PlayerBase to;
        private EmbeddedChannel channel;

        private Link() { super(null, null, null, null); }

        @SuppressWarnings("deprecation")
        static Link to(PlayerBase player) {
            Link link = blank(Link.class);
            link.to = player;
            link.channel = new EmbeddedChannel();
            link.channel.pipeline().addLast("packet_handler", new ChannelInboundHandlerAdapter());
            Connection connection = new Connection(PacketFlow.SERVERBOUND);
            connection.channel = link.channel;
            try {
                // `connection` is final: only the constructor that did not run sets it.
                UNSAFE.putObject(link, UNSAFE.objectFieldOffset(net.minecraft.server.network.ServerCommonPacketListenerImpl.class.getDeclaredField("connection")), connection);
            } catch (NoSuchFieldException e) {
                throw new IllegalStateException(e);
            }
            return link;
        }

        @Override public void send(Packet<?> packet) { send(packet, null); }

        @SuppressWarnings("unchecked")
        @Override public void send(Packet<?> packet, PacketSendListener listener) {
            synchronized (channel) {
                channel.writeAndFlush(packet);
                channel.runPendingTasks();
                channel.checkException();
                for (Object out; (out = channel.readOutbound()) != null; ) Packets.send(to, (Packet<? super ClientGamePacketListener>) out);
            }
            if (listener != null) listener.onSuccess();
        }
    }
}
