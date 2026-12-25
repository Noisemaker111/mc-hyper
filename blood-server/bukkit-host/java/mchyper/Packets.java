package mchyper;

import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import io.papermc.paper.adventure.PaperAdventure;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.serializer.legacy.LegacyComponentSerializer;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.game.ClientGamePacketListener;
import net.minecraft.network.protocol.game.ClientboundSetActionBarTextPacket;
import net.minecraft.network.protocol.game.ClientboundSoundPacket;
import net.minecraft.network.protocol.game.GameProtocols;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundSource;
import org.bukkit.craftbukkit.CraftRegistry;

/** Sends a player Minecraft's own packets, encoded by the game's protocol; the server only frames them. */
final class Packets {
    private static StreamCodec<ByteBuf, Packet<? super ClientGamePacketListener>> codec;

    private static synchronized StreamCodec<ByteBuf, Packet<? super ClientGamePacketListener>> codec() {
        if (codec == null) {
            codec = GameProtocols.CLIENTBOUND_TEMPLATE
                    .bind(RegistryFriendlyByteBuf.decorator((RegistryAccess) CraftRegistry.getMinecraftRegistry()))
                    .codec();
        }
        return codec;
    }

    static void send(PlayerBase player, Packet<? super ClientGamePacketListener> packet) {
        ByteBuf buf = Unpooled.buffer();
        codec().encode(buf, packet);
        Menus.tell(player, "packet " + Menus.hex(buf));
    }

    static net.minecraft.network.chat.Component vanilla(Component text) {
        return PaperAdventure.asVanilla(text == null ? Component.empty() : text);
    }

    static Component legacy(String text) {
        return text == null ? Component.empty() : LegacyComponentSerializer.legacySection().deserialize(text);
    }

    static void actionBar(PlayerBase player, Component text) {
        send(player, new ClientboundSetActionBarTextPacket(vanilla(text)));
    }

    static void sound(PlayerBase player, String key, SoundSource source, double x, double y, double z, float volume,
            float pitch, long seed) {
        Holder<SoundEvent> sound = Holder.direct(SoundEvent.createVariableRangeEvent(ResourceLocation.parse(key)));
        send(player, new ClientboundSoundPacket(sound, source, x, y, z, volume, pitch, seed));
    }
}
