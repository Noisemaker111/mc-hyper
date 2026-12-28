import com.mojang.authlib.GameProfile;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import java.lang.reflect.*;
import java.nio.file.Path;
import java.util.*;
import java.util.jar.JarFile;
import net.minecraft.core.*;
import net.minecraft.core.particles.ParticleTypes;
import net.minecraft.core.registries.*;
import net.minecraft.nbt.*;
import net.minecraft.network.*;
import net.minecraft.network.chat.*;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.*;
import net.minecraft.network.protocol.common.*;
import net.minecraft.network.protocol.common.custom.*;
import net.minecraft.network.protocol.configuration.*;
import net.minecraft.network.protocol.cookie.*;
import net.minecraft.network.protocol.game.*;
import net.minecraft.network.protocol.handshake.*;
import net.minecraft.network.protocol.login.*;
import net.minecraft.network.protocol.login.custom.DiscardedQueryPayload;
import net.minecraft.network.protocol.ping.*;
import net.minecraft.network.protocol.status.*;
import net.minecraft.resources.*;
import net.minecraft.server.level.ClientInformation;
import net.minecraft.server.level.ServerEntity;
import net.minecraft.server.packs.repository.KnownPack;
import net.minecraft.sounds.*;
import net.minecraft.stats.Stats;
import net.minecraft.world.*;
import net.minecraft.world.damagesource.*;
import net.minecraft.world.effect.*;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.player.*;
import net.minecraft.world.inventory.*;
import net.minecraft.world.item.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.entity.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.phys.*;

/** Wire format of every 1.21.1 packet across all five phases (handshake, status, login, configuration, play).
 *  Each packet is encoded and round-trip decoded with vanilla's own ProtocolInfo codec:
 *  - to-client: Q packet/<phase>/to-client/<name>~<id> <params> -> wire=<hex>
 *  - to-server: Q packet/<phase>/to-server/<name>~<id> wire=<hex> -> <decoded fields> */
final class AskPackets {
    static final UUID UUID_A = new UUID(0x0000000000000007L, 0x000000000000000BL);
    static final BlockPos POS = new BlockPos(10, 64, -5);
    static final Map<PacketType<?>, Class<?>> BY_TYPE = new HashMap<>();

    record Case(Packet<?> packet, String args, String decoded) {}

