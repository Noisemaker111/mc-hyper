// Writes ../mc-proto/join_1211.blood: what a vanilla 1.21.1 server tells every client as it joins, made
// by Mojang's own classes from Mojang's own data: tags, the command trees and the recipe order.
//   java -cp <mojang-named 1.21.1 jar>:<server libraries>:<unbundled server jar> Join.java <out.blood>
import com.mojang.brigadier.tree.CommandNode;
import com.mojang.brigadier.tree.RootCommandNode;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.commands.CommandSource;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.commands.Commands;
import net.minecraft.core.LayeredRegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.common.ClientboundUpdateTagsPacket;
import net.minecraft.network.protocol.game.ClientboundCommandsPacket;
import net.minecraft.network.protocol.game.ClientboundUpdateRecipesPacket;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.RegistryLayer;
import net.minecraft.server.ReloadableServerResources;
import net.minecraft.server.WorldLoader;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.tags.DamageTypeTags;
import net.minecraft.tags.TagNetworkSerialization;
import net.minecraft.world.level.WorldDataConfiguration;
import net.minecraft.world.phys.Vec2;
import net.minecraft.world.phys.Vec3;

public class Join {
    record Loaded(ReloadableServerResources resources, LayeredRegistryAccess<RegistryLayer> registries) {}

    static String commands(Loaded all, int level) throws Exception {
        Commands commands = all.resources.getCommands();
        RootCommandNode<Object> root = new RootCommandNode<>();
        Map<Object, Object> made = new HashMap<>();
        made.put(commands.getDispatcher().getRoot(), root);
        Method fill = Commands.class.getDeclaredMethod("fillUsableCommands", CommandNode.class, CommandNode.class, CommandSourceStack.class, Map.class);
        fill.setAccessible(true);
        fill.invoke(commands, commands.getDispatcher().getRoot(), root, source(level), made);
        RegistryFriendlyByteBuf buf = new RegistryFriendlyByteBuf(Unpooled.buffer(), all.registries.compositeAccess());
        @SuppressWarnings({"unchecked", "rawtypes"})
        ClientboundCommandsPacket packet = new ClientboundCommandsPacket((RootCommandNode) root);
        ClientboundCommandsPacket.STREAM_CODEC.encode(buf, packet);
        return hex("commands " + level, buf);
    }

    static CommandSourceStack source(int level) {
        return new CommandSourceStack(CommandSource.NULL, Vec3.ZERO, Vec2.ZERO, null, level, "", Component.empty(), null, null);
    }

    static String names(Loaded all, int level) {
        List<String> names = new ArrayList<>();
        for (var node : all.resources.getCommands().getDispatcher().getRoot().getChildren()) if (node.canUse(source(level))) names.add(node.getName());
        return String.join(" ", names);
    }

    static String hex(String name, ByteBuf buf) throws Exception {
        byte[] bytes = ByteBufUtil.getBytes(buf);
        String sha = HexFormat.of().formatHex(MessageDigest.getInstance("SHA-1").digest(bytes)).substring(0, 16);
        System.out.println(name + " " + bytes.length + "b " + sha);
        return HexFormat.of().formatHex(bytes);
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        Bootstrap.validate();
        var packs = new WorldLoader.PackConfig(ServerPacksSource.createVanillaTrustedRepository(), WorldDataConfiguration.DEFAULT, false, true);
        var init = new WorldLoader.InitConfig(packs, Commands.CommandSelection.DEDICATED, 2);
        Loaded all = WorldLoader.<Object, Loaded>load(init,
                context -> new WorldLoader.DataLoadOutput<>(null, context.datapackDimensions()),
                (manager, resources, registries, nothing) -> { manager.close(); return new Loaded(resources, registries); },
                Runnable::run, Runnable::run).get();
        all.resources.updateRegistryTags();

        RegistryFriendlyByteBuf tags = new RegistryFriendlyByteBuf(Unpooled.buffer(), all.registries.compositeAccess());
        ClientboundUpdateTagsPacket.STREAM_CODEC.encode(tags, new ClientboundUpdateTagsPacket(TagNetworkSerialization.serializeTagsToNetwork(all.registries)));
        RegistryFriendlyByteBuf recipes = new RegistryFriendlyByteBuf(Unpooled.buffer(), all.registries.compositeAccess());
        ClientboundUpdateRecipesPacket.STREAM_CODEC.encode(recipes, new ClientboundUpdateRecipesPacket(all.resources.getRecipeManager().getOrderedRecipes()));
        String wire = hex("recipes", recipes);
        StringBuilder parts = new StringBuilder(), named = new StringBuilder();
        for (int i = 0; i * 30000 < wire.length(); i++) {
            String part = wire.substring(i * 30000, Math.min(wire.length(), (i + 1) * 30000));
            parts.append("/// @derived net/minecraft/network/protocol/game/ClientboundUpdateRecipesPacket.STREAM_CODEC\npriv const RECIPE_PACKET_" + i + ": str = \"" + part + "\"\n");
            named.append(i == 0 ? "" : ", ").append("RECIPE_PACKET_" + i + ".clone()");
        }

        var harms = all.registries.compositeAccess().registryOrThrow(Registries.DAMAGE_TYPE);
        List<String> deathKeys = new ArrayList<>();
        long still = 0;
        for (int i = 0; i < harms.size(); i++) {
            var harm = harms.getHolder(i).orElseThrow();
            deathKeys.add(harm.value().msgId());
            if (harm.is(DamageTypeTags.NO_KNOCKBACK)) still |= 1L << i;
        }

        String out = """
                /// GENERATED by ../oracle/Join.java from the 1.21.1 bytecode and data. Do not edit. @generated
                namespace mc_proto

                /// Every tag of every synchronized registry, as the packet holds them.
                ///
                /// @derived net/minecraft/network/protocol/common/ClientboundUpdateTagsPacket.STREAM_CODEC
                const TAGS_HEX_1211: str = "%s"

                /// The command tree of a player without permissions.
                ///
                /// @derived net/minecraft/commands/Commands.sendCommands
                const COMMANDS_HEX_1211: str = "%s"

                /// The command tree of an operator (level 4).
                ///
                /// @derived net/minecraft/commands/Commands.sendCommands
                const OPERATOR_COMMANDS_HEX_1211: str = "%s"

                /// The commands at the root of each tree.
                ///
                /// @derived net/minecraft/commands/Commands.<init>
                const COMMAND_NAMES_1211: str = "%s"
                /// @derived net/minecraft/commands/Commands.<init>
                const OPERATOR_COMMAND_NAMES_1211: str = "%s"

                /// Each damage type's part of its `death.attack.` key, in registry order.
                ///
                /// @derived net/minecraft/world/damagesource/DamageType.msgId
                const DEATH_KEYS_1211: str = "%s"

                /// The damage types, one bit each, that push nobody back and shake no camera.
                ///
                /// @derived net/minecraft/tags/DamageTypeTags.NO_KNOCKBACK
                const NO_KNOCKBACK_1211: u64 = %s

                %s
                /// The body of the recipe packet, in hex.
                ///
                /// @derived net/minecraft/network/protocol/game/ClientboundUpdateRecipesPacket.STREAM_CODEC
                pub fn recipe_packet_hex_1211() -> Vec<str> {
                    [%s]
                }
                """.formatted(hex("tags", tags), commands(all, 0), commands(all, 4), names(all, 0), names(all, 4), String.join(" ", deathKeys), still + "u64", parts, named);
        Files.writeString(Path.of(args[0]), out);
        System.exit(0);
    }
}