    /** Explicitly named cases for packets our server encodes or decodes, plus clean canonical values. */
    static Case known(String key) {
        return switch (key) {
            // ---- handshake / to-server ----
            case "handshake/to-server/intention" -> new Case(
                new ClientIntentionPacket(767, "localhost", 25565, ClientIntent.LOGIN),
                "", "protocol=767 host=localhost port=25565 intent=login");

            // ---- status ----
            case "status/to-server/status_request" -> new Case(ServerboundStatusRequestPacket.INSTANCE, "", "ok=true");
            case "status/to-server/ping_request" -> new Case(new ServerboundPingRequestPacket(42L), "", "time=42");
            case "status/to-client/pong_response" -> new Case(new ClientboundPongResponsePacket(42L), "time=42", "");

            // ---- login ----
            case "login/to-server/hello" -> new Case(new ServerboundHelloPacket("hero", UUID_A), "", "name=hero uuid=" + UUID_A);
            case "login/to-server/key" -> {
                var fb = new FriendlyByteBuf(Unpooled.buffer());
                fb.writeByteArray(new byte[] { 1, 2, 3, 4 });
                fb.writeByteArray(new byte[] { 5, 6, 7, 8 });
                var p = ServerboundKeyPacket.STREAM_CODEC.decode(fb);
                fb.release();
                yield new Case(p, "", "ok=true");
            }
            case "login/to-server/login_acknowledged" -> new Case(ServerboundLoginAcknowledgedPacket.INSTANCE, "", "ok=true");
            case "login/to-client/login_disconnect" -> new Case(new ClientboundLoginDisconnectPacket(Component.literal("bye")), "text=bye", "");
            case "login/to-client/game_profile" -> new Case(new ClientboundGameProfilePacket(new GameProfile(UUID_A, "hero"), false), "name=hero uuid=" + UUID_A, "");
            case "login/to-client/login_compression" -> new Case(new ClientboundLoginCompressionPacket(256), "threshold=256", "");
            case "login/to-client/custom_query" -> new Case(new ClientboundCustomQueryPacket(1, new DiscardedQueryPayload(ResourceLocation.withDefaultNamespace("test"))), "case=default", "");

            // ---- configuration ----
            case "configuration/to-server/client_information" -> new Case(
                new ServerboundClientInformationPacket(new ClientInformation("en_us", 10, ChatVisiblity.FULL, true, 127, HumanoidArm.RIGHT, false, true)),
                "", "locale=en_us view=10");
            case "configuration/to-server/custom_payload" -> new Case(
                new ServerboundCustomPayloadPacket(new BrandPayload("vanilla")),
                "", "channel=minecraft:brand");
            case "configuration/to-server/finish_configuration" -> new Case(ServerboundFinishConfigurationPacket.INSTANCE, "", "ok=true");
            case "configuration/to-server/keep_alive" -> new Case(new ServerboundKeepAlivePacket(99L), "", "id=99");
            case "configuration/to-server/pong" -> new Case(new ServerboundPongPacket(7), "", "id=7");
            case "configuration/to-server/resource_pack" -> new Case(
                new ServerboundResourcePackPacket(UUID_A, ServerboundResourcePackPacket.Action.SUCCESSFULLY_LOADED),
                "", "uuid=" + UUID_A + " action=0");
            case "configuration/to-server/select_known_packs" -> new Case(
                new ServerboundSelectKnownPacks(List.of(new KnownPack("minecraft", "core", "1.21.1"))),
                "", "core=true");
            case "configuration/to-client/custom_payload" -> new Case(
                new ClientboundCustomPayloadPacket(new BrandPayload("mc-hyper")),
                "channel=brand value=mc-hyper", "");
            case "configuration/to-client/disconnect" -> new Case(
                new ClientboundDisconnectPacket(Component.literal("bye")),
                "text=bye", "");
            case "configuration/to-client/finish_configuration" -> new Case(ClientboundFinishConfigurationPacket.INSTANCE, "empty=true", "");
            case "configuration/to-client/keep_alive" -> new Case(new ClientboundKeepAlivePacket(99L), "id=99", "");
            case "configuration/to-client/ping" -> new Case(new ClientboundPingPacket(7), "id=7", "");
            case "configuration/to-client/select_known_packs" -> new Case(
                new ClientboundSelectKnownPacks(List.of(new KnownPack("minecraft", "core", "1.21.1"))),
                "core=true", "");

            // ---- play / to-client ----
            case "play/to-client/bundle_delimiter" -> {
                var b = Unpooled.wrappedBuffer(new byte[] { 0 });
                var p = GameProtocols.CLIENTBOUND_TEMPLATE.bind(RegistryFriendlyByteBuf.decorator(Vanilla.registries)).codec().decode(b);
                b.release();
                yield new Case(p, "empty=true", "");
            }
            case "play/to-client/award_stats" -> {
                var m = new it.unimi.dsi.fastutil.objects.Object2IntOpenHashMap<net.minecraft.stats.Stat<?>>();
                m.put(Stats.CUSTOM.get(Stats.JUMP), 5);
                yield new Case(new ClientboundAwardStatsPacket(m), "case=default", "");
            }
            case "play/to-client/disguised_chat" -> new Case(
                new ClientboundDisguisedChatPacket(Component.literal("hi"), ChatType.bind(ChatType.CHAT, Vanilla.registries, Component.literal("hero"))),
                "kind=chat sender=hero text=hi", "");
            case "play/to-client/explode" -> new Case(
                new ClientboundExplodePacket(10.5, 64.0, -5.25, 4.0f, List.of(POS), new Vec3(0.5, 0.25, -0.5), Explosion.BlockInteraction.DESTROY, ParticleTypes.EXPLOSION, ParticleTypes.EXPLOSION_EMITTER, SoundEvents.GENERIC_EXPLODE),
                "case=default", "");
            case "play/to-client/level_chunk_with_light" -> new Case(
                new ClientboundLevelChunkWithLightPacket(Scene.level.getChunk(0, 0), Scene.level.getLightEngine(), null, null),
                "case=default", "");
            case "play/to-client/level_particles" -> new Case(
                new ClientboundLevelParticlesPacket(ParticleTypes.FLAME, false, 10.5, 64.0, -5.25, 0.1f, 0.2f, 0.3f, 0.5f, 4),
                "case=default", "");
            case "play/to-client/light_update" -> new Case(
                new ClientboundLightUpdatePacket(new ChunkPos(0, 0), Scene.level.getLightEngine(), null, null),
                "case=default", "");
            case "play/to-client/login" -> {
                var dim = Vanilla.registries.registryOrThrow(Registries.DIMENSION_TYPE).getHolderOrThrow(BuiltinDimensionTypes.OVERWORLD);
                var info = new CommonPlayerSpawnInfo(dim, Level.OVERWORLD, 0L, GameType.SURVIVAL, null, false, true, Optional.empty(), 0);
                yield new Case(new ClientboundLoginPacket(42, false, Set.of(Level.OVERWORLD), 20, 10, 10, false, true, false, info, false), "case=default", "");
            }
            case "play/to-client/player_chat" -> new Case(
                new ClientboundPlayerChatPacket(UUID_A, 0, null, new SignedMessageBody.Packed("hi", java.time.Instant.ofEpochMilli(1000L), 7L, LastSeenMessages.Packed.EMPTY), null, FilterMask.PASS_THROUGH, ChatType.bind(ChatType.CHAT, Vanilla.registries, Component.literal("hero"))),
                "case=default", "");
            case "play/to-client/player_info_update" -> {
                var p = (net.minecraft.server.level.ServerPlayer) AskMobs.make(EntityType.PLAYER, 1L, 0, 0);
                var pkt = new ClientboundPlayerInfoUpdatePacket(EnumSet.of(ClientboundPlayerInfoUpdatePacket.Action.ADD_PLAYER, ClientboundPlayerInfoUpdatePacket.Action.UPDATE_GAME_MODE, ClientboundPlayerInfoUpdatePacket.Action.UPDATE_LISTED, ClientboundPlayerInfoUpdatePacket.Action.UPDATE_LATENCY), List.of(p));
                AskMobs.clean();
                yield new Case(pkt, "name=hero uuid=" + p.getUUID() + " mode=0 ping=0", "");
            }
            case "play/to-client/respawn" -> {
                var dim = Vanilla.registries.registryOrThrow(Registries.DIMENSION_TYPE).getHolderOrThrow(BuiltinDimensionTypes.OVERWORLD);
                var info = new CommonPlayerSpawnInfo(dim, Level.OVERWORLD, 0L, GameType.SURVIVAL, null, false, true, Optional.empty(), 0);
                yield new Case(new ClientboundRespawnPacket(info, (byte) 0), "case=default", "");
            }
            case "play/to-client/section_blocks_update" -> new Case(
                new ClientboundSectionBlocksUpdatePacket(SectionPos.of(0, 4, 0), it.unimi.dsi.fastutil.shorts.ShortSets.singleton((short) 0), Scene.level.getChunk(0, 0).getSection(Scene.level.getSectionIndex(64))),
                "case=default", "");
            case "play/to-client/set_equipment" -> new Case(
                new ClientboundSetEquipmentPacket(42, List.of(com.mojang.datafixers.util.Pair.of(EquipmentSlot.MAINHAND, new ItemStack(Items.DIAMOND_SWORD)))),
                "case=default", "");
            case "play/to-client/update_mob_effect" -> new Case(
                new ClientboundUpdateMobEffectPacket(42, new MobEffectInstance(MobEffects.MOVEMENT_SPEED, 200, 1), false),
                "id=42 effect=0 amp=1 dur=200 flags=6", "");
            case "play/to-client/add_entity" -> new Case(
                new ClientboundAddEntityPacket(42, UUID_A, 10.5, 64.0, -5.25, 45.0f, 90.0f, EntityType.ZOMBIE, 0, new Vec3(0.1, 0.2, -0.1), 90.0),
                "id=42 uuid=" + UUID_A + " kind=zombie x=10.5 y=64 z=-5.25 pitch=45 yaw=90 head=90 data=0 vx=0.1 vy=0.2 vz=-0.1", "");
            case "play/to-client/add_experience_orb" -> {
                var orb = new ExperienceOrb(Scene.level, 10.5, 64.0, -5.25, 7);
                orb.setId(42);
                var se = new ServerEntity(Scene.level, orb, 1, false, p -> {});
                yield new Case(new ClientboundAddExperienceOrbPacket(orb, se), "id=42 x=10.5 y=64 z=-5.25 value=7", "");
            }
            case "play/to-client/block_changed_ack" -> new Case(new ClientboundBlockChangedAckPacket(17), "seq=17", "");
            case "play/to-client/block_destruction" -> new Case(new ClientboundBlockDestructionPacket(42, POS, 5), "id=42 pos=10,64,-5 stage=5", "");
            case "play/to-client/block_entity_data" -> {
                var tag = new CompoundTag(); tag.putInt("OutputSignal", 7);
                var c = ClientboundBlockEntityDataPacket.class.getDeclaredConstructors()[0];
                c.setAccessible(true);
                try { yield new Case((Packet<?>) c.newInstance(POS, BlockEntityType.COMPARATOR, tag), "pos=10,64,-5 type=comparator signal=7", ""); }
                catch (Exception e) { throw new RuntimeException(e); }
            }
            case "play/to-client/block_event" -> new Case(new ClientboundBlockEventPacket(POS, Blocks.NOTE_BLOCK, 0, 5), "pos=10,64,-5 block=note_block b0=0 b1=5", "");
            case "play/to-client/block_update" -> new Case(new ClientboundBlockUpdatePacket(POS, Blocks.STONE.defaultBlockState()), "pos=10,64,-5 state=" + Block.getId(Blocks.STONE.defaultBlockState()), "");
            case "play/to-client/boss_event" -> new Case(ClientboundBossEventPacket.createRemovePacket(UUID_A), "op=remove uuid=" + UUID_A, "");
            case "play/to-client/change_difficulty" -> new Case(new ClientboundChangeDifficultyPacket(Difficulty.HARD, false), "difficulty=3 locked=false", "");
            case "play/to-client/chunk_batch_finished" -> new Case(new ClientboundChunkBatchFinishedPacket(9), "size=9", "");
            case "play/to-client/chunk_batch_start" -> new Case(ClientboundChunkBatchStartPacket.INSTANCE, "empty=true", "");
            case "play/to-client/clear_titles" -> new Case(new ClientboundClearTitlesPacket(true), "reset=true", "");
            case "play/to-client/container_close" -> new Case(new ClientboundContainerClosePacket(3), "window=3", "");
            case "play/to-client/container_set_data" -> new Case(new ClientboundContainerSetDataPacket(3, 1, 200), "window=3 prop=1 value=200", "");
            case "play/to-client/container_set_slot" -> new Case(new ClientboundContainerSetSlotPacket(0, 5, 36, new ItemStack(Items.APPLE, 3)), "window=0 state=5 slot=36 item=apple count=3", "");
            case "play/to-client/custom_payload" -> new Case(new ClientboundCustomPayloadPacket(new BrandPayload("mc-hyper")), "channel=brand value=mc-hyper", "");
            case "play/to-client/damage_event" -> new Case(
                new ClientboundDamageEventPacket(42, Vanilla.registries.registryOrThrow(Registries.DAMAGE_TYPE).getHolderOrThrow(DamageTypes.GENERIC), 0, 0, Optional.empty()),
                "id=42 type=generic cause=0 direct=0", "");
            case "play/to-client/disconnect" -> new Case(new ClientboundDisconnectPacket(Component.literal("bye")), "text=bye", "");
            case "play/to-client/entity_event" -> {
                var z = new net.minecraft.world.entity.monster.Zombie(Scene.level); z.setId(42);
                yield new Case(new ClientboundEntityEventPacket(z, (byte) 3), "id=42 status=3", "");
            }
            case "play/to-client/forget_level_chunk" -> new Case(new ClientboundForgetLevelChunkPacket(new ChunkPos(3, -4)), "cx=3 cz=-4", "");
            case "play/to-client/game_event" -> new Case(new ClientboundGameEventPacket(ClientboundGameEventPacket.CHANGE_GAME_MODE, 1.0f), "event=3 value=1", "");
            case "play/to-client/hurt_animation" -> new Case(new ClientboundHurtAnimationPacket(42, 90.0f), "id=42 yaw=90", "");
            case "play/to-client/keep_alive" -> new Case(new ClientboundKeepAlivePacket(12345L), "id=12345", "");
            case "play/to-client/move_entity_pos" -> new Case(new ClientboundMoveEntityPacket.Pos(42, (short) 100, (short) -50, (short) 25, true), "id=42 dx=100 dy=-50 dz=25 ground=true", "");
            case "play/to-client/move_entity_pos_rot" -> new Case(new ClientboundMoveEntityPacket.PosRot(42, (short) 100, (short) -50, (short) 25, (byte) 64, (byte) 32, true), "id=42 dx=100 dy=-50 dz=25 yaw=64 pitch=32 ground=true", "");
            case "play/to-client/move_entity_rot" -> new Case(new ClientboundMoveEntityPacket.Rot(42, (byte) 64, (byte) 32, true), "id=42 yaw=64 pitch=32 ground=true", "");
            case "play/to-client/open_book" -> new Case(new ClientboundOpenBookPacket(InteractionHand.MAIN_HAND), "hand=0", "");
            case "play/to-client/open_screen" -> new Case(new ClientboundOpenScreenPacket(3, MenuType.GENERIC_9x3, Component.literal("Chest")), "window=3 type=2 title=Chest", "");
            case "play/to-client/open_sign_editor" -> new Case(new ClientboundOpenSignEditorPacket(POS, true), "pos=10,64,-5 front=true", "");
            case "play/to-client/place_ghost_recipe" -> new Case(new ClientboundPlaceGhostRecipePacket(1, new net.minecraft.world.item.crafting.RecipeHolder<>(ResourceLocation.withDefaultNamespace("stick"), null)), "window=1 recipe=minecraft:stick", "");
            case "play/to-client/player_abilities" -> {
                var a = new Abilities(); a.invulnerable = true; a.flying = true; a.mayfly = true; a.instabuild = true; a.setFlyingSpeed(0.05f); a.setWalkingSpeed(0.1f);
                yield new Case(new ClientboundPlayerAbilitiesPacket(a), "flags=15 fly=0.05 fov=0.1", "");
            }
            case "play/to-client/player_combat_end" -> new Case(new ClientboundPlayerCombatEndPacket(40), "duration=40", "");
            case "play/to-client/player_combat_enter" -> new Case(ClientboundPlayerCombatEnterPacket.INSTANCE, "empty=true", "");
            case "play/to-client/player_combat_kill" -> new Case(new ClientboundPlayerCombatKillPacket(42, Component.literal("slain")), "id=42 text=slain", "");
            case "play/to-client/player_info_remove" -> new Case(new ClientboundPlayerInfoRemovePacket(List.of(UUID_A)), "uuid=" + UUID_A, "");
            case "play/to-client/player_position" -> new Case(new ClientboundPlayerPositionPacket(10.5, 64.0, -5.25, 90.0f, 45.0f, Set.of(), 7), "x=10.5 y=64 z=-5.25 yaw=90 pitch=45 flags=0 tid=7", "");
            case "play/to-client/remove_entities" -> new Case(new ClientboundRemoveEntitiesPacket(42, 43), "ids=42,43", "");
            case "play/to-client/remove_mob_effect" -> new Case(new ClientboundRemoveMobEffectPacket(42, MobEffects.MOVEMENT_SPEED), "id=42 effect=0", "");
            case "play/to-client/rotate_head" -> {
                var z = new net.minecraft.world.entity.monster.Zombie(Scene.level); z.setId(42);
                yield new Case(new ClientboundRotateHeadPacket(z, (byte) 64), "id=42 yaw=64", "");
            }
            case "play/to-client/server_data" -> new Case(new ClientboundServerDataPacket(Component.literal("Hello"), Optional.empty()), "motd=Hello", "");
            case "play/to-client/set_action_bar_text" -> new Case(new ClientboundSetActionBarTextPacket(Component.literal("bar")), "text=bar", "");
            case "play/to-client/set_carried_item" -> new Case(new ClientboundSetCarriedItemPacket(4), "slot=4", "");
            case "play/to-client/set_chunk_cache_center" -> new Case(new ClientboundSetChunkCacheCenterPacket(3, -4), "cx=3 cz=-4", "");
            case "play/to-client/set_default_spawn_position" -> new Case(new ClientboundSetDefaultSpawnPositionPacket(POS, 90.0f), "pos=10,64,-5 angle=90", "");
            case "play/to-client/set_entity_motion" -> new Case(new ClientboundSetEntityMotionPacket(42, new Vec3(0.5, -0.25, 0.125)), "id=42 vx=0.5 vy=-0.25 vz=0.125", "");
            case "play/to-client/set_experience" -> new Case(new ClientboundSetExperiencePacket(0.5f, 120, 7), "bar=0.5 total=120 level=7", "");
            case "play/to-client/set_health" -> new Case(new ClientboundSetHealthPacket(12.5f, 14, 3.25f), "health=12.5 food=14 sat=3.25", "");
            case "play/to-client/set_subtitle_text" -> new Case(new ClientboundSetSubtitleTextPacket(Component.literal("sub")), "text=sub", "");
            case "play/to-client/set_time" -> new Case(new ClientboundSetTimePacket(1000L, 6000L, true), "age=1000 time=6000", "");
            case "play/to-client/set_title_text" -> new Case(new ClientboundSetTitleTextPacket(Component.literal("top")), "text=top", "");
            case "play/to-client/set_titles_animation" -> new Case(new ClientboundSetTitlesAnimationPacket(10, 70, 20), "in=10 stay=70 out=20", "");
            case "play/to-client/sound" -> new Case(
                new ClientboundSoundPacket(BuiltInRegistries.SOUND_EVENT.wrapAsHolder(SoundEvents.ANVIL_LAND), SoundSource.BLOCKS, 10.5, 64.0, -5.25, 1.0f, 0.8f, 7L),
                "sound=" + BuiltInRegistries.SOUND_EVENT.getId(SoundEvents.ANVIL_LAND) + " source=4 x=10.5 y=64 z=-5.25 vol=1 pitch=0.8 seed=7", "");
            case "play/to-client/system_chat" -> new Case(new ClientboundSystemChatPacket(Component.literal("hi"), false), "text=hi overlay=false", "");
            case "play/to-client/teleport_entity" -> {
                var z = new net.minecraft.world.entity.monster.Zombie(Scene.level); z.setId(42); z.setPos(10.5, 64.0, -5.25); z.setYRot(90.0f); z.setXRot(45.0f); z.setOnGround(true);
                yield new Case(new ClientboundTeleportEntityPacket(z), "id=42 x=10.5 y=64 z=-5.25 yaw=90 pitch=45 ground=true", "");
            }
            case "play/to-client/ticking_state" -> new Case(new ClientboundTickingStatePacket(20.0f, true), "rate=20 frozen=true", "");
            case "play/to-client/ticking_step" -> new Case(new ClientboundTickingStepPacket(15), "steps=15", "");

            // ---- play / to-server ----
            case "play/to-server/accept_teleportation" -> new Case(new ServerboundAcceptTeleportationPacket(7), "", "id=7");
            case "play/to-server/chat_command" -> new Case(new ServerboundChatCommandPacket("say hi"), "", "cmd=say%20hi");
            case "play/to-server/chat_command_signed" -> new Case(
                new ServerboundChatCommandSignedPacket("say hi", java.time.Instant.ofEpochMilli(1000L), 7L, net.minecraft.commands.arguments.ArgumentSignatures.EMPTY, new LastSeenMessages.Update(0, new BitSet(20))),
                "", "cmd=say%20hi");
            case "play/to-server/chat" -> new Case(
                new ServerboundChatPacket("hello", java.time.Instant.ofEpochMilli(1000L), 7L, null, new LastSeenMessages.Update(0, new BitSet(20))),
                "", "msg=hello");
            case "play/to-server/chat_session_update" -> {
                try {
                    // Deterministic 2048-bit RSA public key (fixed modulus/exponent) so two runs produce identical bytes.
                    var spec = new java.security.spec.RSAPublicKeySpec(java.math.BigInteger.ONE.shiftLeft(512).add(java.math.BigInteger.valueOf(17)), java.math.BigInteger.valueOf(65537));
                    var pub = java.security.KeyFactory.getInstance("RSA").generatePublic(spec);
                    var data = new RemoteChatSession.Data(UUID_A, new ProfilePublicKey.Data(java.time.Instant.ofEpochMilli(2000L), pub, new byte[] { 1, 2, 3, 4 }));
                    yield new Case(new ServerboundChatSessionUpdatePacket(data), "", "ok=true");
                } catch (Exception e) { throw new RuntimeException(e); }
            }
            case "play/to-server/chunk_batch_received" -> new Case(new ServerboundChunkBatchReceivedPacket(4.0f), "", "chunks=4");
            case "play/to-server/client_command" -> new Case(new ServerboundClientCommandPacket(ServerboundClientCommandPacket.Action.PERFORM_RESPAWN), "", "action=0");
            case "play/to-server/client_information" -> new Case(
                new ServerboundClientInformationPacket(new ClientInformation("en_us", 10, ChatVisiblity.FULL, true, 127, HumanoidArm.RIGHT, false, true)),
                "", "locale=en_us view=10");
            case "play/to-server/container_button_click" -> new Case(new ServerboundContainerButtonClickPacket(3, 1), "", "window=3 button=1");
            case "play/to-server/container_click" -> new Case(
                new ServerboundContainerClickPacket(0, 5, 36, 0, ClickType.PICKUP, ItemStack.EMPTY, new it.unimi.dsi.fastutil.ints.Int2ObjectOpenHashMap<>()),
                "", "window=0 state=5 slot=36 button=0 mode=0");
            case "play/to-server/container_close" -> new Case(new ServerboundContainerClosePacket(3), "", "window=3");
            case "play/to-server/edit_book" -> new Case(new ServerboundEditBookPacket(0, List.of("page one", "page two"), Optional.of("MyBook")), "", "slot=0 pages=2 title=MyBook");
            case "play/to-server/interact" -> {
                var z = new net.minecraft.world.entity.monster.Zombie(Scene.level); z.setId(42);
                yield new Case(ServerboundInteractPacket.createAttackPacket(z, false), "", "entity=42 kind=attack sneak=false");
            }
            case "play/to-server/keep_alive" -> new Case(new ServerboundKeepAlivePacket(12345L), "", "id=12345");
            case "play/to-server/move_player_pos" -> new Case(new ServerboundMovePlayerPacket.Pos(10.5, 64.0, -5.25, true), "", "x=10.5 y=64 z=-5.25 ground=true");
            case "play/to-server/move_player_pos_rot" -> new Case(new ServerboundMovePlayerPacket.PosRot(10.5, 64.0, -5.25, 90.0f, 45.0f, true), "", "x=10.5 y=64 z=-5.25 yaw=90 pitch=45 ground=true");
            case "play/to-server/move_player_rot" -> new Case(new ServerboundMovePlayerPacket.Rot(90.0f, 45.0f, false), "", "yaw=90 pitch=45 ground=false");
            case "play/to-server/move_player_status_only" -> new Case(new ServerboundMovePlayerPacket.StatusOnly(true), "", "ground=true");
            case "play/to-server/paddle_boat" -> new Case(new ServerboundPaddleBoatPacket(true, false), "", "left=true right=false");
            case "play/to-server/place_recipe" -> new Case(
                new ServerboundPlaceRecipePacket(1, new net.minecraft.world.item.crafting.RecipeHolder<>(ResourceLocation.withDefaultNamespace("stick"), null), false),
                "", "window=1 recipe=minecraft:stick all=false");
            case "play/to-server/player_abilities" -> {
                var a = new Abilities(); a.flying = true;
                yield new Case(new ServerboundPlayerAbilitiesPacket(a), "", "flying=true");
            }
            case "play/to-server/player_action" -> new Case(new ServerboundPlayerActionPacket(ServerboundPlayerActionPacket.Action.START_DESTROY_BLOCK, POS, Direction.UP, 7), "", "action=0 pos=10,64,-5 face=1 seq=7");
            case "play/to-server/player_command" -> {
                var z = new net.minecraft.world.entity.monster.Zombie(Scene.level); z.setId(42);
                yield new Case(new ServerboundPlayerCommandPacket(z, ServerboundPlayerCommandPacket.Action.PRESS_SHIFT_KEY, 0), "", "id=42 action=0 data=0");
            }
            case "play/to-server/player_input" -> new Case(new ServerboundPlayerInputPacket(0.5f, 1.0f, true, false), "", "xxa=0.5 zza=1 jump=true shift=false");
            case "play/to-server/recipe_book_change_settings" -> new Case(new ServerboundRecipeBookChangeSettingsPacket(RecipeBookType.CRAFTING, true, false), "", "type=0 open=true filter=false");
            case "play/to-server/rename_item" -> new Case(new ServerboundRenameItemPacket("Blade"), "", "name=Blade");
            case "play/to-server/select_trade" -> new Case(new ServerboundSelectTradePacket(2), "", "item=2");
            case "play/to-server/set_carried_item" -> new Case(new ServerboundSetCarriedItemPacket(4), "", "slot=4");
            case "play/to-server/set_creative_mode_slot" -> new Case(new ServerboundSetCreativeModeSlotPacket(36, new ItemStack(Items.APPLE, 3)), "", "slot=36 item=apple count=3");
            case "play/to-server/sign_update" -> new Case(new ServerboundSignUpdatePacket(POS, true, "one", "two", "three", "four"), "", "pos=10,64,-5 front=true lines=one|two|three|four");
            case "play/to-server/swing" -> new Case(new ServerboundSwingPacket(InteractionHand.MAIN_HAND), "", "hand=0");
            case "play/to-server/use_item" -> new Case(new ServerboundUseItemPacket(InteractionHand.MAIN_HAND, 5, 90.0f, 45.0f), "", "hand=0 seq=5 yaw=90 pitch=45");
            case "play/to-server/use_item_on" -> new Case(
                new ServerboundUseItemOnPacket(InteractionHand.MAIN_HAND, new BlockHitResult(new Vec3(10.5, 65.0, -4.5), Direction.UP, POS, false), 5),
                "", "hand=0 pos=10,64,-5 face=1 seq=5");
            default -> null;
        };
    }

    /** Discover every Packet class in server-named.jar and map its PacketType to its Class. */
    static void indexClasses() throws Exception {
        String cp = System.getProperty("java.class.path");
        String serverJar = null;
        for (String p : cp.split(java.io.File.pathSeparator)) if (p.endsWith("server-named.jar")) { serverJar = p; break; }
        if (serverJar == null) return;
        try (var jar = new JarFile(serverJar)) {
            for (var e = jar.entries(); e.hasMoreElements(); ) {
                String name = e.nextElement().getName();
                if (!name.startsWith("net/minecraft/network/protocol/") || !name.endsWith(".class")) continue;
                String cn = name.substring(0, name.length() - 6).replace('/', '.');
                Class<?> c;
                try { c = Class.forName(cn, false, AskPackets.class.getClassLoader()); } catch (Throwable t) { continue; }
                if (!Packet.class.isAssignableFrom(c) || c.isInterface() || Modifier.isAbstract(c.getModifiers())) continue;
                // Find the PacketType returned by type() by checking static fields or instantiating via Unsafe.
                try {
                    var unsafeF = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
                    unsafeF.setAccessible(true);
                    var unsafe = (sun.misc.Unsafe) unsafeF.get(null);
                    Packet<?> stub = (Packet<?>) unsafe.allocateInstance(c);
                    PacketType<?> pt = stub.type();
                    if (pt != null) BY_TYPE.putIfAbsent(pt, c);
                } catch (Throwable ignored) {}
            }
        }
    }

    /** Construct a default argument of type t for generic reflection fallback. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    static Object argFor(Type gt, Class<?> t, int depth) throws Exception {
        if (t == int.class || t == Integer.class) return 1;
        if (t == long.class || t == Long.class) return 1L;
        if (t == short.class || t == Short.class) return (short) 1;
        if (t == byte.class || t == Byte.class) return (byte) 1;
        if (t == float.class || t == Float.class) return 1.0f;
        if (t == double.class || t == Double.class) return 1.0;
        if (t == boolean.class || t == Boolean.class) return false;
        if (t == String.class) return "a";
        if (t == UUID.class) return UUID_A;
        if (t == ResourceLocation.class) return ResourceLocation.withDefaultNamespace("stone");
        if (t == Component.class) return Component.literal("a");
        if (t == BlockPos.class) return POS;
        if (t == ChunkPos.class) return new ChunkPos(0, 0);
        if (t == SectionPos.class) return SectionPos.of(0, 0, 0);
        if (t == Vec3.class) return Vec3.ZERO;
        if (t == CompoundTag.class) return new CompoundTag();
        if (t == ItemStack.class) return ItemStack.EMPTY;
        if (t == BlockState.class) return Blocks.STONE.defaultBlockState();
        if (t == Block.class) return Blocks.STONE;
        if (t == Item.class) return Items.STONE;
        if (t == EntityType.class) return EntityType.ZOMBIE;
        if (t == Optional.class) return Optional.empty();
        if (t == List.class || t == Collection.class) return List.of();
        if (t == Set.class) return Set.of();
        if (t == Map.class) return Map.of();
        if (t == BitSet.class) return new BitSet();
        if (t == byte[].class) return new byte[0];
        if (t == int[].class) return new int[0];
        if (t == long[].class) return new long[0];
        if (t == String[].class) return new String[] { "a", "b", "c", "d" };
        if (t == GameProfile.class) return new GameProfile(UUID_A, "hero");
        if (t == Abilities.class) return new Abilities();
        if (t == ResourceKey.class) return Level.OVERWORLD;
        if (t == Holder.class) return BuiltInRegistries.SOUND_EVENT.wrapAsHolder(SoundEvents.ANVIL_LAND);
        if (t == CustomPacketPayload.class) return new BrandPayload("a");
        if (t == Entity.class || t == LivingEntity.class) { var z = new net.minecraft.world.entity.monster.Zombie(Scene.level); z.setId(42); z.setPos(0, 0, 0); z.setYRot(0); z.setXRot(0); return z; }
        if (t == BlockHitResult.class) return new BlockHitResult(Vec3.ZERO, Direction.UP, POS, false);
        if (t.isEnum()) return t.getEnumConstants()[0];
        if (depth > 2) return null;
        // Try smallest public/declared constructor
        var ctors = Arrays.stream(t.getDeclaredConstructors()).sorted(Comparator.comparingInt(Constructor::getParameterCount)).toList();
        for (var c : ctors) {
            if (c.getParameterCount() > 0 && ByteBuf.class.isAssignableFrom(c.getParameterTypes()[0])) continue;
            try {
                c.setAccessible(true);
                var pt = c.getParameterTypes(); var gpt = c.getGenericParameterTypes();
                Object[] args = new Object[pt.length];
                for (int i = 0; i < pt.length; i++) args[i] = argFor(gpt[i], pt[i], depth + 1);
                return c.newInstance(args);
            } catch (Throwable ignored) {}
        }
        return null;
    }

    /** Try to construct a packet instance via reflection when not in known(). */
    static Packet<?> buildGeneric(Class<?> c) {
        // Singleton INSTANCE field?
        try {
            Field f = c.getDeclaredField("INSTANCE");
            f.setAccessible(true);
            if (Modifier.isStatic(f.getModifiers()) && Packet.class.isAssignableFrom(f.getType())) return (Packet<?>) f.get(null);
        } catch (Throwable ignored) {}
        var ctors = Arrays.stream(c.getDeclaredConstructors()).sorted(Comparator.comparingInt(Constructor::getParameterCount)).toList();
        for (var ctor : ctors) {
            if (ctor.getParameterCount() > 0 && ByteBuf.class.isAssignableFrom(ctor.getParameterTypes()[0])) continue;
            try {
                ctor.setAccessible(true);
                var pt = ctor.getParameterTypes(); var gpt = ctor.getGenericParameterTypes();
                Object[] args = new Object[pt.length];
                for (int i = 0; i < pt.length; i++) args[i] = argFor(gpt[i], pt[i], 0);
                return (Packet<?>) ctor.newInstance(args);
            } catch (Throwable ignored) {}
        }
        return null;
    }

    @SuppressWarnings("unchecked")
    static <T extends PacketListener> void askProtocol(String phase, ProtocolInfo.Unbound<T, ?> unbound, ProtocolInfo<T> bound, int[] counts) {
        StreamCodec<ByteBuf, Packet<? super T>> codec = bound.codec();
        unbound.listPackets((type, id) -> {
            String flow = type.flow() == PacketFlow.CLIENTBOUND ? "to-client" : "to-server";
            String name = type.id().getPath();
            String key = phase + "/" + flow + "/" + name;
            String thing = "packet/" + key + "~" + id;
            counts[0]++;
            Case cs = known(key);
            Packet<?> pkt = cs != null ? cs.packet() : null;
            String args = cs != null ? cs.args() : "case=default";
            String decoded = cs != null ? cs.decoded() : "ok=true";
            if (pkt == null) {
                Class<?> c = BY_TYPE.get(type);
                if (c != null) pkt = buildGeneric(c);
            }
            if (pkt == null) {
                System.out.println("skip (no instance): " + key + " " + id);
                counts[2]++;
                return;
            }
            try {
                ByteBuf buf = Unpooled.buffer();
                codec.encode(buf, (Packet<? super T>) pkt);
                String hex = ByteBufUtil.hexDump(buf);
                Packet<? super T> back = codec.decode(buf);
                int left = buf.readableBytes();
                buf.release();
                if (back == null || left != 0) {
                    System.out.println("skip (round-trip left=" + left + "): " + key + " " + id);
                    counts[2]++;
                    return;
                }
                if (type.flow() == PacketFlow.CLIENTBOUND) {
                    Scene.question(thing, args, "wire=" + hex);
                } else {
                    Scene.question(thing, "wire=" + hex, decoded);
                }
                counts[1]++;
            } catch (Throwable t) {
                Throwable root = t; while (root.getCause() != null) root = root.getCause();
                System.out.println("skip (encode/decode " + root.getClass().getSimpleName() + ": " + root.getMessage() + "): " + key + " " + id);
                counts[2]++;
            }
        });
    }

    public static void main(String[] args) throws Exception {
        try {
            Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
            AskMobs.level = Scene.level;
            new Scene().lay();
            indexClasses();
            Scene.open("packets", args[0]);
            int[] counts = { 0, 0, 0 }; // total, asked, skipped
            askProtocol("handshake", HandshakeProtocols.SERVERBOUND_TEMPLATE, HandshakeProtocols.SERVERBOUND, counts);
            askProtocol("status", StatusProtocols.SERVERBOUND_TEMPLATE, StatusProtocols.SERVERBOUND, counts);
            askProtocol("status", StatusProtocols.CLIENTBOUND_TEMPLATE, StatusProtocols.CLIENTBOUND, counts);
            askProtocol("login", LoginProtocols.SERVERBOUND_TEMPLATE, LoginProtocols.SERVERBOUND, counts);
            askProtocol("login", LoginProtocols.CLIENTBOUND_TEMPLATE, LoginProtocols.CLIENTBOUND, counts);
            askProtocol("configuration", ConfigurationProtocols.SERVERBOUND_TEMPLATE, ConfigurationProtocols.SERVERBOUND, counts);
            askProtocol("configuration", ConfigurationProtocols.CLIENTBOUND_TEMPLATE, ConfigurationProtocols.CLIENTBOUND, counts);
            askProtocol("play", GameProtocols.SERVERBOUND_TEMPLATE, GameProtocols.SERVERBOUND_TEMPLATE.bind(RegistryFriendlyByteBuf.decorator(Vanilla.registries)), counts);
            askProtocol("play", GameProtocols.CLIENTBOUND_TEMPLATE, GameProtocols.CLIENTBOUND_TEMPLATE.bind(RegistryFriendlyByteBuf.decorator(Vanilla.registries)), counts);
            System.out.println("packets: " + counts[1] + " asked of " + counts[0] + " (" + counts[2] + " skipped)");
            Scene.close("packets");
        } catch (Throwable t) {
            t.printStackTrace();
            Runtime.getRuntime().halt(1);
        }
        Runtime.getRuntime().halt(0);
    }
}
