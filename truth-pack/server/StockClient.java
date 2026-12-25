// A Minecraft 1.21.1 client with no window, made of the game's own classes: every packet is read
// and written by Mojang's codecs, registries and tags are resolved the way the client resolves
// them, chunks are read into real chunk sections, entity data is checked against the real entity
// classes and container contents against the real menus. What the graphical client would
// disconnect or crash on is reported as a FAIL line. It draws nothing, so it proves nothing about
// rendering. Run only by record.ts, the one thing here that boots the real game.
//   java -cp <mojang-named 1.21.1 jar>:<server libraries>:<server-1.21.1.jar> \
//        StockClient.java <port> <rcon-port> <rcon-password> <mode> <dump> [name]
// Modes: world, play, verify, dims, verify-dims, and duo-a with duo-b running beside it.
import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import it.unimi.dsi.fastutil.ints.Int2ObjectOpenHashMap;
import java.io.*;
import java.lang.reflect.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.zip.*;
import net.minecraft.SharedConstants;
import net.minecraft.client.multiplayer.*;
import net.minecraft.commands.CommandBuildContext;
import net.minecraft.core.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.*;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.common.*;
import net.minecraft.network.protocol.common.custom.BrandPayload;
import net.minecraft.network.protocol.configuration.*;
import net.minecraft.network.protocol.game.*;
import net.minecraft.network.protocol.handshake.*;
import net.minecraft.network.protocol.login.*;
import net.minecraft.network.syncher.*;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.level.ClientInformation;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.player.*;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.inventory.*;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.block.LecternBlock;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.LevelChunkSection;
import net.minecraft.world.level.dimension.DimensionType;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;
import net.minecraft.world.phys.shapes.VoxelShape;

public class StockClient {
    static String NAME = "StockBot";
    static final TreeMap<String, Integer> failures = new TreeMap<>();
    static final TreeMap<String, Integer> seen = new TreeMap<>();
    static final List<String> notes = new ArrayList<>();

    static void fail(String what) {
        if (failures.merge(what, 1, Integer::sum) == 1) System.out.println("FAIL " + what);
    }

    static final Map<String, Integer> steps = new HashMap<>();

    /** Every check ends a step of the recording, named by what it checks without the measured part. */
    static void check(boolean ok, String what) {
        if (ok) System.out.println("ok   " + what);
        else fail(what);
        String name = what.split("[:(]| -> | \\d+\\.\\d+")[0].toLowerCase(Locale.ROOT).replaceAll("[^a-z0-9]+", "-").replaceAll("^-|-$", "");
        int nth = steps.merge(name, 1, Integer::sum);
        trace("K", name + (nth > 1 ? "-" + nth : ""));
    }

    // ---- connection ------------------------------------------------------------------------

    enum Phase { LOGIN, CONFIG, PLAY }

    static Socket socket;
    static OutputStream out;
    static final LinkedBlockingQueue<byte[]> inbox = new LinkedBlockingQueue<>();
    static volatile boolean closed;
    static volatile int threshold = -1;
    static Phase phase = Phase.LOGIN;
    static RegistryAccess.Frozen registries;
    static ProtocolInfo<ClientGamePacketListener> playIn;
    static ProtocolInfo<ServerGamePacketListener> playOut;

    static int readVarInt(InputStream in) throws IOException {
        int value = 0;
        for (int shift = 0; shift < 35; shift += 7) {
            int b = in.read();
            if (b < 0) throw new EOFException();
            value |= (b & 127) << shift;
            if ((b & 128) == 0) return value;
        }
        throw new IOException("varint too long");
    }

    static byte[] varInt(int v) {
        var o = new ByteArrayOutputStream();
        while ((v & ~127) != 0) {
            o.write(v & 127 | 128);
            v >>>= 7;
        }
        o.write(v);
        return o.toByteArray();
    }

    static void readLoop(InputStream in) {
        try {
            while (true) {
                int length = readVarInt(in);
                byte[] frame = in.readNBytes(length);
                if (frame.length != length) throw new EOFException();
                if (threshold >= 0) {
                    var body = new ByteArrayInputStream(frame);
                    int size = readVarInt(body);
                    byte[] rest = body.readAllBytes();
                    if (size == 0 ? rest.length >= threshold : size < threshold) trace("P", "framing " + (size == 0 ? "a big packet comes plain" : "a small packet comes compressed"));
                    if (size == 0) {
                        frame = rest;
                    } else {
                        var inflater = new Inflater();
                        inflater.setInput(rest);
                        frame = new byte[size];
                        int got = 0;
                        while (got < size && !inflater.finished()) got += inflater.inflate(frame, got, size - got);
                        if (got != size) throw new IOException("compressed frame claims " + size + ", has " + got);
                    }
                }
                // The login compression packet changes how the very next frame is framed.
                if (phase == Phase.LOGIN && frame.length > 1 && frame[0] == 3) {
                    var body = new ByteArrayInputStream(frame, 1, frame.length - 1);
                    threshold = readVarInt(body);
                    trace("P", "compression " + threshold);
                }
                inbox.add(frame);
            }
        } catch (Exception e) {
            closed = true;
        }
    }

    static synchronized void sendFrame(byte[] data) throws IOException {
        trace("C", java.util.HexFormat.of().formatHex(data));
        var body = new ByteArrayOutputStream();
        if (threshold >= 0) {
            if (data.length >= threshold) {
                body.write(varInt(data.length));
                var deflater = new Deflater();
                deflater.setInput(data);
                deflater.finish();
                byte[] chunk = new byte[4096];
                while (!deflater.finished()) body.write(chunk, 0, deflater.deflate(chunk));
            } else {
                body.write(0);
                body.write(data);
            }
        } else {
            body.write(data);
        }
        out.write(varInt(body.size()));
        body.writeTo(out);
        out.flush();
    }

    static <B extends ByteBuf, T> byte[] encode(net.minecraft.network.codec.StreamCodec<B, T> codec, B buf, T value) {
        codec.encode(buf, value);
        byte[] data = new byte[buf.readableBytes()];
        buf.readBytes(data);
        return data;
    }

    static <L extends PacketListener> void send(ProtocolInfo<L> info, Packet<? super L> packet) throws IOException {
        sendFrame(encode(info.codec(), Unpooled.buffer(), packet));
    }

    static void play(Packet<? super ServerGamePacketListener> packet) throws IOException {
        send(playOut, packet);
    }

    /** For the packets whose stock constructors want a live entity. */
    static void raw(int id, int... varints) throws IOException {
        var o = new ByteArrayOutputStream();
        o.write(id);
        for (int v : varints) o.write(varInt(v));
        sendFrame(o.toByteArray());
    }

    static <L extends PacketListener> Packet<?> decode(ProtocolInfo<L> info, byte[] frame) {
        ByteBuf buf = Unpooled.wrappedBuffer(frame);
        Packet<?> packet = info.codec().decode(buf);
        if (buf.readableBytes() != 0) {
            fail(phase + " " + packet.type().id().getPath() + " left " + buf.readableBytes() + " bytes unread");
        }
        return packet;
    }

    // ---- client state ----------------------------------------------------------------------

    static final RegistryDataCollector collector = new RegistryDataCollector();
    static KnownPacksManager knownPacks;
    static boolean usedKnownPacks;

    static final Map<Long, LevelChunkSection[]> chunks = new HashMap<>();
    static final Map<BlockPos, String> blockEntities = new HashMap<>();
    static final Map<Long, ClientboundLightUpdatePacketData> lights = new HashMap<>();
    static final Map<Long, List<ClientboundLightUpdatePacketData>> relit = new HashMap<>();
    static final Map<Integer, Tracked> entities = new HashMap<>();
    static DimensionType dimension;
    static int playerId;

    /** The recording: every packet either side sent and command given with its reply, and where each
     * step ends, all with the time. */
    static java.io.PrintWriter traced;
    static final long traceStart = System.nanoTime();

    static synchronized void trace(String kind, String rest) {
        if (traced != null) traced.println((System.nanoTime() - traceStart) / 1_000_000 + " " + kind + " " + rest);
    }

    static void feature(String name) {
        trace("M", name);
    }

    /** The names behind the numbers the recorded packets carry. */
    static void traceNames() {
        for (var e : BuiltInRegistries.ENTITY_TYPE) trace("N", "entity " + BuiltInRegistries.ENTITY_TYPE.getId(e) + " " + BuiltInRegistries.ENTITY_TYPE.getKey(e).getPath());
        for (var e : BuiltInRegistries.ITEM) trace("N", "item " + BuiltInRegistries.ITEM.getId(e) + " " + BuiltInRegistries.ITEM.getKey(e).getPath());
        for (var e : BuiltInRegistries.MENU) trace("N", "menu " + BuiltInRegistries.MENU.getId(e) + " " + BuiltInRegistries.MENU.getKey(e).getPath());
        for (var e : BuiltInRegistries.SOUND_EVENT) trace("N", "sound " + BuiltInRegistries.SOUND_EVENT.getId(e) + " " + BuiltInRegistries.SOUND_EVENT.getKey(e).getPath());
        for (var e : BuiltInRegistries.MOB_EFFECT) trace("N", "effect " + BuiltInRegistries.MOB_EFFECT.getId(e) + " " + BuiltInRegistries.MOB_EFFECT.getKey(e).getPath());
        var damage = registries.registryOrThrow(net.minecraft.core.registries.Registries.DAMAGE_TYPE);
        for (var e : damage) trace("N", "damage " + damage.getId(e) + " " + damage.getKey(e).getPath());
    }
    static double x, y, z;
    static float yaw, pitch;
    static boolean positioned;
    static int corrections;
    static final ItemStack[] inventory = new ItemStack[46];
    static ItemStack carried;
    static int heldSlot;
    static Window window;
    static int inventoryState;
    static int sequence, acked;
    static float health = -1;
    /** Pushes the server gave this player, and how long it last said an item cools down. */
    static int shoved, cooldownTicks;
    /** How long the server last said each effect lasts. */
    static final Map<String, Integer> durations = new HashMap<>();
    static final List<String> chat = new ArrayList<>();
    static int merchantOffers = -1;
    static net.minecraft.world.item.trading.MerchantOffers offers;

    record Tracked(EntityType<?> type, double[] at) {}
    static final Map<UUID, String> listed = new HashMap<>();
    static final Set<Integer> swung = new HashSet<>(), crouching = new HashSet<>();
    static final Map<Integer, ItemStack> holding = new HashMap<>();
    static final Set<BlockPos> burst = new HashSet<>();
    static final Set<Integer> damaged = new HashSet<>();
    /** Our own status effects, by name, as `amplifier`; and the potion bursts told to us. */
    static final Map<String, Integer> effects = new TreeMap<>();
    static final List<String> splashes = new ArrayList<>();
    static float lastBlow;
    /** What mobs say of themselves: health, and how many effect swirls. */
    static final Map<Integer, Float> healths = new HashMap<>();
    static final Map<Integer, Integer> swirls = new HashMap<>();
    static int food = -1;
    static String difficulty = "";
    static boolean flat;
    static long daytime;
    static boolean raining;
    /** The stack each item entity says it is. */
    static final Map<Integer, ItemStack> stacks = new HashMap<>();

    static final class Window {
        int id, state;
        MenuType<?> type;
        ItemStack[] slots;
        boolean filled;
        final Map<Integer, Integer> data = new TreeMap<>();
    }

    static final Map<EntityType<?>, Class<?>> entityClasses = new HashMap<>();
    static final Map<Class<?>, Map<Integer, EntityDataSerializer<?>>> accessors = new HashMap<>();

    static void loadEntityClasses() throws Exception {
        for (Field f : EntityType.class.getDeclaredFields()) {
            if (f.getType() == EntityType.class && f.getGenericType() instanceof ParameterizedType p
                    && p.getActualTypeArguments()[0] instanceof Class<?> c) {
                f.setAccessible(true);
                entityClasses.put((EntityType<?>) f.get(null), c);
            }
        }
        entityClasses.put(EntityType.PLAYER, Player.class);
    }

    static Map<Integer, EntityDataSerializer<?>> accessorsOf(Class<?> type) throws Exception {
        var known = accessors.get(type);
        if (known != null) return known;
        var found = new HashMap<Integer, EntityDataSerializer<?>>();
        for (Class<?> c = type; c != null && Entity.class.isAssignableFrom(c); c = c.getSuperclass()) {
            Class.forName(c.getName(), true, c.getClassLoader());
            for (Field f : c.getDeclaredFields()) {
                if (Modifier.isStatic(f.getModifiers()) && f.getType() == EntityDataAccessor.class) {
                    f.setAccessible(true);
                    var accessor = (EntityDataAccessor<?>) f.get(null);
                    found.put(accessor.id(), accessor.serializer());
                }
            }
        }
        accessors.put(type, found);
        return found;
    }

    static LevelChunkSection sectionAt(int bx, int by, int bz) {
        LevelChunkSection[] chunk = chunks.get(ChunkPos.asLong(bx >> 4, bz >> 4));
        if (chunk == null) return null;
        int index = (by - dimension.minY()) >> 4;
        return index < 0 || index >= chunk.length ? null : chunk[index];
    }

    static BlockState block(BlockPos p) {
        LevelChunkSection s = sectionAt(p.getX(), p.getY(), p.getZ());
        return s == null ? Blocks.AIR.defaultBlockState() : s.getBlockState(p.getX() & 15, p.getY() & 15, p.getZ() & 15);
    }

    static void setBlock(BlockPos p, BlockState state) {
        LevelChunkSection s = sectionAt(p.getX(), p.getY(), p.getZ());
        if (dimension.height() <= p.getY() - dimension.minY() || p.getY() < dimension.minY()) fail("block update outside the dimension at y " + p.getY());
        else if (s != null) s.setBlockState(p.getX() & 15, p.getY() & 15, p.getZ() & 15, state, false);
    }

    static final Map<BlockState, String> names = new IdentityHashMap<>();

    static String describe(BlockState s) {
        return names.computeIfAbsent(s, k -> k.toString().replace("Block{minecraft:", "").replace("}", ""));
    }

    static String describe(ItemStack s) {
        if (s.isEmpty()) return "empty";
        // Sorted: two servers may list the same components in different orders.
        var parts = new ArrayList<String>();
        for (var e : s.getComponentsPatch().entrySet())
            parts.add(e.getKey() + "=>" + e.getValue().map(Object::toString).orElse("removed"));
        Collections.sort(parts);
        String patch = parts.isEmpty() ? "" : " " + parts;
        return BuiltInRegistries.ITEM.getKey(s.getItem()).getPath() + " x" + s.getCount() + patch;
    }

    // ---- packet handling -------------------------------------------------------------------

    static void handle(byte[] frame) throws Exception {
        trace("S", java.util.HexFormat.of().formatHex(frame));
        switch (phase) {
            case LOGIN -> login(decode(LoginProtocols.CLIENTBOUND, frame));
            case CONFIG -> configure(decode(ConfigurationProtocols.CLIENTBOUND, frame));
            case PLAY -> {
                game(decode(playIn, frame));
            }
        }
    }

    static void login(Packet<?> p) throws Exception {
        if (p instanceof ClientboundGameProfilePacket) {
            send(LoginProtocols.SERVERBOUND, ServerboundLoginAcknowledgedPacket.INSTANCE);
            phase = Phase.CONFIG;
            send(ConfigurationProtocols.SERVERBOUND, new ServerboundCustomPayloadPacket(new BrandPayload("vanilla")));
            var base = ClientInformation.createDefault();
            send(ConfigurationProtocols.SERVERBOUND, new ServerboundClientInformationPacket(new ClientInformation(
                    base.language(), 8, base.chatVisibility(), base.chatColors(), 127, base.mainHand(), false, true)));
        } else if (p instanceof ClientboundLoginDisconnectPacket d) {
            fail("login disconnect " + d.getReason().getString());
        } else if (!(p instanceof ClientboundLoginCompressionPacket)) {
            fail("unexpected login packet " + p.type().id().getPath());
        }
    }

    static void configure(Packet<?> p) throws Exception {
        if (p instanceof ClientboundSelectKnownPacks select) {
            var chosen = knownPacks.trySelectingPacks(select.knownPacks());
            usedKnownPacks = !chosen.isEmpty();
            send(ConfigurationProtocols.SERVERBOUND, new ServerboundSelectKnownPacks(chosen));
        } else if (p instanceof ClientboundRegistryDataPacket data) {
            collector.appendContents(data.registry(), data.entries());
        } else if (p instanceof ClientboundUpdateTagsPacket tags) {
            collector.appendTags(tags.getTags());
        } else if (p instanceof ClientboundKeepAlivePacket ka) {
            send(ConfigurationProtocols.SERVERBOUND, new ServerboundKeepAlivePacket(ka.getId()));
        } else if (p instanceof ClientboundPingPacket ping) {
            send(ConfigurationProtocols.SERVERBOUND, new ServerboundPongPacket(ping.getId()));
        } else if (p instanceof ClientboundDisconnectPacket d) {
            fail("configuration disconnect " + d.reason().getString());
        } else if (p instanceof ClientboundFinishConfigurationPacket) {
            var base = ClientRegistryLayer.createRegistryAccess().compositeAccess();
            if (usedKnownPacks) {
                try (var resources = knownPacks.createResourceManager()) {
                    registries = collector.collectGameRegistries(resources, base, false);
                }
            } else {
                registries = collector.collectGameRegistries(
                        net.minecraft.server.packs.resources.ResourceProvider.EMPTY, base, false);
            }
            playIn = GameProtocols.CLIENTBOUND_TEMPLATE.bind(RegistryFriendlyByteBuf.decorator(registries));
            playOut = GameProtocols.SERVERBOUND_TEMPLATE.bind(RegistryFriendlyByteBuf.decorator(registries));
            send(ConfigurationProtocols.SERVERBOUND, ServerboundFinishConfigurationPacket.INSTANCE);
            phase = Phase.PLAY;
        }
    }

    static void game(Packet<?> p) throws Exception {
        seen.merge(p.type().id().getPath(), 1, Integer::sum);
        if (p instanceof ClientboundBundlePacket) return;
        if (p instanceof ClientboundLoginPacket l) {
            playerId = l.playerId();
            trace("P", Integer.toString(playerId));
            flat = l.commonPlayerSpawnInfo().isFlat();
            dimension = l.commonPlayerSpawnInfo().dimensionType().value();
        } else if (p instanceof ClientboundRespawnPacket r) {
            dimension = r.commonPlayerSpawnInfo().dimensionType().value();
            chunks.clear();
            entities.clear();
        } else if (p instanceof ClientboundLevelChunkWithLightPacket c) {
            chunk(c);
        } else if (p instanceof ClientboundLightUpdatePacket u) {
            relit.computeIfAbsent(ChunkPos.asLong(u.getX(), u.getZ()), k -> new ArrayList<>()).add(u.getLightData());
        } else if (p instanceof ClientboundForgetLevelChunkPacket f) {
            chunks.remove(f.pos().toLong());
        } else if (p instanceof ClientboundBlockUpdatePacket u) {
            setBlock(u.getPos(), u.getBlockState());
        } else if (p instanceof ClientboundSectionBlocksUpdatePacket u) {
            u.runUpdates((pos, state) -> setBlock(pos.immutable(), state));
        } else if (p instanceof ClientboundBlockEntityDataPacket b) {
            blockEntities.put(b.getPos(), String.valueOf(b.getTag()));
        } else if (p instanceof ClientboundBlockChangedAckPacket a) {
            acked = Math.max(acked, a.sequence());
        } else if (p instanceof ClientboundKeepAlivePacket ka) {
            play(new ServerboundKeepAlivePacket(ka.getId()));
        } else if (p instanceof ClientboundPingPacket ping) {
            play(new ServerboundPongPacket(ping.getId()));
        } else if (p instanceof ClientboundChunkBatchFinishedPacket) {
            play(new ServerboundChunkBatchReceivedPacket(20.0f));
        } else if (p instanceof ClientboundPlayerPositionPacket m) {
            var rel = m.getRelativeArguments();
            x = rel.contains(RelativeMovement.X) ? x + m.getX() : m.getX();
            y = rel.contains(RelativeMovement.Y) ? y + m.getY() : m.getY();
            z = rel.contains(RelativeMovement.Z) ? z + m.getZ() : m.getZ();
            yaw = rel.contains(RelativeMovement.Y_ROT) ? yaw + m.getYRot() : m.getYRot();
            pitch = rel.contains(RelativeMovement.X_ROT) ? pitch + m.getXRot() : m.getXRot();
            if (positioned) corrections++;
            positioned = true;
            play(new ServerboundAcceptTeleportationPacket(m.getId()));
            play(new ServerboundMovePlayerPacket.PosRot(x, y, z, yaw, pitch, false));
        } else if (p instanceof ClientboundSetHealthPacket h) {
            // Peaceful healing can follow a blow within one pump, so the blow itself is kept.
            if (h.getHealth() < health) lastBlow = health - h.getHealth();
            health = h.getHealth();
            food = h.getFood();
        } else if (p instanceof ClientboundDisconnectPacket d) {
            fail("play disconnect " + d.reason().getString());
        } else if (p instanceof ClientboundSystemChatPacket s) {
            chat.add(s.content().getString());
        } else if (p instanceof ClientboundCommandsPacket c) {
            c.getRoot(CommandBuildContext.simple(registries, FeatureFlags.DEFAULT_FLAGS));
        } else if (p instanceof ClientboundAddEntityPacket a) {
            entities.put(a.getId(), new Tracked(a.getType(), new double[] {a.getX(), a.getY(), a.getZ()}));
        } else if (p instanceof net.minecraft.network.protocol.game.ClientboundChangeDifficultyPacket d) {
            difficulty = d.getDifficulty().getKey();
        } else if (p instanceof net.minecraft.network.protocol.game.ClientboundSetEntityMotionPacket m && m.getId() == playerId) {
            shoved++;
        } else if (p instanceof net.minecraft.network.protocol.game.ClientboundCooldownPacket c) {
            cooldownTicks = c.duration();
        } else if (p instanceof ClientboundRemoveEntitiesPacket r) {
            for (int id : r.getEntityIds()) entities.remove(id);
        } else if (p instanceof ClientboundTeleportEntityPacket t) {
            var e = entities.get(t.getId());
            if (e != null) {
                e.at[0] = t.getX();
                e.at[1] = t.getY();
                e.at[2] = t.getZ();
            }
        } else if (p instanceof ClientboundMoveEntityPacket m) {
            Field id = ClientboundMoveEntityPacket.class.getDeclaredField("entityId");
            id.setAccessible(true);
            var e = entities.get(id.getInt(m));
            if (e != null && m.hasPosition()) {
                e.at[0] = (Math.round(e.at[0] * 4096) + m.getXa()) / 4096.0;
                e.at[1] = (Math.round(e.at[1] * 4096) + m.getYa()) / 4096.0;
                e.at[2] = (Math.round(e.at[2] * 4096) + m.getZa()) / 4096.0;
            }
        } else if (p instanceof ClientboundPlayerInfoUpdatePacket u) {
            for (var entry : u.newEntries()) listed.put(entry.profileId(), entry.profile().getName());
        } else if (p instanceof ClientboundPlayerInfoRemovePacket r) {
            r.profileIds().forEach(listed::remove);
        } else if (p instanceof ClientboundSetTimePacket t) {
            daytime = t.getDayTime();
        } else if (p instanceof ClientboundGameEventPacket g
                && (g.getEvent() == ClientboundGameEventPacket.START_RAINING || g.getEvent() == ClientboundGameEventPacket.STOP_RAINING)) {
            raining = g.getEvent() == ClientboundGameEventPacket.START_RAINING;
        } else if (p instanceof ClientboundSetEquipmentPacket q) {
            for (var pair : q.getSlots())
                if (pair.getFirst() == net.minecraft.world.entity.EquipmentSlot.MAINHAND) holding.put(q.getEntity(), pair.getSecond());
        } else if (p instanceof ClientboundLevelEventPacket l && l.getType() == 2001) {
            burst.add(l.getPos());
        } else if (p instanceof ClientboundUpdateMobEffectPacket e && e.getEntityId() == playerId) {
            effects.put(e.getEffect().getRegisteredName(), e.getEffectAmplifier());
            durations.put(e.getEffect().getRegisteredName(), e.getEffectDurationTicks());
        } else if (p instanceof ClientboundRemoveMobEffectPacket r && r.entityId() == playerId) {
            effects.remove(r.effect().getRegisteredName());
        } else if (p instanceof ClientboundLevelEventPacket l && (l.getType() == 2002 || l.getType() == 2007)) {
            splashes.add(l.getType() + ":" + Integer.toHexString(l.getData()));
        } else if (p instanceof ClientboundDamageEventPacket d) {
            damaged.add(d.entityId());
        } else if (p instanceof ClientboundAnimatePacket a) {
            swung.add(a.getId());
        } else if (p instanceof ClientboundPlayerChatPacket c) {
            chat.add(c.body().content());
        } else if (p instanceof ClientboundSetEntityDataPacket d) {
            entityData(d);
        } else if (p instanceof ClientboundOpenScreenPacket o) {
            var w = new Window();
            w.id = o.getContainerId();
            w.type = o.getType();
            // The furnace and enchanting menus ask their player for things this client has no player to ask.
            boolean smelts = w.type == MenuType.FURNACE || w.type == MenuType.BLAST_FURNACE || w.type == MenuType.SMOKER;
            int own = smelts ? 3 : w.type == MenuType.ENCHANTMENT ? 2 : -1;
            w.slots = new ItemStack[own >= 0 ? own + 36 : w.type.create(w.id, new Inventory(null)).slots.size()];
            Arrays.fill(w.slots, ItemStack.EMPTY);
            window = w;
        } else if (p instanceof ClientboundContainerSetContentPacket c) {
            content(c);
        } else if (p instanceof ClientboundContainerSetSlotPacket s) {
            slot(s);
        } else if (p instanceof ClientboundContainerSetDataPacket d) {
            if (window != null && window.id == d.getContainerId()) window.data.put(d.getId(), d.getValue());
        } else if (p instanceof ClientboundContainerClosePacket) {
            window = null;
        } else if (p instanceof ClientboundSetCarriedItemPacket h) {
            heldSlot = h.getSlot();
        } else if (p instanceof ClientboundMerchantOffersPacket m) {
            offers = m.getOffers();
            merchantOffers = offers.size();
        }
    }

    static void chunk(ClientboundLevelChunkWithLightPacket c) {
        var data = c.getChunkData();
        FriendlyByteBuf buf = data.getReadBuffer();
        var biomes = registries.registryOrThrow(Registries.BIOME);
        var sections = new LevelChunkSection[dimension.height() >> 4];
        for (int i = 0; i < sections.length; i++) {
            sections[i] = new LevelChunkSection(biomes);
            sections[i].read(buf);
        }
        if (buf.readableBytes() != 0) fail("chunk data has " + buf.readableBytes() + " bytes past its last section");
        chunks.put(ChunkPos.asLong(c.getX(), c.getZ()), sections);
        lights.put(ChunkPos.asLong(c.getX(), c.getZ()), c.getLightData());
        relit.remove(ChunkPos.asLong(c.getX(), c.getZ()));
        data.getBlockEntitiesTagsConsumer(c.getX(), c.getZ()).accept((pos, type, tag) -> {
            blockEntities.put(pos.immutable(), String.valueOf(tag));
            var state = block(pos);
            if (!type.isValid(state)) fail("block entity " + BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(type) + " sent for " + describe(state));
        });
        var light = c.getLightData();
        if (light.getSkyYMask().cardinality() != light.getSkyUpdates().size()
                || light.getBlockYMask().cardinality() != light.getBlockUpdates().size()) {
            fail("light masks do not match the light arrays sent");
        }
        for (byte[] a : light.getSkyUpdates()) if (a.length != 2048) fail("sky light array of " + a.length);
        for (byte[] a : light.getBlockUpdates()) if (a.length != 2048) fail("block light array of " + a.length);
    }

    static void entityData(ClientboundSetEntityDataPacket d) throws Exception {
        var entity = entities.get(d.id());
        Class<?> type = d.id() == playerId ? Player.class : entity == null ? null : entityClasses.get(entity.type);
        if (type == null) return;
        var known = accessorsOf(type);
        for (var value : d.packedItems()) {
            if (value.value() == net.minecraft.world.entity.Pose.CROUCHING) crouching.add(d.id());
            else if (value.value() instanceof net.minecraft.world.entity.Pose) crouching.remove(d.id());
            if (entity != null && entity.type == EntityType.ITEM && value.value() instanceof ItemStack stack) stacks.put(d.id(), stack);
            if (entity != null && value.id() == 9 && value.value() instanceof Float f) healths.put(d.id(), f);
            if (entity != null && value.id() == 10 && value.value() instanceof List<?> l) swirls.put(d.id(), l.size());
            var expected = known.get(value.id());
            // SynchedEntityData.assignValue throws on either, which drops the real client.
            if (expected == null) fail("entity data index " + value.id() + " does not exist on " + type.getSimpleName());
            else if (expected != value.serializer()) fail("entity data index " + value.id() + " has the wrong type for " + type.getSimpleName());
        }
    }

    static void content(ClientboundContainerSetContentPacket c) {
        var items = c.getItems();
        if (c.getContainerId() == 0) {
            if (items.size() > 46) fail("player inventory content of " + items.size() + " slots");
            for (int i = 0; i < Math.min(46, items.size()); i++) inventory[i] = items.get(i);
            inventoryState = c.getStateId();
            carried = c.getCarriedItem();
        } else if (window != null && window.id == c.getContainerId()) {
            if (items.size() != window.slots.length) {
                fail("window " + BuiltInRegistries.MENU.getKey(window.type).getPath() + " sent " + items.size()
                        + " slots, the client menu has " + window.slots.length);
            }
            for (int i = 0; i < Math.min(items.size(), window.slots.length); i++) window.slots[i] = items.get(i);
            window.state = c.getStateId();
            window.filled = true;
            carried = c.getCarriedItem();
            mirror();
        }
    }

    static void slot(ClientboundContainerSetSlotPacket s) {
        int id = s.getContainerId(), i = s.getSlot();
        if (id == -1 && i == -1) {
            carried = s.getItem();
        } else if (id == -2) {
            if (i >= 0 && i < 9) inventory[36 + i] = s.getItem();
            else if (i < 36) inventory[i] = s.getItem();
        } else if (id == 0 && (window == null || i >= 36 && i < 45)) {
            // With another window open the client takes only the hotbar from the inventory window.
            if (i < 0 || i >= 46) fail("set_slot " + i + " in the player inventory");
            else inventory[i] = s.getItem();
            inventoryState = s.getStateId();
        } else if (window != null && window.id == id) {
            if (i < 0 || i >= window.slots.length) fail("set_slot " + i + " past the end of a window");
            else window.slots[i] = s.getItem();
            window.state = s.getStateId();
            mirror();
        }
    }

    /** The last 36 slots of a block window are the player's own inventory (slots 9..45). */
    static void mirror() {
        if (window == null || window.slots.length < 36) return;
        for (int i = 0; i < 36; i++) inventory[9 + i] = window.slots[window.slots.length - 36 + i];
    }

    static void pump(long millis) throws Exception {
        long end = System.nanoTime() + millis * 1_000_000;
        while (true) {
            long left = end - System.nanoTime();
            byte[] frame = inbox.poll(Math.max(0, left), TimeUnit.NANOSECONDS);
            if (frame != null) {
                try {
                    handle(frame);
                } catch (Exception e) {
                    var buf = new FriendlyByteBuf(Unpooled.wrappedBuffer(frame));
                    Throwable root = e;
                    while (root.getCause() != null) root = root.getCause();
                    fail(phase + " packet 0x" + Integer.toHexString(buf.readVarInt()) + " (" + frame.length + " bytes): "
                            + e.getMessage() + " / " + root);
                }
            }
            if (closed && inbox.isEmpty()) throw new EOFException("server closed the connection");
            if (System.nanoTime() >= end && inbox.isEmpty()) return;
        }
    }

    static boolean until(long millis, java.util.function.BooleanSupplier done) throws Exception {
        long end = System.currentTimeMillis() + millis;
        while (!done.getAsBoolean()) {
            if (System.currentTimeMillis() > end) return false;
            pump(20);
        }
        return true;
    }

    /** Waits for a mob's blow. When it comes is chance (a new zombie finds its target on one roll in five, and
     * otherwise tries again a second later), so the replayed client waits for it too. */
    static boolean blow(long millis, java.util.function.BooleanSupplier done) throws Exception {
        trace("W", Long.toString(millis));
        return until(millis, done);
    }

    /** Waits until the food bar has fallen to `most`. What the client does next it does because it saw that. */
    static boolean hungry(long millis, int most) throws Exception {
        boolean fell = until(millis, () -> food <= most);
        trace("G", Integer.toString(most));
        return fell;
    }

    /** Waits until a thrown potion has done its work. What the client does next it does because it saw that. */
    static void burst(java.util.function.BooleanSupplier done) throws Exception {
        until(3000, done);
        trace("B", "burst");
    }

    /** Only blows and bursts from here on count. */
    static void awaitBlow() {
        lastBlow = 0;
        trace("F", "blow");
    }

    // ---- rcon ------------------------------------------------------------------------------

    static Socket rcon;
    static int rconSeq;

    static String rconCall(int type, String text) throws Exception {
        byte[] body = text.getBytes(StandardCharsets.UTF_8);
        var b = java.nio.ByteBuffer.allocate(body.length + 14).order(java.nio.ByteOrder.LITTLE_ENDIAN);
        b.putInt(body.length + 10).putInt(++rconSeq).putInt(type).put(body).put((byte) 0).put((byte) 0);
        rcon.getOutputStream().write(b.array());
        var in = new DataInputStream(rcon.getInputStream());
        int size = Integer.reverseBytes(in.readInt());
        byte[] reply = in.readNBytes(size);
        return new String(reply, 8, size - 10, StandardCharsets.UTF_8);
    }

    static String command(String text) throws Exception {
        trace("R", text);
        String reply = rconCall(2, text);
        trace("A", reply.strip().replace("\n", " / "));
        pump(150);
        return reply;
    }

    // ---- play ------------------------------------------------------------------------------

    /** Highest collision surface under a player-sized footprint, no higher than {@code from}. */
    static double ground(double px, double from, double pz) {
        double best = dimension.minY();
        for (double dx : new double[] {-0.29, 0.29}) {
            for (double dz : new double[] {-0.29, 0.29}) {
                int bx = (int) Math.floor(px + dx), bz = (int) Math.floor(pz + dz);
                for (int by = (int) Math.floor(from); by >= dimension.minY() && by >= from - 12; by--) {
                    var pos = new BlockPos(bx, by, bz);
                    VoxelShape shape = block(pos).getCollisionShape(EmptyBlockGetter.INSTANCE, pos);
                    if (shape.isEmpty()) continue;
                    double top = by + shape.max(Direction.Axis.Y);
                    if (top <= from + 1e-7) {
                        best = Math.max(best, top);
                        break;
                    }
                }
            }
        }
        return best;
    }

    static double vy;
    static boolean onGround = true;

    /** One client tick: horizontal step, stock jump and gravity numbers, one move packet. */
    static void tick(double dx, double dz, boolean jump) throws Exception {
        double nx = x + dx, nz = z + dz;
        if (ground(nx, y + 1.2, nz) > y + 0.6 + 1e-7) {
            // A full block ahead: the player stops against it unless a jump clears it.
            nx = x;
            nz = z;
            jump = onGround;
        }
        if (jump && onGround) vy = 0.42;
        double ny = y + vy;
        double floor = ground(nx, Math.max(y, ny) + (onGround ? 0.6 : 0.0), nz);
        if (ny <= floor) {
            ny = floor;
            vy = 0;
            onGround = true;
        } else {
            onGround = false;
        }
        vy = onGround ? 0 : (vy - 0.08) * 0.98;
        x = nx;
        y = ny;
        z = nz;
        play(new ServerboundMovePlayerPacket.Pos(x, y, z, onGround));
        pump(50);
    }

    static void walkTo(double tx, double tz, double speed, int limit) throws Exception {
        for (int i = 0; i < limit; i++) {
            double dx = tx - x, dz = tz - z, d = Math.hypot(dx, dz);
            if (d < 0.05) break;
            double s = Math.min(speed, d);
            tick(dx / d * s, dz / d * s, false);
        }
        for (int i = 0; i < 20 && !onGround; i++) tick(0, 0, false);
    }

    static int arrows() {
        return Arrays.stream(inventory, 9, 45).filter(i -> i.is(Items.ARROW)).mapToInt(ItemStack::getCount).sum();
    }

    /** Holds the use button for longer than a full draw. */
    static void draw() throws Exception {
        play(new ServerboundUseItemPacket(InteractionHand.MAIN_HAND, ++sequence, (float) yaw, (float) pitch));
        pump(1500);
    }

    static void release() throws Exception {
        play(new ServerboundPlayerActionPacket(ServerboundPlayerActionPacket.Action.RELEASE_USE_ITEM, BlockPos.ZERO, Direction.DOWN));
    }

    static void look(float newYaw, float newPitch) throws Exception {
        yaw = newYaw;
        pitch = newPitch;
        play(new ServerboundMovePlayerPacket.Rot(yaw, pitch, onGround));
    }

    static int hotbarWith(net.minecraft.world.item.Item item) {
        for (int i = 0; i < 9; i++) if (inventory[36 + i].is(item)) return i;
        return -1;
    }

    static void hold(int slot) throws Exception {
        heldSlot = slot;
        play(new ServerboundSetCarriedItemPacket(slot));
        pump(100);
    }

    /** Right-click the given face of a block with the held item. */
    static void useOn(BlockPos pos, Direction face) throws Exception {
        var hit = Vec3.atCenterOf(pos).add(face.getStepX() * 0.5, face.getStepY() * 0.5, face.getStepZ() * 0.5);
        play(new ServerboundUseItemOnPacket(InteractionHand.MAIN_HAND, new BlockHitResult(hit, face, pos, false), ++sequence));
        play(new ServerboundSwingPacket(InteractionHand.MAIN_HAND));
        // A busy machine answers late; the pause after is the player's own.
        until(5000, () -> acked >= sequence);
        pump(250);
    }

    static boolean place(net.minecraft.world.item.Item item, BlockPos on) throws Exception {
        int slot = hotbarWith(item);
        if (slot < 0) {
            fail("no " + BuiltInRegistries.ITEM.getKey(item).getPath() + " in the hotbar to place");
            return false;
        }
        hold(slot);
        int before = sequence;
        useOn(on, Direction.UP);
        boolean placed = !block(on.above()).isAir();
        check(placed, "place " + BuiltInRegistries.ITEM.getKey(item).getPath() + " -> " + describe(block(on.above())));
        if (acked < before + 1) fail("block placement never acknowledged");
        return placed;
    }

    static int count(net.minecraft.world.item.Item item) {
        return Arrays.stream(inventory, 9, 45).filter(i -> i.is(item)).mapToInt(ItemStack::getCount).sum();
    }

    /** Walk to within reach of a spot, two blocks to its west and one north. */
    static void beside(BlockPos spot) throws Exception {
        walkTo(spot.getX() - 1.5, spot.getZ() - 0.5, 0.2158, 120);
    }

    static void dig(BlockPos pos, String what) throws Exception {
        BlockState state = block(pos);
        ItemStack tool = inventory[36 + heldSlot];
        float hardness = state.getDestroySpeed(EmptyBlockGetter.INSTANCE, pos);
        boolean harvest = !state.requiresCorrectToolForDrops() || tool.isCorrectToolForDrops(state);
        int ticks = (int) Math.ceil(1.0 / (tool.getDestroySpeed(state) / hardness / (harvest ? 30 : 100)));
        int start = ++sequence;
        play(new ServerboundPlayerActionPacket(ServerboundPlayerActionPacket.Action.START_DESTROY_BLOCK, pos, Direction.UP, start));
        for (int i = 0; i < ticks; i++) {
            play(new ServerboundSwingPacket(InteractionHand.MAIN_HAND));
            pump(50);
        }
        int stop = ++sequence;
        play(new ServerboundPlayerActionPacket(ServerboundPlayerActionPacket.Action.STOP_DESTROY_BLOCK, pos, Direction.UP, stop));
        until(5000, () -> acked >= sequence);
        pump(400);
        check(block(pos).isAir(), "break " + what + " (" + describe(state) + ", " + ticks + " ticks)");
        if (acked < stop) fail("block break never acknowledged");
    }

    static boolean open(BlockPos pos, MenuType<?> type) throws Exception {
        window = null;
        hold(8);
        useOn(pos, Direction.UP);
        boolean opened = until(3000, () -> window != null && window.filled);
        check(opened && window.type == type, "open " + BuiltInRegistries.MENU.getKey(type).getPath());
        return opened && window.type == type;
    }

    static void closeWindow() throws Exception {
        if (window == null) return;
        play(new ServerboundContainerClosePacket(window.id));
        window = null;
        pump(300);
    }

    /** A click with the client's own prediction of a plain pick up / put down. */
    static void click(int slotIndex, int button) throws Exception {
        ItemStack in = window.slots[slotIndex], held = carried;
        ItemStack newSlot = in, newHeld = held;
        if (button == 0) {
            if (held.isEmpty()) {
                newHeld = in;
                newSlot = ItemStack.EMPTY;
            } else if (in.isEmpty()) {
                newSlot = held;
                newHeld = ItemStack.EMPTY;
            } else if (!ItemStack.isSameItemSameComponents(in, held)) {
                newSlot = held;
                newHeld = in;
            }
        } else if (button == 1 && !held.isEmpty() && in.isEmpty()) {
            newSlot = held.copyWithCount(1);
            newHeld = held.copyWithCount(held.getCount() - 1);
        }
        var changed = new Int2ObjectOpenHashMap<ItemStack>();
        if (newSlot != in) changed.put(slotIndex, newSlot.copy());
        window.slots[slotIndex] = newSlot;
        carried = newHeld;
        mirror();
        play(new ServerboundContainerClickPacket(window.id, window.state, slotIndex, button, ClickType.PICKUP, newHeld.copy(), changed));
        pump(250);
    }

    /** Window slot holding the given item in the player part of the open window. */
    static int inPlayerPart(net.minecraft.world.item.Item item) {
        for (int i = window.slots.length - 36; i < window.slots.length; i++) if (window.slots[i].is(item)) return i;
        return -1;
    }

    static boolean move(net.minecraft.world.item.Item item, int to) throws Exception {
        int from = inPlayerPart(item);
        if (from < 0) {
            fail("no " + BuiltInRegistries.ITEM.getKey(item).getPath() + " in the inventory");
            return false;
        }
        click(from, 0);
        click(to, 0);
        return true;
    }

    /** Take a result slot into an empty inventory slot. */
    static ItemStack take(int result) throws Exception {
        ItemStack got = window.slots[result].copy();
        click(result, 0);
        for (int i = window.slots.length - 9; i < window.slots.length; i++) {
            if (window.slots[i].isEmpty() && !carried.isEmpty()) {
                click(i, 0);
                break;
            }
        }
        return got;
    }

    // ---- scenarios -------------------------------------------------------------------------

    static List<String> dumpLines = new ArrayList<>();

    /** What the server list shows of the server, asked on a connection of its own as the real list does. */
    static void serverList(int port) throws Exception {
        try (var asking = new Socket("127.0.0.1", port)) {
            var to = asking.getOutputStream();
            var from = new BufferedInputStream(asking.getInputStream());
            byte[][] asked = {
                encode(HandshakeProtocols.SERVERBOUND.codec(), Unpooled.buffer(), new ClientIntentionPacket(SharedConstants.getProtocolVersion(), "127.0.0.1", port, ClientIntent.STATUS)),
                {0}, {1, 0, 0, 0, 0, 0, 0, 4, (byte) 0xd2}};
            for (int i = 0; i < 3; i++) {
                to.write(varInt(asked[i].length));
                to.write(asked[i]);
                if (i == 0) continue;
                var body = new ByteArrayInputStream(from.readNBytes(readVarInt(from)));
                if (readVarInt(body) == 0) {
                    readVarInt(body);
                    trace("P", "status " + new String(body.readAllBytes(), java.nio.charset.StandardCharsets.UTF_8));
                } else trace("P", "pong " + java.util.HexFormat.of().formatHex(body.readAllBytes()));
            }
        }
    }

    /** A short visit for the scorer to repeat over a real connection: build, dig, use a chest, chat and walk. */
    static void socketSession() throws Exception {
        command("gamemode survival " + NAME);
        command("time set 1000");
        command("fill -14 149 -4 4 149 4 minecraft:stone");
        command("fill -14 150 -4 4 153 4 minecraft:air");
        command("tp " + NAME + " -9.5 150 0.5");
        pump(500);
        settle();
        BlockPos o = BlockPos.containing(x, y + 0.1, z);
        command("clear " + NAME);
        for (String give : new String[] {"iron_shovel 1", "dirt 8", "chest 1"}) command("give " + NAME + " minecraft:" + give);
        check(until(3000, () -> hotbarWith(Items.CHEST) >= 0), "gifts arrive");
        place(Items.DIRT, o.offset(2, -1, 0));
        hold(hotbarWith(Items.IRON_SHOVEL));
        dig(o.offset(2, 0, 0), "dirt");
        place(Items.CHEST, o.offset(2, -1, 1));
        if (open(o.offset(2, 0, 1), MenuType.GENERIC_9x3)) {
            move(Items.IRON_SHOVEL, 0);
            check(window.slots[0].is(Items.IRON_SHOVEL), "a shovel goes into the chest");
            closeWindow();
        }
        say("over the wire");
        hear("over the wire");
        walkTo(o.getX() - 1.5, o.getZ() + 0.5, 0.2158, 40);
        check(true, "a walk");
    }

    static void join(int port) throws Exception {
        socket = new Socket("127.0.0.1", port);
        socket.setTcpNoDelay(true);
        out = socket.getOutputStream();
        var in = new BufferedInputStream(socket.getInputStream(), 1 << 16);
        var reader = new Thread(() -> readLoop(in));
        reader.setDaemon(true);
        reader.start();
        send(HandshakeProtocols.SERVERBOUND, new ClientIntentionPacket(
                SharedConstants.getProtocolVersion(), "127.0.0.1", port, ClientIntent.LOGIN));
        send(LoginProtocols.SERVERBOUND, new ServerboundHelloPacket(NAME, UUIDUtil.createOfflinePlayerUUID(NAME)));
        long start = System.currentTimeMillis();
        check(until(60000, () -> positioned), "join: registries, tags and position accepted in " + (System.currentTimeMillis() - start) + " ms");
        int count;
        // Stock can take seconds to produce the first chunk of a dimension it has to load.
        do {
            count = chunks.size();
            pump(1500);
        } while (chunks.size() != count || chunks.isEmpty() && System.currentTimeMillis() - start < 60000);
        System.out.println("     " + chunks.size() + " chunks read, " + entities.size() + " entities");
        check(!chunks.isEmpty(), "chunks received");
        checkBlockEntities();
    }

    /** A chest, sign, bed or banner is drawn from its block entity: one the chunk did not list is invisible. */
    static void checkBlockEntities() {
        int wanted = 0, missing = 0;
        String first = "";
        for (var chunk : chunks.entrySet()) {
            var pos = new ChunkPos((long) chunk.getKey());
            var sections = chunk.getValue();
            for (int i = 0; i < sections.length; i++) {
                if (!sections[i].maybeHas(BlockState::hasBlockEntity)) continue;
                for (int by = 0; by < 16; by++)
                    for (int bz = 0; bz < 16; bz++)
                        for (int bx = 0; bx < 16; bx++) {
                            BlockState state = sections[i].getBlockState(bx, by, bz);
                            if (!state.hasBlockEntity()) continue;
                            wanted++;
                            var at = new BlockPos(pos.getMinBlockX() + bx, dimension.minY() + i * 16 + by, pos.getMinBlockZ() + bz);
                            if (!blockEntities.containsKey(at)) {
                                missing++;
                                first = describe(state) + " at " + at.toShortString();
                            }
                        }
            }
        }
        check(missing == 0, "every block entity the client needs is sent (" + wanted + " in view" + (missing == 0 ? ")" : ", " + missing + " missing, e.g. " + first + ")"));
    }

    /** The light the client ends up with in a section, however the server chose to say it. */
    static byte[] lightIn(BitSet mask, BitSet empty, List<byte[]> arrays, int section, boolean sky) {
        if (mask.get(section)) return arrays.get(mask.get(0, section).cardinality());
        byte[] held = new byte[2048];
        if (sky && !empty.get(section)) {
            // Unsent sky takes the bottom layer of the next section sent above, or open sky.
            int above = section + 1;
            while (above < 32 && !mask.get(above) && !empty.get(above)) above++;
            if (above == 32) Arrays.fill(held, (byte) 0xff);
            else if (mask.get(above)) {
                byte[] from = arrays.get(mask.get(0, above).cardinality());
                for (int y = 0; y < 16; y++) System.arraycopy(from, 0, held, y * 128, 128);
            }
        }
        return held;
    }

    static String lightOf(BitSet mask, BitSet empty, List<byte[]> arrays, int section, boolean sky) {
        var crc = new CRC32();
        crc.update(lightIn(mask, empty, arrays, section, sky));
        return Long.toHexString(crc.getValue());
    }

    /** What last spoke of a section's light: a later light update, or the chunk packet. */
    static ClientboundLightUpdatePacketData lightData(long chunk, int section, boolean sky) {
        var later = relit.getOrDefault(chunk, List.of());
        for (int i = later.size() - 1; i >= 0; i--) {
            var d = later.get(i);
            if (sky ? d.getSkyYMask().get(section) || d.getEmptySkyYMask().get(section)
                    : d.getBlockYMask().get(section) || d.getEmptyBlockYMask().get(section)) return d;
        }
        return lights.get(chunk);
    }

    /** "sky/block" at a position, as the server last gave it. */
    static String lightAt(BlockPos p) {
        long chunk = ChunkPos.asLong(p.getX() >> 4, p.getZ() >> 4);
        if (!lights.containsKey(chunk)) return "none";
        int section = ((p.getY() - dimension.minY()) >> 4) + 1;
        int cell = (p.getY() & 15) << 8 | (p.getZ() & 15) << 4 | (p.getX() & 15);
        var s = lightData(chunk, section, true);
        var b = lightData(chunk, section, false);
        byte[] sky = lightIn(s.getSkyYMask(), s.getEmptySkyYMask(), s.getSkyUpdates(), section, dimension.hasSkyLight());
        byte[] block = lightIn(b.getBlockYMask(), b.getEmptyBlockYMask(), b.getBlockUpdates(), section, false);
        int shift = 4 * (cell & 1);
        return (dimension.hasSkyLight() ? sky[cell >> 1] >> shift & 15 : 0) + "/" + (block[cell >> 1] >> shift & 15);
    }

    static void dumpWorld() {
        var keys = new ArrayList<>(chunks.keySet());
        Collections.sort(keys);
        for (long key : keys) {
            var pos = new ChunkPos(key);
            var sections = chunks.get(key);
            for (int i = 0; i < sections.length; i++) {
                var blocks = new CRC32();
                var counts = new TreeMap<String, Integer>();
                for (int by = 0; by < 16; by++)
                    for (int bz = 0; bz < 16; bz++)
                        for (int bx = 0; bx < 16; bx++) {
                            BlockState state = sections[i].getBlockState(bx, by, bz);
                            int id = net.minecraft.world.level.block.Block.getId(state);
                            blocks.update(id);
                            blocks.update(id >> 8);
                            counts.merge(describe(state), 1, Integer::sum);
                        }
                var biomes = new CRC32();
                for (int by = 0; by < 4; by++)
                    for (int bz = 0; bz < 4; bz++)
                        for (int bx = 0; bx < 4; bx++)
                            biomes.update(sections[i].getNoiseBiome(bx, by, bz).unwrapKey()
                                    .map(k -> k.location().toString()).orElse("?").getBytes(StandardCharsets.UTF_8));
                int sy = (dimension.minY() >> 4) + i;
                dumpLines.add("section " + pos.x + " " + sy + " " + pos.z + " blocks " + Long.toHexString(blocks.getValue()) + " " + counts);
                dumpLines.add("section " + pos.x + " " + sy + " " + pos.z + " biomes " + Long.toHexString(biomes.getValue()));
                var light = lightData(key, i + 1, true);
                dumpLines.add("section " + pos.x + " " + sy + " " + pos.z + " skylight "
                        + lightOf(light.getSkyYMask(), light.getEmptySkyYMask(), light.getSkyUpdates(), i + 1, dimension.hasSkyLight()));
                light = lightData(key, i + 1, false);
                dumpLines.add("section " + pos.x + " " + sy + " " + pos.z + " blocklight "
                        + lightOf(light.getBlockYMask(), light.getEmptyBlockYMask(), light.getBlockUpdates(), i + 1, false));
            }
        }
    }

    static void dumpInventory() {
        for (int i = 0; i < 46; i++) if (!inventory[i].isEmpty()) dumpLines.add("inventory " + i + " " + describe(inventory[i]));
    }

    static void dumpBox(BlockPos origin) {
        for (int dy = -1; dy <= 3; dy++)
            for (int dz = -3; dz <= 5; dz++)
                for (int dx = -3; dx <= 9; dx++) {
                    var p = origin.offset(dx, dy, dz);
                    dumpLines.add("block " + p.getX() + " " + p.getY() + " " + p.getZ() + " " + describe(block(p)));
                    String data = blockEntities.get(p);
                    if (data != null && data.contains("front_text")) {
                        String front = data.substring(data.indexOf("front_text"));
                        dumpLines.add("sign " + p.getX() + " " + p.getY() + " " + p.getZ() + " "
                                + (front.contains("stock") && front.contains("client") ? "stock/client" : front));
                    }
                }
    }

    static void dumpWindow(String name, int slots) {
        for (int i = 0; i < slots; i++) dumpLines.add(name + " " + i + " " + describe(window.slots[i]));
    }

    /** Ground blocks of the row the play session builds on, relative to where the player stands. */
    static BlockPos floorAt(BlockPos origin, int dx, int dz) {
        for (int dy = 4; dy >= -5; dy--) {
            var p = origin.offset(dx, dy, dz);
            if (!block(p).getCollisionShape(EmptyBlockGetter.INSTANCE, p).isEmpty()) return p;
        }
        return origin.offset(dx, -1, dz);
    }

    /** The sword the anvil named and the table enchanted. */
    static boolean made(ItemStack s) {
        String patch = s.getComponentsPatch().toString();
        return s.is(Items.DIAMOND_SWORD) && patch.contains("custom_name") && patch.contains("enchantments");
    }

    /** Armour and a bow, on a stone floor cleared around where the player joined. */
    /** What each difficulty does to a zombie's hit, and food running out and coming back. */
    static void survivalSession() throws Exception {
        check(!difficulty.isEmpty(), "the client is told the difficulty when it joins");
        BlockPos origin = stage(false);
        command("time set 18000");
        feature("difficulty");
        String at = (origin.getX() + 1.6) + " " + origin.getY() + " " + (origin.getZ() + 0.5);
        for (String level : new String[] {"easy", "normal", "hard"}) {
            String said = command("difficulty " + level).trim();
            check(until(3000, () -> difficulty.equals(level)), "the difficulty becomes " + level + ": " + said);
            dumpLines.add("difficulty " + level + " " + said);
            give("instant_health 1 4");
            check(until(3000, () -> health == 20), "healed to " + health);
            awaitBlow();
            command("summon minecraft:zombie " + at + " {IsBaby:0b}");
            boolean hit = blow(10000, () -> lastBlow > 0);
            float blow = 20 - health;
            check(hit, "a zombie hits on " + level + ": " + blow);
            dumpLines.add("hit " + level + " " + blow);
            command("difficulty peaceful");
            check(until(3000, () -> entities.values().stream().noneMatch(e -> e.type() == EntityType.ZOMBIE)), "peaceful takes the zombie away");
        }
        feature("hunger");
        command("difficulty normal");
        give("instant_health 1 4");
        check(until(3000, () -> health == 20), "healed to " + health);
        give("hunger 60 255");
        check(hungry(15000, 0), "the hunger effect empties the food bar: " + food);
        check(until(9000, () -> health < 20), "an empty stomach hurts");
        dumpLines.add("starve " + (20 - health));
        command("effect clear " + NAME);
        command("difficulty peaceful");
        check(until(5000, () -> food >= 6), "peaceful fills the food bar again: " + food);
        dumpLines.add("fed peaceful " + (food >= 6));

        feature("fire");
        command("difficulty normal");
        give("instant_health 1 4");
        check(until(3000, () -> health == 20), "healed to " + health);
        int fx = origin.getX() + 3, fy = origin.getY(), fz = origin.getZ() + 3;
        command("setblock " + fx + " " + fy + " " + fz + " minecraft:fire");
        command("tp " + NAME + " " + (fx + 0.5) + " " + fy + " " + (fz + 0.5));
        check(until(3000, () -> health < 20), "fire burns");
        dumpLines.add("fire first " + (20 - health));
        pump(1500);
        command("tp " + NAME + " " + (origin.getX() + 0.5) + " " + fy + " " + (origin.getZ() + 0.5));
        pump(700);
        float left = health;
        check(until(3000, () -> health < left), "still alight after stepping out: " + left + " -> " + health);
        dumpLines.add("fire after-leaving " + (left - health));
        // Water in a hole in the stage: walking into it puts the player out.
        command("setblock " + (fx - 6) + " " + (fy - 2) + " " + fz + " minecraft:stone");
        command("setblock " + (fx - 6) + " " + (fy - 1) + " " + fz + " minecraft:water");
        command("tp " + NAME + " " + (fx - 5.5) + " " + (fy - 1) + " " + (fz + 0.5));
        pump(700);
        float wet = health;
        pump(1500);
        check(health >= wet, "water puts the fire out: " + wet + " -> " + health);
        dumpLines.add("fire in-water " + (health >= wet));
        command("difficulty peaceful");
        check(until(20000, () -> health == 20), "healed to " + health);
        command("difficulty normal");
        command("setblock " + fx + " " + (fy - 2) + " " + fz + " minecraft:stone");
        command("setblock " + fx + " " + (fy - 1) + " " + fz + " minecraft:lava");
        command("tp " + NAME + " " + (fx + 0.5) + " " + (fy - 1) + " " + (fz + 0.5));
        check(until(3000, () -> health < 20), "lava burns");
        dumpLines.add("lava first " + (20 - health));
        command("tp " + NAME + " " + (fx - 5.5) + " " + (fy - 1) + " " + (fz + 0.5));
    }

    static void give(String effect) throws Exception {
        String said = command("effect give " + NAME + " minecraft:" + effect).trim();
        check(said.startsWith("Applied effect"), "/effect answers: " + said);
    }

    static void gearSession() throws Exception {
        command("gamemode survival " + NAME);
        command("clear " + NAME);
        pump(500);
        int px = (int) Math.floor(x), py = (int) Math.floor(y + 0.1), pz = (int) Math.floor(z);
        command("fill " + (px - 4) + " " + py + " " + (pz - 6) + " " + (px + 4) + " " + (py + 3) + " " + (pz + 3) + " minecraft:air");
        command("fill " + (px - 4) + " " + (py - 1) + " " + (pz - 6) + " " + (px + 4) + " " + (py - 1) + " " + (pz + 3) + " minecraft:stone");
        command("tp " + NAME + " " + (px + 0.5) + " " + py + " " + (pz + 0.5));
        pump(1000);
        onGround = true;
        vy = 0;
        for (int i = 0; i < 10; i++) tick(0, 0, false);

        feature("armour");
        // Armour goes on by use, takes its share of a hit and wears by a quarter of it.
        command("give " + NAME + " minecraft:iron_chestplate 1");
        pump(500);
        int plate = hotbarWith(Items.IRON_CHESTPLATE);
        check(plate >= 0, "the chestplate is in the hotbar");
        if (plate >= 0) {
            hold(plate);
            play(new ServerboundUseItemPacket(InteractionHand.MAIN_HAND, ++sequence, (float) yaw, 0));
            check(until(3000, () -> inventory[6].is(Items.IRON_CHESTPLATE) && inventory[36 + heldSlot].isEmpty()), "using it puts it on");
            pump(1000);
            lastBlow = 0;
            command("damage " + NAME + " 10 minecraft:mob_attack");
            check(until(3000, () -> lastBlow > 0), "the blow lands");
            check(Math.abs(lastBlow - 9.52f) < 0.01f, "the plate takes its share: " + lastBlow);
            check(until(3000, () -> inventory[6].getDamageValue() == 2), "the plate wears: " + describe(inventory[6]));
        }

        feature("bow");
        // A drawn bow spends an arrow, which sticks where it lands, comes back to who stands there
        // and hurts what it strikes.
        command("give " + NAME + " minecraft:bow 1");
        command("give " + NAME + " minecraft:arrow 8");
        pump(500);
        int bow = hotbarWith(Items.BOW);
        check(bow >= 0 && arrows() == 8, "a bow and eight arrows: " + arrows());
        if (bow >= 0) {
            hold(bow);
            look((float) yaw, 90);
            draw();
            release();
            check(until(3000, () -> arrows() == 7), "the shot spends an arrow: " + arrows());
            check(until(3000, () -> arrows() == 8), "the arrow at our feet is picked up again: " + arrows());
            check(until(3000, () -> inventory[36 + heldSlot].getDamageValue() == 1), "the bow wears: " + describe(inventory[36 + heldSlot]));

            Set<Integer> herd = new HashSet<>(entities.keySet());
            command("summon minecraft:cow " + x + " " + y + " " + (z - 3));
            java.util.function.Supplier<Integer> newCow = () -> entities.entrySet().stream()
                    .filter(e -> e.getValue().type == EntityType.COW && !herd.contains(e.getKey()))
                    .map(Map.Entry::getKey).findFirst().orElse(-1);
            check(until(3000, () -> newCow.get() >= 0), "a cow is summoned");
            int cowId = newCow.get();
            if (cowId >= 0) {
                pump(1000);
                draw();
                double[] cowAt = entities.get(cowId).at;
                double aimX = cowAt[0] - x, aimY = cowAt[1] + 0.8 - (y + 1.52), aimZ = cowAt[2] - z;
                look((float) -Math.toDegrees(Math.atan2(aimX, aimZ)), (float) -Math.toDegrees(Math.atan2(aimY, Math.hypot(aimX, aimZ))));
                release();
                check(until(3000, () -> damaged.contains(cowId)), "the arrow hurts the cow");
                check(arrows() == 7, "an arrow in a cow does not come back: " + arrows());
            }
        }
        feature("potions");
        potions();
    }

    /** A glass cell two high around the block at x, y, z, so what stands there stays. */
    static void pen(int x, int y, int z) throws Exception {
        for (int[] side : new int[][] {{-1, 0}, {1, 0}, {0, -1}, {0, 1}}) {
            command("fill " + (x + side[0]) + " " + y + " " + (z + side[1]) + " " + (x + side[0]) + " " + (y + 1) + " " + (z + side[1]) + " minecraft:glass");
        }
    }

    static int summon(EntityType<?> type, double sx, double sy, double sz) throws Exception {
        Set<Integer> before = new HashSet<>(entities.keySet());
        command("summon " + BuiltInRegistries.ENTITY_TYPE.getKey(type) + " " + sx + " " + sy + " " + sz);
        java.util.function.Supplier<Integer> fresh = () -> entities.entrySet().stream()
                .filter(e -> e.getValue().type == type && !before.contains(e.getKey()))
                .map(Map.Entry::getKey).findFirst().orElse(-1);
        check(until(3000, () -> fresh.get() >= 0), "summoned " + type);
        return fresh.get();
    }

    static void splash(String potion) throws Exception {
        command("clear " + NAME);
        pump(200);
        yaw = 180;
        use("splash_potion[minecraft:potion_contents={potion:\"minecraft:" + potion + "\"}]", Items.SPLASH_POTION);
    }

    static void heal() throws Exception {
        give("instant_health 1 4");
        check(until(3000, () -> health == 20), "healed to " + health);
    }

    /** How hard the next blow lands, healed before and after so that none of them kills. */
    static String nextBlow() throws Exception {
        // Healed right after a blow, a second before the next, so that one is always taken in full health.
        check(blow(4000, () -> lastBlow > 0), "the zombie is hitting");
        give("instant_health 1 4");
        awaitBlow();
        check(blow(4000, () -> lastBlow > 0), "a blow lands");
        String hard = String.format(Locale.ROOT, "%.1f", lastBlow);
        give("instant_health 1 4");
        awaitBlow();
        return hard;
    }

    /** Potions on mobs: what ticks, what the undead shrug off, and what it does to their blows. */
    static void mobsSession() throws Exception {
        stage(false);
        command("gamerule doMobSpawning false");
        command("difficulty normal");
        command("time set 18000");
        int px = (int) Math.floor(x), py = (int) Math.floor(y + 0.1), pz = (int) Math.floor(z);
        pen(px + 2, py, pz);
        int cow = summon(EntityType.COW, px + 2.5, py, pz + 0.5);
        if (cow < 0) return;
        splash("strong_poison");
        check(until(9000, () -> healths.getOrDefault(cow, 10f) <= 1), "poison wears a cow down: " + healths.get(cow));
        pump(1000);
        dumpLines.add("mob cow poisoned " + healths.get(cow));
        check(swirls.getOrDefault(cow, 0) > 0, "the cow shows what it carries: " + swirls.get(cow));
        command("effect clear " + NAME);
        splash("strong_regeneration");
        check(until(12000, () -> healths.getOrDefault(cow, 0f) >= 4), "regeneration mends it: " + healths.get(cow));
        dumpLines.add("mob cow mends " + (healths.get(cow) >= 4));
        command("effect clear " + NAME);
    }

    /** What strength and weakness do to a zombie's blow, and that the undead take no poison. */
    static void blowsSession() throws Exception {
        stage(false);
        command("gamerule doMobSpawning false");
        command("difficulty normal");
        command("time set 18000");
        int px = (int) Math.floor(x), py = (int) Math.floor(y + 0.1), pz = (int) Math.floor(z);
        heal();
        // It may strike at once, so blows count from before it is there and one step runs from here to the first.
        awaitBlow();
        command("summon minecraft:zombie " + (px - 1.5) + " " + (double) py + " " + (pz + 0.5));
        dumpLines.add("mob plain blow " + nextBlow());
        int zombie = entities.entrySet().stream().filter(e -> e.getValue().type() == EntityType.ZOMBIE).map(Map.Entry::getKey).findFirst().orElse(-1);
        if (zombie < 0) return;
        // It goes on hitting meanwhile, so each of these waits for its next blow as well.
        awaitBlow();
        splash("strength");
        burst(() -> swirls.getOrDefault(zombie, 0) == 1);
        check(blow(4000, () -> lastBlow > 0) && swirls.getOrDefault(zombie, 0) == 1, "the zombie is strengthened: " + swirls.get(zombie));
        command("effect clear " + NAME);
        awaitBlow();
        dumpLines.add("mob strong blow " + nextBlow());
        awaitBlow();
        splash("weakness");
        burst(() -> swirls.getOrDefault(zombie, 0) == 2);
        check(blow(4000, () -> lastBlow > 0) && swirls.getOrDefault(zombie, 0) == 2, "and weakened: " + swirls.get(zombie));
        command("effect clear " + NAME);
        awaitBlow();
        dumpLines.add("mob weak blow " + nextBlow());
        give("instant_health 1 4");
        awaitBlow();
        splash("strong_poison");
        burst(() -> effects.containsKey("minecraft:poison"));
        check(blow(4000, () -> lastBlow > 0) && effects.containsKey("minecraft:poison"), "the burst reaches us: " + effects);
        command("effect clear " + NAME);
        awaitBlow();
        pump(1500);
        check(blow(4000, () -> lastBlow > 0) && swirls.getOrDefault(zombie, 0) == 2, "the undead take no poison: " + swirls.get(zombie));
        dumpLines.add("mob zombie poisoned " + healths.getOrDefault(zombie, 20f) + " " + swirls.getOrDefault(zombie, 0));
        command("difficulty peaceful");
        check(until(3000, () -> !entities.containsKey(zombie)), "peaceful takes the zombie away");
    }

    static int cloud() {
        return entities.entrySet().stream().filter(e -> e.getValue().type() == EntityType.AREA_EFFECT_CLOUD)
                .map(Map.Entry::getKey).findFirst().orElse(-1);
    }

    static void linger(String potion) throws Exception {
        command("clear " + NAME);
        pump(300);
        use("lingering_potion[minecraft:potion_contents={potion:\"minecraft:" + potion + "\"}]", Items.LINGERING_POTION);
        check(until(3000, () -> cloud() >= 0), "a cloud is left where it breaks");
    }

    /** A lingering potion's cloud: who it reaches, for how long, and that using it up ends it. */
    static void lingerSession() throws Exception {
        stage(false);
        command("gamerule doMobSpawning false");
        command("difficulty normal");
        heal();
        int px = (int) Math.floor(x), py = (int) Math.floor(y + 0.1), pz = (int) Math.floor(z);
        pen(px + 2, py, pz);
        int cow = summon(EntityType.COW, px + 2.5, py, pz + 0.5);
        if (cow < 0) return;
        command("tp " + NAME + " " + (px + 0.5) + " " + py + " " + (pz + 0.5));
        linger("poison");
        int first = cloud();
        dumpLines.add("linger cloud " + (first >= 0));
        check(until(3000, () -> effects.containsKey("minecraft:poison") && swirls.getOrDefault(cow, 0) > 0),
                "the cloud catches us and the cow: " + effects + " " + swirls.get(cow));
        dumpLines.add("linger caught " + effects.containsKey("minecraft:poison") + " " + (swirls.getOrDefault(cow, 0) > 0));
        int ticks = durations.getOrDefault("minecraft:poison", 0);
        check(ticks > 200 && ticks <= 225, "for a quarter of the bottle's time: " + ticks);
        dumpLines.add("linger quarter " + (ticks > 200 && ticks <= 225));
        check(until(8000, () -> !entities.containsKey(first)), "used up, it goes");
        dumpLines.add("linger used-up " + !entities.containsKey(first));
        command("effect clear " + NAME);
        heal();
        lastBlow = 0;
        linger("harming");
        check(until(3000, () -> lastBlow > 0), "a harming cloud hurts");
        dumpLines.add(String.format(Locale.ROOT, "linger harm blow %.1f", lastBlow));
        command("tp " + NAME + " " + (px - 5.5) + " " + py + " " + (pz + 0.5));
        command("difficulty peaceful");
    }

    static void useMain() throws Exception {
        play(new ServerboundUseItemPacket(InteractionHand.MAIN_HAND, ++sequence, (float) yaw, (float) pitch));
    }

    /** A crossbow: it winds, holds its arrow, looses it on the next use and is kept across it. */
    static void crossbowSession() throws Exception {
        stage(false);
        command("gamerule doMobSpawning false");
        command("difficulty normal");
        heal();
        int px = (int) Math.floor(x), py = (int) Math.floor(y + 0.1), pz = (int) Math.floor(z);
        int cow = summon(EntityType.COW, px + 0.5, py, pz - 2.5);
        if (cow < 0) return;
        command("tp " + NAME + " " + (px + 0.5) + " " + py + " " + (pz + 0.5));
        command("clear " + NAME);
        pump(300);
        command("give " + NAME + " minecraft:crossbow 1");
        command("give " + NAME + " minecraft:arrow 4");
        check(until(3000, () -> hotbarWith(Items.CROSSBOW) >= 0 && arrows() == 4), "a crossbow and four arrows: " + arrows());
        int slot = hotbarWith(Items.CROSSBOW);
        if (slot < 0) return;
        hold(slot);
        look(180, 90);
        useMain();
        pump(500);
        release();
        pump(500);
        check(arrows() == 4, "let go half wound, it holds nothing: " + arrows());
        dumpLines.add("crossbow half " + arrows() + " " + describe(inventory[36 + slot]));
        useMain();
        pump(1600);
        release();
        check(until(3000, () -> arrows() == 3), "wound, it takes an arrow: " + arrows());
        pump(300);
        dumpLines.add("crossbow loaded " + arrows() + " " + describe(inventory[36 + slot]));
        // At wherever the cow stands now.
        double[] at = entities.get(cow).at;
        double aimX = at[0] - x, aimY = at[1] + 0.8 - (y + 1.52), aimZ = at[2] - z;
        look((float) -Math.toDegrees(Math.atan2(aimX, aimZ)), (float) -Math.toDegrees(Math.atan2(aimY, Math.hypot(aimX, aimZ))));
        useMain();
        check(until(3000, () -> damaged.contains(cow)), "the next use looses it");
        release();
        check(until(3000, () -> inventory[36 + slot].getDamageValue() == 1), "and wears it: " + describe(inventory[36 + slot]));
        dumpLines.add("crossbow shot " + damaged.contains(cow) + " " + describe(inventory[36 + slot]));
        command("difficulty peaceful");
    }

    static void aimAt(int entity) throws Exception {
        double[] at = entities.get(entity).at;
        double aimX = at[0] - x, aimY = at[1] + 0.8 - (y + 1.52), aimZ = at[2] - z;
        look((float) -Math.toDegrees(Math.atan2(aimX, aimZ)), (float) -Math.toDegrees(Math.atan2(aimY, Math.hypot(aimX, aimZ))));
    }

    /** A thrown trident: it strikes, is picked up again, and with Loyalty flies home. */
    static void tridentSession() throws Exception {
        stage(false);
        command("gamerule doMobSpawning false");
        command("difficulty normal");
        heal();
        int px = (int) Math.floor(x), py = (int) Math.floor(y + 0.1), pz = (int) Math.floor(z);
        command("clear " + NAME);
        pump(300);
        command("give " + NAME + " minecraft:trident 1");
        check(until(3000, () -> hotbarWith(Items.TRIDENT) >= 0), "given a trident");
        int slot = hotbarWith(Items.TRIDENT);
        if (slot < 0) return;
        hold(slot);
        look(180, 90);
        useMain();
        pump(200);
        release();
        pump(500);
        check(hotbarWith(Items.TRIDENT) >= 0, "let go at once, it stays in hand");
        dumpLines.add("trident early " + (hotbarWith(Items.TRIDENT) >= 0));
        useMain();
        pump(800);
        release();
        check(until(3000, () -> hotbarWith(Items.TRIDENT) < 0), "thrown, it leaves the hand");
        check(until(5000, () -> hotbarWith(Items.TRIDENT) >= 0), "and at our feet is picked up again");
        pump(300);
        dumpLines.add("trident back " + describe(inventory[36 + Math.max(0, hotbarWith(Items.TRIDENT))]));

        int cow = summon(EntityType.COW, px + 0.5, py, pz - 2.5);
        if (cow < 0) return;
        command("clear " + NAME);
        pump(300);
        command("give " + NAME + " minecraft:trident[minecraft:enchantments={levels:{\"minecraft:loyalty\":3}}] 1");
        check(until(3000, () -> hotbarWith(Items.TRIDENT) >= 0), "given a loyal trident");
        int loyal = hotbarWith(Items.TRIDENT);
        if (loyal < 0) return;
        hold(loyal);
        pump(500);
        useMain();
        pump(800);
        aimAt(cow);
        release();
        check(until(3000, () -> damaged.contains(cow)), "it strikes the cow");
        check(until(1000, () -> healths.getOrDefault(cow, 10f) < 10), "for eight: " + healths.get(cow));
        dumpLines.add("trident struck " + damaged.contains(cow) + " " + healths.getOrDefault(cow, 10f));
        check(until(8000, () -> hotbarWith(Items.TRIDENT) >= 0), "and flies home");
        pump(300);
        dumpLines.add("trident loyal " + describe(inventory[36 + Math.max(0, hotbarWith(Items.TRIDENT))]));
        command("difficulty peaceful");
    }

    /** The swap-hands key, until the other hand holds what `item` names. */
    static void swapHands(net.minecraft.world.item.Item item) throws Exception {
        play(new ServerboundPlayerActionPacket(ServerboundPlayerActionPacket.Action.SWAP_ITEM_WITH_OFFHAND, BlockPos.ZERO, Direction.DOWN));
        check(until(3000, () -> inventory[45].is(item)), "swapping hands puts it in the other hand: " + describe(inventory[45]));
    }

    /** A shield in the other hand: what it stops from the front, what it wears, and what gets past. */
    static void shieldSession() throws Exception {
        stage(false);
        command("gamerule doMobSpawning false");
        command("difficulty normal");
        command("time set 18000");
        command("clear " + NAME);
        heal();
        command("give " + NAME + " minecraft:shield 1");
        check(until(3000, () -> hotbarWith(Items.SHIELD) >= 0), "given a shield");
        hold(Math.max(0, hotbarWith(Items.SHIELD)));
        swapHands(Items.SHIELD);
        dumpLines.add("shield offhand " + describe(inventory[45]));
        // West of us, which yaw 90 faces.
        look(90, 0);
        play(new ServerboundUseItemPacket(InteractionHand.OFF_HAND, ++sequence, (float) yaw, (float) pitch));
        // A shield is not up until it has been held for a moment.
        pump(500);
        awaitBlow();
        int zombie = summon(EntityType.ZOMBIE, x - 1.5, y, z);
        if (zombie < 0) return;
        check(blow(6000, () -> inventory[45].getDamageValue() > 0), "a blow lands on the shield: " + describe(inventory[45]));
        dumpLines.add("shield wears by-four " + (inventory[45].getDamageValue() % 4 == 0));
        dumpLines.add("shield health kept " + (health == 20));
        // Turned away, the zombie is behind the shield.
        awaitBlow();
        look(-90, 0);
        check(blow(4000, () -> lastBlow > 0), "a blow from behind gets past");
        dumpLines.add(String.format(Locale.ROOT, "shield behind blow %.1f", lastBlow));
        // Lowered, it stops nothing from the front either.
        look(90, 0);
        release();
        give("instant_health 1 4");
        awaitBlow();
        check(blow(4000, () -> lastBlow > 0), "a lowered shield stops nothing");
        dumpLines.add(String.format(Locale.ROOT, "shield lowered blow %.1f", lastBlow));
        swapHands(Items.AIR);
        check(hotbarWith(Items.SHIELD) >= 0, "swapping back puts it in the hotbar");
        dumpLines.add("shield swapped-back " + (hotbarWith(Items.SHIELD) >= 0));
        command("difficulty peaceful");
    }

    /** Puts `count` of `item` in the other hand, the rest of the inventory emptied first. */
    static boolean offhand(String item, net.minecraft.world.item.Item as, int count) throws Exception {
        command("clear " + NAME);
        pump(300);
        command("give " + NAME + " minecraft:" + item + " " + count);
        check(until(3000, () -> hotbarWith(as) >= 0), "given " + item);
        int slot = hotbarWith(as);
        if (slot < 0) return false;
        hold(slot);
        swapHands(as);
        return true;
    }

    static void useOffhand() throws Exception {
        play(new ServerboundUseItemPacket(InteractionHand.OFF_HAND, ++sequence, (float) yaw, (float) pitch));
    }

    /** What the other hand does beyond a shield: places, eats, throws, drinks and shoots. */
    static void handsSession() throws Exception {
        stage(false);
        command("gamerule doMobSpawning false");
        command("difficulty normal");
        heal();
        int px = (int) Math.floor(x), py = (int) Math.floor(y + 0.1), pz = (int) Math.floor(z);

        if (offhand("torch", Items.TORCH, 4)) {
            BlockPos floor = new BlockPos(px + 1, py - 1, pz);
            var hit = Vec3.atCenterOf(floor).add(0, 0.5, 0);
            play(new ServerboundUseItemOnPacket(InteractionHand.OFF_HAND, new BlockHitResult(hit, Direction.UP, floor, false), ++sequence));
            check(until(3000, () -> block(floor.above()).is(Blocks.TORCH) && inventory[45].getCount() == 3), "the other hand places a torch: " + describe(inventory[45]));
            dumpLines.add("hand placed " + describe(block(floor.above())) + " " + inventory[45].getCount());
        }

        give("hunger 60 255");
        check(hungry(20000, 14), "hungry: " + food);
        command("effect clear " + NAME);
        pump(500);
        if (offhand("bread", Items.BREAD, 2)) {
            look((float) yaw, 0);
            useOffhand();
            pump(400);
            release();
            pump(1500);
            check(inventory[45].getCount() == 2, "a bite let go of early eats nothing: " + describe(inventory[45]));
            dumpLines.add("hand stopped-early " + inventory[45].getCount());
            int before = food;
            useOffhand();
            check(!until(800, () -> inventory[45].getCount() == 1), "eating takes a moment");
            check(until(3000, () -> inventory[45].getCount() == 1 && food > before), "then fills the bar: " + before + " -> " + food);
            release();
            dumpLines.add("hand ate " + (food - before) + " " + inventory[45].getCount());
        }

        if (offhand("splash_potion[minecraft:potion_contents={potion:\"minecraft:weakness\"}]", Items.SPLASH_POTION, 1)) {
            look((float) yaw, 90);
            useOffhand();
            check(until(3000, () -> effects.containsKey("minecraft:weakness") && inventory[45].isEmpty()), "thrown from the other hand: " + effects);
            dumpLines.add("hand threw " + effects.containsKey("minecraft:weakness") + " " + inventory[45].isEmpty());
        }

        if (offhand("milk_bucket", Items.MILK_BUCKET, 1)) {
            useOffhand();
            check(until(4000, () -> effects.isEmpty() && inventory[45].is(Items.BUCKET)), "drunk from the other hand: " + describe(inventory[45]));
            release();
            dumpLines.add("hand drank " + effects.isEmpty() + " " + describe(inventory[45]));
        }

        if (offhand("bow", Items.BOW, 1)) {
            command("give " + NAME + " minecraft:arrow 2");
            check(until(3000, () -> arrows() == 2), "two arrows: " + arrows());
            look((float) yaw, 0);
            useOffhand();
            pump(1500);
            release();
            check(until(3000, () -> arrows() == 1 && inventory[45].getDamageValue() == 1), "shot from the other hand: " + arrows() + " " + describe(inventory[45]));
            dumpLines.add("hand shot " + arrows() + " " + inventory[45].getDamageValue());
        }
        command("difficulty peaceful");
    }

    /** Drinks or throws whatever potion `item` names, from the hotbar, looking at our feet. */
    static boolean use(String item, net.minecraft.world.item.Item as) throws Exception {
        command("give " + NAME + " minecraft:" + item + " 1");
        check(until(3000, () -> hotbarWith(as) >= 0), "given " + item);
        int slot = hotbarWith(as);
        if (slot < 0) return false;
        hold(slot);
        look((float) yaw, 90);
        play(new ServerboundUseItemPacket(InteractionHand.MAIN_HAND, ++sequence, (float) yaw, (float) pitch));
        return true;
    }

    static void potions() throws Exception {
        command("clear " + NAME);
        pump(2000);
        lastBlow = 0;
        if (use("splash_potion[minecraft:potion_contents={potion:\"minecraft:harming\"}]", Items.SPLASH_POTION)) {
            check(until(3000, () -> lastBlow > 0), "a splash of harming hurts");
            // A throw scatters, so where the bottle breaks is chance.
            check(lastBlow > 0, "by what reaches from where the bottle broke: " + lastBlow);
            dumpLines.add("harm in-reach " + (lastBlow > 0));
            check(until(3000, () -> splashes.size() == 1), "the burst is told: " + splashes);
            check(inventory[36 + heldSlot].isEmpty(), "the bottle is thrown");
        }
        if (use("splash_potion[minecraft:potion_contents={potion:\"minecraft:swiftness\"}]", Items.SPLASH_POTION)) {
            check(until(3000, () -> effects.containsKey("minecraft:speed")), "a splash of swiftness quickens: " + effects);
        }
        if (use("potion[minecraft:potion_contents={potion:\"minecraft:strong_regeneration\"}]", Items.POTION)) {
            check(!until(800, () -> effects.containsKey("minecraft:regeneration")), "drinking takes a moment");
            check(until(3000, () -> effects.getOrDefault("minecraft:regeneration", -1) == 1), "drunk, it heals over time: " + effects);
            check(until(2000, () -> inventory[36 + heldSlot].is(Items.GLASS_BOTTLE)), "the bottle is left: " + describe(inventory[36 + heldSlot]));
        }
        command("clear " + NAME);
        pump(300);
        if (use("milk_bucket", Items.MILK_BUCKET)) {
            check(until(3000, () -> effects.isEmpty()), "milk ends every effect: " + effects);
            check(until(2000, () -> inventory[36 + heldSlot].is(Items.BUCKET)), "the bucket is left: " + describe(inventory[36 + heldSlot]));
        }
        for (String burst : splashes) dumpLines.add("burst " + burst);
    }

    /** Blocks only a village's own templates lay out: its job sites, its beds and its bell. */
    static final List<String> VILLAGE_BLOCKS = List.of("bell", "composter", "barrel", "smoker", "blast_furnace",
            "cartography_table", "fletching_table", "grindstone", "loom", "stonecutter", "smithing_table", "lectern",
            "cauldron", "hay_block", "_bed");

    static Map<String, Integer> villageAround(int vx, int vz) throws Exception {
        command("gamemode creative " + NAME);
        command("tp " + NAME + " " + vx + " 150 " + vz);
        int cx = vx >> 4, cz = vz >> 4;
        check(until(20000, () -> chunks.containsKey(ChunkPos.asLong(cx - 3, cz - 3)) && chunks.containsKey(ChunkPos.asLong(cx + 3, cz + 3))),
                "the ground around the village arrives");
        pump(3000);
        checkBlockEntities();
        var found = new TreeMap<String, Integer>();
        for (int dx = -3; dx <= 3; dx++) {
            for (int dz = -3; dz <= 3; dz++) {
                var sections = chunks.get(ChunkPos.asLong(cx + dx, cz + dz));
                if (sections == null) continue;
                for (var section : sections) {
                    for (int i = 0; i < 4096; i++) {
                        var state = section.getBlockState(i & 15, i >> 8, (i >> 4) & 15);
                        if (state.isAir()) continue;
                        String name = BuiltInRegistries.BLOCK.getKey(state.getBlock()).getPath();
                        for (String kind : VILLAGE_BLOCKS) {
                            if (name.equals(kind) || kind.startsWith("_") && name.endsWith(kind)) found.merge(kind, 1, Integer::sum);
                        }
                    }
                }
            }
        }
        // And who lives there: villagers, their golem, cats and livestock.
        for (Tracked e : entities.values()) {
            int ex = (int) Math.floor(e.at()[0]) >> 4, ez = (int) Math.floor(e.at()[2]) >> 4;
            String kind = BuiltInRegistries.ENTITY_TYPE.getKey(e.type()).getPath();
            if (Math.abs(ex - cx) <= 3 && Math.abs(ez - cz) <= 3 && !kind.equals("item")) found.merge("mob_" + kind, 1, Integer::sum);
        }
        return found;
    }

    /** Finds a plains village far past the stored chunks, so the server itself builds it. */
    static void villageSession() throws Exception {
        command("op " + NAME);
        command("gamemode creative " + NAME);
        command("tp " + NAME + " 20000 150 20000");
        pump(3000);
        chat.clear();
        play(new ServerboundChatCommandPacket("locate structure minecraft:village_plains"));
        check(until(40000, () -> chat.stream().anyMatch(line -> line.contains("village_plains"))), "locate answers: " + chat);
        var at = java.util.regex.Pattern.compile("\\[(-?\\d+), [^,]+, (-?\\d+)\\]")
                .matcher(chat.stream().filter(line -> line.contains("village_plains")).findFirst().orElse(""));
        if (!at.find()) {
            fail("no village position in " + chat);
            return;
        }
        int vx = Integer.parseInt(at.group(1)), vz = Integer.parseInt(at.group(2));
        System.out.println("     village at " + vx + " " + vz);
        dumpLines.add("village " + vx + " " + vz);
        var found = villageAround(vx, vz);
        System.out.println("     " + found);
        check(found.size() >= 4, "the village has its job sites and beds: " + found);
        check(found.containsKey("mob_villager"), "villagers live there: " + found);
        found.forEach((name, n) -> dumpLines.add("count " + name + " " + n));
    }

    /** The same ground again, in whichever server opened the saved world. */
    static void villageVerify(Path dump) throws Exception {
        for (String line : Files.readAllLines(dump.resolveSibling("village-ours.txt"))) {
            if (!line.startsWith("village ")) continue;
            var p = line.split(" ");
            var found = villageAround(Integer.parseInt(p[1]), Integer.parseInt(p[2]));
            dumpLines.add(line);
            found.forEach((name, n) -> dumpLines.add("count " + name + " " + n));
        }
    }

    /**
     * The stone stage every everyday session builds on; {@code roam} also checks streaming, walking,
     * sprinting and jumping on the way there.
     */
    static BlockPos stage(boolean roam) throws Exception {
        command("gamemode survival " + NAME);
        command("time set 1000");
        pump(1000);
        for (int i = 0; i < 20; i++) tick(0, 0, false);
        command("fill -28 149 -8 24 149 12 minecraft:stone");
        int loaded = chunks.size(), before = corrections;
        if (roam) {
            // Real terrain first: far enough that chunks must stream in.
            double wx = x, wz = z;
            command("tp " + NAME + " " + (wx + 160) + " 200 " + wz);
            check(until(8000, () -> Math.abs(x - wx - 160) < 1 && chunks.containsKey(ChunkPos.asLong((int) Math.floor(x) >> 4, (int) Math.floor(z) >> 4))),
                    "teleport 160 blocks streams new chunks");
            pump(1500);
            checkBlockEntities();
        }
        // Only the walking round starts further off; the others stand where it ends.
        command("tp " + NAME + (roam ? " -23.5 150 0.5" : " -9.5 150 0.5"));
        pump(roam ? 2500 : 600);
        onGround = true;
        vy = 0;
        for (int i = 0; i < 20; i++) tick(0, 0, false);
        check(block(new BlockPos(0, 149, 0)).is(Blocks.STONE), "/fill lays the stage: " + describe(block(new BlockPos(0, 149, 0))));
        if (roam) {
            double sx = x, sz = z;
            before = corrections;
            look(-90, 0);
            walkTo(sx + 40, sz, 0.2158, 260);
            walkTo(sx + 40, sz + 8, 0.2158, 80);
            System.out.printf("     walked to %.1f %.1f %.1f%n", x, y, z);
            check(Math.abs(x - sx - 40) < 2 && Math.abs(y - 150) < 0.1, "walk 40 blocks");
            raw(0x25, playerId, 3, 0); // start sprinting
            walkTo(sx, sz, 0.2806, 200);
            raw(0x25, playerId, 4, 0);
            check(Math.hypot(x - sx, z - sz) < 2, "sprint back");
            double base = y, peak = y;
            for (int i = 0; i < 36; i++) {
                tick(0, 0, i % 12 == 0);
                peak = Math.max(peak, y);
            }
            for (int i = 0; i < 12; i++) tick(0, 0, false);
            check(peak - base > 1.0 && Math.abs(y - base) < 0.01, "jump three times");
            check(corrections == before, "no position corrections while walking, sprinting and jumping (" + (corrections - before) + ")");
            System.out.println("     chunks held on join / now: " + loaded + " / " + chunks.size());
        }
        walkTo(-9.5, 0.5, 0.2158, 120);
        BlockPos origin = BlockPos.containing(x, y + 0.1, z);
        dumpLines.add("origin " + origin.getX() + " " + origin.getY() + " " + origin.getZ());
        return origin;
    }

    /** Stands where the chest and furnace are both in reach, which is where the rejoin starts, and dumps. */
    static void finish(BlockPos origin) throws Exception {
        walkTo(origin.getX() + 2.5, origin.getZ() - 0.5, 0.2158, 120);
        for (int i = 0; i < 10; i++) tick(0, 0, false);
        dumpLines.add(String.format(Locale.ROOT, "position %.1f %.1f %.1f", x, y, z));
        dumpInventory();
        dumpBox(origin);
        dumpContainers(origin);
    }

    static void dumpContainers(BlockPos origin) throws Exception {
        for (var e : entities.values()) {
            if (e.type() != EntityType.ARROW && e.type() != EntityType.TRIDENT) continue;
            var at = e.at();
            dumpLines.add(String.format(Locale.ROOT, (e.type() == EntityType.ARROW ? "arrow" : "trident") + " %.1f %.1f %.1f", at[0] - origin.getX(), at[1] - origin.getY(), at[2] - origin.getZ()));
        }
        for (var e : entities.entrySet()) {
            if (e.getValue().type() == EntityType.COW && swirls.getOrDefault(e.getKey(), 0) > 0) dumpLines.add("cow weakened " + swirls.get(e.getKey()));
        }
        BlockPos chest = floorAt(origin, 2, 0), furnace = floorAt(origin, 4, 0);
        if (block(chest).is(Blocks.CHEST) && open(chest, MenuType.GENERIC_9x3)) {
            dumpWindow("chest", 27);
            closeWindow();
        }
        if (block(furnace).is(Blocks.FURNACE) && open(furnace, MenuType.FURNACE)) {
            dumpWindow("furnace", 3);
            closeWindow();
        }
        BlockPos lectern = floorAt(origin, 6, -2);
        if (block(lectern).is(Blocks.LECTERN)) dumpLectern(lectern);
    }

    /** Reach, placing, breaking and picking up, the inventory and a chest. */
    static void playSession() throws Exception {
        BlockPos origin = stage(false);
        for (String give : new String[] {"iron_pickaxe 1", "dirt 16", "oak_planks 32", "chest 1", "cobblestone 32"}) {
            command("give " + NAME + " minecraft:" + give);
        }
        pump(800);
        for (var item : new net.minecraft.world.item.Item[] {Items.IRON_PICKAXE, Items.DIRT, Items.OAK_PLANKS, Items.CHEST}) {
            check(hotbarWith(item) >= 0, "/give " + BuiltInRegistries.ITEM.getKey(item).getPath() + " shows in the hotbar");
        }

        // Reach is stock's: the eye within 5.5 blocks of the clicked block's cube.
        BlockPos near = floorAt(origin, 0, -5), far = floorAt(origin, 8, 0);
        hold(hotbarWith(Items.COBBLESTONE));
        useOn(far, Direction.UP);
        check(block(far.above()).isAir(), "a click 7.5 blocks away places nothing: " + describe(block(far.above())));
        useOn(near, Direction.UP);
        check(block(near.above()).is(Blocks.COBBLESTONE), "a click 4.8 blocks away places: " + describe(block(near.above())));

        // Each block is placed, broken, walked over to pick up and counted back.
        record Dug(net.minecraft.world.item.Item item, boolean pickaxe, int dz) {}
        for (var dug : new Dug[] {new Dug(Items.DIRT, false, 2), new Dug(Items.OAK_PLANKS, false, -2),
                new Dug(Items.COBBLESTONE, true, 4)}) {
            BlockPos at = floorAt(origin, -2, dug.dz);
            int had = count(dug.item);
            if (!place(dug.item, at)) continue;
            hold(dug.pickaxe ? hotbarWith(Items.IRON_PICKAXE) : 8);
            dig(at.above(), BuiltInRegistries.ITEM.getKey(dug.item).getPath() + (dug.pickaxe ? " with a pickaxe" : " by hand"));
            double bx = x, bz = z;
            walkTo(at.getX() + 0.5, at.getZ() + 0.5, 0.2158, 60);
            boolean back = until(3000, () -> count(dug.item) == had);
            check(back, "its drop is picked up (" + count(dug.item) + " of " + had + ")");
            walkTo(bx, bz, 0.2158, 60);
        }
        // Leave blocks standing for the restart, one of them put into short grass, which it replaces.
        place(Items.DIRT, floorAt(origin, -1, -2));
        BlockPos sod = origin.offset(-2, -1, 0);
        command("fill " + sod.getX() + " " + sod.getY() + " " + sod.getZ() + " " + sod.getX() + " " + sod.getY() + " " + sod.getZ() + " minecraft:grass_block");
        command("fill " + sod.getX() + " " + (sod.getY() + 1) + " " + sod.getZ() + " " + sod.getX() + " " + (sod.getY() + 1) + " " + sod.getZ() + " minecraft:short_grass");
        pump(300);
        hold(hotbarWith(Items.COBBLESTONE));
        useOn(sod.above(), Direction.UP);
        check(block(sod.above()).is(Blocks.COBBLESTONE), "placing on short grass replaces it: " + describe(block(sod.above())));

        // Overflow past the nine hotbar slots goes to main storage.
        command("give " + NAME + " minecraft:crafting_table 1");
        command("give " + NAME + " minecraft:furnace 1");
        command("give " + NAME + " minecraft:raw_iron 1");
        command("give " + NAME + " minecraft:coal 2");
        command("give " + NAME + " minecraft:diamond_sword 1");
        command("give " + NAME + " minecraft:lapis_lazuli 8");
        pump(800);
        System.out.println("     inventory after the gifts: " + Arrays.stream(inventory).filter(i -> !i.isEmpty()).map(StockClient::describe).toList());
        check(hotbarWith(Items.DIAMOND_SWORD) < 0 && Arrays.stream(inventory).anyMatch(i -> i.is(Items.DIAMOND_SWORD)), "/give past the hotbar reaches main storage");

        BlockPos chest = floorAt(origin, 2, 0).above();
        beside(chest);
        if (place(Items.CHEST, chest.below()) && open(chest, MenuType.GENERIC_9x3)) {
            move(Items.COBBLESTONE, 4);
            closeWindow();
            if (open(chest, MenuType.GENERIC_9x3)) check(window.slots[4].is(Items.COBBLESTONE), "chest keeps its stack on reopen: " + describe(window.slots[4]));
            closeWindow();
        }

        // An item that lands in main storage while a window is open shows in that window.
        if (open(chest, MenuType.GENERIC_9x3)) {
            command("give " + NAME + " minecraft:gold_ingot 3");
            pump(800);
            check(inPlayerPart(Items.GOLD_INGOT) >= 0, "an item given while the chest is open shows in the window");
            closeWindow();
        }

        finish(origin);
    }

    static void set(BlockPos at, String state) throws Exception {
        command("setblock " + at.getX() + " " + at.getY() + " " + at.getZ() + " minecraft:" + state);
    }

    /** The strength in the wire at {@code at}, noted for the comparison. */
    static void wire(String row, BlockPos at, int want) throws Exception {
        var state = block(at);
        int got = state.is(Blocks.REDSTONE_WIRE) ? state.getValue(net.minecraft.world.level.block.RedStoneWireBlock.POWER) : -1;
        dumpLines.add("comparator " + row + " " + got);
        check(got == want, row + " puts " + want + " into its wire: " + got);
    }

    /** Comparators reading blocks and a chest, a subtraction, and which way a placed repeater sends. */
    static void comparatorSession() throws Exception {
        BlockPos o = stage(false);
        command("gamerule randomTickSpeed 0");
        String[][] rows = {{"composter[level=5]", "composter", "5"}, {"cake[bites=2]", "cake", "10"}};
        for (int r = 0; r < rows.length; r++) {
            BlockPos at = o.offset(3, 0, -6 + 2 * r);
            set(at, rows[r][0]);
            set(at.east(), "comparator[facing=west]");
            set(at.east(2), "redstone_wire");
        }
        BlockPos through = o.offset(3, 0, -2);
        set(through, "composter[level=3]");
        set(through.east(), "stone");
        set(through.east(2), "comparator[facing=west]");
        set(through.east(3), "redstone_wire");

        BlockPos back = o.offset(3, 0, 6);
        set(back.east().north(3), "composter[level=5]");
        set(back.east().north(2), "comparator[facing=north]");
        set(back.east().north(), "redstone_wire");
        set(back, "redstone_block");
        set(back.east(), "comparator[facing=west]");
        set(back.east(2), "redstone_wire");
        pump(1500);
        wire("composter", o.offset(5, 0, -6), 5);
        wire("cake", o.offset(5, 0, -4), 10);
        wire("through-stone", through.east(3), 3);
        wire("compare", back.east(2), 15);
        command("clear " + NAME);
        pump(300);
        walkTo(back.getX() + 1.5, back.getZ() + 2.5, 0.2158, 120);
        hold(8);
        useOn(back.east(), Direction.UP);
        pump(800);
        wire("subtract", back.east(2), 10);

        BlockPos chest = o.offset(3, 0, 2);
        set(chest, "chest");
        set(chest.east(), "comparator[facing=west]");
        set(chest.east(2), "redstone_wire");
        pump(800);
        wire("empty-chest", chest.east(2), 0);
        command("give " + NAME + " minecraft:cobblestone 256");
        pump(500);
        beside(chest);
        if (open(chest, MenuType.GENERIC_9x3)) {
            for (int i = 0; i < 4; i++) move(Items.COBBLESTONE, i);
            closeWindow();
        }
        pump(800);
        wire("four-stacks", chest.east(2), 3);

        // A repeater a player places sends away from them.
        command("give " + NAME + " minecraft:repeater 1");
        pump(500);
        BlockPos spot = o.offset(8, 0, 2);
        walkTo(spot.getX() + 0.5, spot.getZ() + 2.5, 0.2158, 160);
        look(180, 45);
        if (place(Items.REPEATER, spot.below())) {
            set(spot.north(), "redstone_wire");
            set(spot.south(), "redstone_block");
            pump(800);
            wire("repeater", spot.north(), 15);
        }
    }

    /** A chest, a sign, the crafting table and the furnace. */
    static void craftSession() throws Exception {
        BlockPos origin = stage(false);
        for (String give : new String[] {"chest 1", "crafting_table 1", "furnace 1", "oak_planks 32", "raw_iron 1", "coal 2", "cobblestone 32"}) {
            command("give " + NAME + " minecraft:" + give);
        }
        pump(800);
        BlockPos chest = floorAt(origin, 2, 0).above();
        beside(chest);
        if (place(Items.CHEST, chest.below()) && open(chest, MenuType.GENERIC_9x3)) {
            move(Items.COBBLESTONE, 4);
            closeWindow();
            if (open(chest, MenuType.GENERIC_9x3)) check(window.slots[4].is(Items.COBBLESTONE), "chest keeps its stack on reopen: " + describe(window.slots[4]));
            closeWindow();
        }

        command("give " + NAME + " minecraft:oak_sign 1");
        pump(500);
        BlockPos sign = origin.offset(0, 0, 4);
        beside(sign);
        if (place(Items.OAK_SIGN, sign.below())) {
            play(new ServerboundSignUpdatePacket(sign, true, "stock", "client", "", ""));
            pump(500);
            check(String.valueOf(blockEntities.get(sign)).contains("stock"), "sign text comes back: " + blockEntities.get(sign));
        }

        BlockPos table = floorAt(origin, 2, 2).above();
        beside(table);
        if (place(Items.CRAFTING_TABLE, table.below()) && open(table, MenuType.CRAFTING)) {
            int planks = inPlayerPart(Items.OAK_PLANKS);
            if (planks >= 0) {
                click(planks, 0);
                click(1, 1);
                click(4, 1);
                click(planks, 0);
                check(window.slots[0].is(Items.STICK), "two planks offer sticks: " + describe(window.slots[0]));
                if (window.slots[0].is(Items.STICK)) take(0);
            } else {
                fail("no planks for the crafting table");
            }
            closeWindow();
        }

        BlockPos furnace = floorAt(origin, 4, 0).above();
        beside(furnace);
        if (place(Items.FURNACE, furnace.below()) && open(furnace, MenuType.FURNACE)) {
            move(Items.RAW_IRON, 0);
            move(Items.COAL, 1);
            pump(1000);
            check(window.data.getOrDefault(2, 0) > 0, "furnace cook progress is sent");
            check(block(furnace).toString().contains("lit=true"), "furnace lights: " + describe(block(furnace)));
            check(until(14000, () -> window.slots[2].is(Items.IRON_INGOT)), "furnace smelts raw iron: " + describe(window.slots[2]));
            closeWindow();
        }

        finish(origin);
    }

    /** Anvil, enchanting table, and what a named sword keeps. */
    static void smithSession() throws Exception {
        BlockPos origin = stage(false);
        for (String give : new String[] {"chest 1", "anvil 1", "enchanting_table 1", "diamond_sword 1", "lapis_lazuli 8"}) {
            command("give " + NAME + " minecraft:" + give);
        }
        pump(800);
        BlockPos chest = floorAt(origin, 2, 0).above();
        beside(chest);
        check(place(Items.CHEST, chest.below()), "a chest for the sword");
        command("xp add " + NAME + " 30 levels");
        command("xp set " + NAME + " 30 levels");
        BlockPos anvil = floorAt(origin, 4, 2).above();
        beside(anvil);
        if (place(Items.ANVIL, anvil.below()) && open(anvil, MenuType.ANVIL)) {
            if (move(Items.DIAMOND_SWORD, 0)) {
                play(new ServerboundRenameItemPacket("Probe"));
                pump(500);
                check(window.slots[2].is(Items.DIAMOND_SWORD), "anvil offers the renamed sword: " + describe(window.slots[2]));
                if (window.slots[2].is(Items.DIAMOND_SWORD)) take(2);
            }
            closeWindow();
        }

        BlockPos enchanter = floorAt(origin, 6, 0).above();
        beside(enchanter);
        if (place(Items.ENCHANTING_TABLE, enchanter.below()) && open(enchanter, MenuType.ENCHANTMENT)) {
            if (move(Items.DIAMOND_SWORD, 0) && move(Items.LAPIS_LAZULI, 1)) {
                pump(500);
                check(window.data.getOrDefault(0, 0) > 0, "enchanting table offers a level");
                play(new ServerboundContainerButtonClickPacket(window.id, 0));
                pump(800);
                check(window.slots[0].getComponentsPatch().toString().contains("enchantments"), "enchanting applies: " + describe(window.slots[0]));
                take(0);
            }
            closeWindow();
        }

        // The sword keeps its name and enchantments on the ground, in the hand again and in a chest.
        walkTo(origin.getX() + 0.5, origin.getZ() - 3.5, 0.2158, 120);
        int sword = -1;
        for (int i = 36; i < 45; i++) if (made(inventory[i])) sword = i - 36;
        check(sword >= 0, "the named, enchanted sword is in the hotbar: " + Arrays.stream(inventory).filter(i -> i.is(Items.DIAMOND_SWORD)).map(StockClient::describe).toList());
        if (sword >= 0) {
            String kept = describe(inventory[36 + sword]);
            hold(sword);
            look(-90, 0);
            play(new ServerboundPlayerActionPacket(ServerboundPlayerActionPacket.Action.DROP_ITEM, BlockPos.ZERO, Direction.DOWN));
            pump(2500);
            double bx = x, bz = z;
            walkTo(bx + 2, bz, 0.2158, 40);
            walkTo(bx + 4, bz, 0.2158, 40);
            boolean back = until(4000, () -> Arrays.stream(inventory, 9, 45).anyMatch(i -> describe(i).equals(kept)));
            check(back, "it is picked up unchanged: " + kept);
            walkTo(bx, bz, 0.2158, 60);
            beside(chest);
            if (back && open(chest, MenuType.GENERIC_9x3)) {
                int from = -1;
                for (int i = window.slots.length - 36; i < window.slots.length; i++) if (made(window.slots[i])) from = i;
                if (from >= 0) {
                    play(new ServerboundContainerClickPacket(window.id, window.state, from, 0, ClickType.QUICK_MOVE, ItemStack.EMPTY, new Int2ObjectOpenHashMap<>()));
                    pump(400);
                }
                closeWindow();
                if (open(chest, MenuType.GENERIC_9x3)) {
                    check(Arrays.stream(window.slots, 0, 27).anyMatch(i -> describe(i).equals(kept)), "the chest holds it unchanged");
                    closeWindow();
                }
            }
        }

        finish(origin);
    }

    /** A lectern, a villager's trade and a torch. */
    static void booksSession() throws Exception {
        BlockPos origin = stage(false);
        // A cow in a cell, under a potion that has to outlast the restart.
        int bx = origin.getX() - 2, by = origin.getY(), bz = origin.getZ() + 2;
        pen(bx, by, bz);
        int penned = summon(EntityType.COW, bx + 0.5, by, bz + 0.5);
        splash("long_weakness");
        check(until(3000, () -> swirls.getOrDefault(penned, 0) > 0), "the penned cow is weakened");
        command("effect clear " + NAME);
        command("clear " + NAME);
        command("give " + NAME + " minecraft:shield 1");
        check(until(3000, () -> hotbarWith(Items.SHIELD) >= 0), "given a shield");
        hold(Math.max(0, hotbarWith(Items.SHIELD)));
        swapHands(Items.SHIELD);
        // One arrow into the floor, which has to still be there after the restart.
        command("give " + NAME + " minecraft:bow 1");
        command("give " + NAME + " minecraft:arrow 1");
        pump(500);
        hold(Math.max(0, hotbarWith(Items.BOW)));
        // Behind the player, who then walks the other way and never steps on it.
        look(90, 20);
        draw();
        release();
        // Its sound comes a moment after it, and belongs to the same step.
        boolean arrowFlies = until(3000, () -> entities.values().stream().anyMatch(e -> e.type() == EntityType.ARROW));
        pump(100);
        check(arrowFlies, "the arrow flies");
        pump(1500);
        // And a trident beside it, likewise out of the way.
        command("give " + NAME + " minecraft:trident 1");
        check(until(3000, () -> hotbarWith(Items.TRIDENT) >= 0), "given a trident");
        hold(Math.max(0, hotbarWith(Items.TRIDENT)));
        look(60, 20);
        useMain();
        pump(800);
        release();
        boolean tridentFlies = until(3000, () -> entities.values().stream().anyMatch(e -> e.type() == EntityType.TRIDENT));
        pump(100);
        check(tridentFlies, "the trident flies");
        pump(1500);
        // A lectern takes a written-in book, turns its pages, gives it back and keeps it.
        command("give " + NAME + " minecraft:lectern 1");
        command("give " + NAME + " minecraft:writable_book 1");
        pump(500);
        BlockPos lectern = floorAt(origin, 6, -2).above();
        beside(lectern);
        if (place(Items.LECTERN, lectern.below()) && hotbarWith(Items.WRITABLE_BOOK) >= 0) {
            int slot = hotbarWith(Items.WRITABLE_BOOK);
            hold(slot);
            play(new ServerboundEditBookPacket(slot, List.of("one", "two", "three"), Optional.empty()));
            pump(500);
            String book = describe(inventory[36 + slot]);
            useOn(lectern, Direction.UP);
            check(block(lectern).getValue(LecternBlock.HAS_BOOK) && inventory[36 + slot].isEmpty(), "the lectern takes the book: " + describe(block(lectern)));
            if (open(lectern, MenuType.LECTERN)) {
                check(describe(window.slots[0]).equals(book), "it shows the written pages: " + describe(window.slots[0]));
                play(new ServerboundContainerButtonClickPacket(window.id, 2));
                check(until(3000, () -> window != null && window.data.getOrDefault(0, -1) == 1), "the page turns");
                play(new ServerboundContainerButtonClickPacket(window.id, 3));
                check(until(3000, () -> !block(lectern).getValue(LecternBlock.HAS_BOOK)
                        && Arrays.stream(inventory, 9, 45).anyMatch(i -> describe(i).equals(book))), "taking the book gives it back unchanged");
                closeWindow();
            }
            int again = hotbarWith(Items.WRITABLE_BOOK);
            if (again >= 0) {
                hold(again);
                useOn(lectern, Direction.UP);
                if (open(lectern, MenuType.LECTERN)) {
                    play(new ServerboundContainerButtonClickPacket(window.id, 102));
                    check(until(3000, () -> window != null && window.data.getOrDefault(0, -1) == 2), "a page is jumped to");
                    closeWindow();
                }
            }
        }

        // Its offers are written out: left to itself a farmer draws two of three at random, in any order.
        String summoned = command("summon minecraft:villager " + (origin.getX() + 6.5) + " " + origin.getY() + " " + (origin.getZ() + 3.5)
                + " {NoAI:1b,VillagerData:{profession:\"minecraft:farmer\",level:2,type:\"minecraft:plains\"},Offers:{Recipes:["
                + "{buy:{id:\"minecraft:emerald\",count:1},sell:{id:\"minecraft:pumpkin_pie\",count:4},maxUses:12,xp:5,priceMultiplier:0.05f,rewardExp:1b},"
                + "{buy:{id:\"minecraft:pumpkin\",count:6},sell:{id:\"minecraft:emerald\",count:1},maxUses:12,xp:10,priceMultiplier:0.05f,rewardExp:1b}]}}");
        pump(1500);
        var villager = entities.entrySet().stream().filter(e -> e.getValue().type() == EntityType.VILLAGER).map(Map.Entry::getKey).findFirst();
        check(villager.isPresent(), "a villager appears (" + summoned.trim() + ")");
        if (villager.isPresent()) {
            var at = entities.get(villager.get()).at();
            walkTo(at[0] - 2, at[2], 0.2158, 80);
            window = null;
            merchantOffers = -1;
            hold(8);
            raw(0x16, villager.get(), 0, 0, 0); // interact, main hand, not sneaking
            boolean opened = until(3000, () -> window != null && merchantOffers >= 0);
            check(opened && window.type == MenuType.MERCHANT && merchantOffers > 0, "villager trade window with " + merchantOffers + " offers");
            if (opened && offers != null && !offers.isEmpty()) {
                var offer = offers.get(0);
                var cost = offer.getCostA();
                var result = offer.getResult();
                closeWindow();
                command("give " + NAME + " " + BuiltInRegistries.ITEM.getKey(cost.getItem()) + " " + cost.getCount());
                pump(500);
                window = null;
                hold(8);
                raw(0x16, villager.get(), 0, 0, 0);
                if (until(3000, () -> window != null && window.filled)) {
                    play(new ServerboundSelectTradePacket(0));
                    pump(400);
                    if (window.slots[2].isEmpty()) {
                        int from = inPlayerPart(cost.getItem());
                        if (from >= 0) {
                            click(from, 0);
                            click(0, 0);
                        }
                        pump(400);
                    }
                    check(window.slots[2].is(result.getItem()), "trade offers " + describe(result) + " for " + describe(cost) + ": " + describe(window.slots[2]));
                    if (window.slots[2].is(result.getItem())) take(2);
                }
            }
            closeWindow();
        }

        // A torch beside the builds, so the rejoin has block light to compare.
        command("give " + NAME + " minecraft:torch 4");
        pump(400);
        BlockPos lamp = floorAt(origin, 2, -2);
        beside(lamp.above());
        place(Items.TORCH, lamp);

        finish(origin);
    }

    static void dumpLectern(BlockPos at) throws Exception {
        if (!open(at, MenuType.LECTERN)) return;
        pump(300);
        dumpLines.add("lectern 0 " + describe(window.slots[0]));
        dumpLines.add("lectern page " + window.data.getOrDefault(0, -1));
        closeWindow();
    }

    // ---- commands and game rules -------------------------------------------------------------

    static void die() throws Exception {
        command("kill " + NAME);
        check(until(5000, () -> health <= 0), "/kill kills");
        pump(500);
    }

    static void respawn() throws Exception {
        positioned = false;
        play(new ServerboundClientCommandPacket(ServerboundClientCommandPacket.Action.PERFORM_RESPAWN));
        check(until(15000, () -> positioned && health > 0), "respawn");
        pump(1500);
    }

    /** Far from anything the preset world's own start generated. */
    static final int FAR = 2500;

    static void flatSession() throws Exception {
        command("gamemode creative " + NAME);
        command("tp " + NAME + " " + FAR + ".5 -60 " + FAR + ".5");
        check(until(20000, () -> chunks.containsKey(ChunkPos.asLong(FAR >> 4, FAR >> 4))), "a chunk nobody has stored arrives");
        pump(1500);
        if (!dumpLines.isEmpty()) dumpLines.clear();
        for (int dx : new int[] {0, 2, 9}) {
            var column = new StringBuilder();
            for (int dy = -64; dy <= -58; dy++) column.append(describe(block(new BlockPos(FAR + dx, dy, FAR)))).append(' ');
            dumpLines.add("flat " + dx + " " + column.toString().trim());
            System.out.println("     column " + dx + ": " + column);
        }
    }

    /** Puts a block on ground that had no stored chunk, for the next server to find. */
    static void flatBuild() throws Exception {
        flatSession();
        command("setblock " + (FAR + 2) + " -60 " + FAR + " minecraft:gold_block");
        check(until(3000, () -> block(new BlockPos(FAR + 2, -60, FAR)).is(Blocks.GOLD_BLOCK)), "and takes a block");
    }

    static void rulesSession() throws Exception {
        dumpLines.add("login flat " + flat);
        System.out.println("     login flat " + flat);
        command("gamemode survival " + NAME);
        pump(500);
        String at = String.format(Locale.ROOT, "%.1f %.1f %.1f", Math.floor(x) + 0.5, y, Math.floor(z) + 0.5);
        command("tp " + NAME + " " + at + " 90 30");
        check(until(5000, () -> Math.abs(yaw - 90) < 0.5 && Math.abs(pitch - 30) < 0.5), "/tp turns the player: " + yaw + " " + pitch);
        command("tp " + NAME + " " + at);
        pump(500);
        check(Math.abs(yaw - 90) < 0.5 && Math.abs(pitch - 30) < 0.5, "/tp without a rotation keeps it: " + yaw + " " + pitch);
        for (String rule : new String[] {"doFireTick false", "mobGriefing false", "playersSleepingPercentage 50"}) {
            String reply = command("gamerule " + rule);
            String name = rule.split(" ")[0];
            check(reply.contains(name) && command("gamerule " + name).contains(rule.split(" ")[1]), "gamerule " + rule + " is kept: " + reply);
        }
        command("gamerule doDaylightCycle false");
        check(until(3000, () -> daytime < 0), "a stopped clock is told as stopped: " + daytime);
        command("gamerule doDaylightCycle true");
        check(until(3000, () -> daytime >= 0), "and started again: " + daytime);
        // doFireTick is off from above: flint and steel still lights, and nothing burns away.
        BlockPos wool = BlockPos.containing(x + 3, y, z);
        command("setblock " + wool.getX() + " " + wool.getY() + " " + wool.getZ() + " minecraft:white_wool");
        command("give " + NAME + " minecraft:flint_and_steel");
        pump(700);
        hold(Math.max(0, hotbarWith(Items.FLINT_AND_STEEL)));
        useOn(wool, Direction.UP);
        check(until(3000, () -> block(wool.above()).is(Blocks.FIRE)), "flint and steel lights a fire: " + describe(block(wool.above())));
        pump(12000);
        check(block(wool).is(Blocks.WHITE_WOOL) && block(wool.above()).is(Blocks.FIRE),
                "with doFireTick off it burns nothing: " + describe(block(wool)) + " " + describe(block(wool.above())));
        command("gamerule doFireTick true");
        check(until(90000, () -> !block(wool).is(Blocks.WHITE_WOOL)), "with it on the wool burns away");
        command("gamerule doFireTick false");
        BlockPos dirt = BlockPos.containing(x, y, z + 3);
        for (boolean drops : new boolean[] {false, true}) {
            command("gamerule doTileDrops " + drops);
            command("setblock " + dirt.getX() + " " + dirt.getY() + " " + dirt.getZ() + " minecraft:dirt");
            pump(500);
            hold(8);
            long lying = entities.values().stream().filter(e -> e.type() == EntityType.ITEM).count();
            dig(dirt, "dirt with doTileDrops " + drops);
            pump(1500);
            long after = entities.values().stream().filter(e -> e.type() == EntityType.ITEM).count();
            check(drops ? after > lying : after == lying, "doTileDrops " + drops + ": " + (after - lying) + " items");
        }
        command("gamerule keepInventory true");
        command("clear " + NAME);
        command("give " + NAME + " minecraft:diamond 3");
        pump(500);
        die();
        respawn();
        check(count(Items.DIAMOND) == 3, "keepInventory keeps the diamonds: " + count(Items.DIAMOND));
        command("gamerule keepInventory false");
        // Die away from the spawn point, or the drops are underfoot again on respawn.
        command("tp " + NAME + " " + String.format(Locale.ROOT, "%.1f %.1f %.1f", Math.floor(x) + 12.5, y, Math.floor(z) + 0.5));
        pump(1500);
        long before = entities.values().stream().filter(e -> e.type() == EntityType.ITEM).count();
        die();
        check(until(3000, () -> entities.values().stream().filter(e -> e.type() == EntityType.ITEM).count() > before),
                "without it they fall where the player died");
        check(until(3000, () -> lying(x, z).contains("diamond*3") || stacks.values().stream().anyMatch(s -> s.is(Items.DIAMOND))), "and say they are diamonds");
        respawn();
        check(count(Items.DIAMOND) == 0 || until(3000, () -> count(Items.DIAMOND) == 0), "and are gone from the inventory: " + count(Items.DIAMOND));
    }

    /** Rejoin and print what the world holds where the play session left things. */
    static void verifySession(Path dump) throws Exception {
        BlockPos origin = null;
        for (String line : Files.readAllLines(dump.resolveSibling("play.txt"))) {
            if (line.startsWith("origin ")) {
                var p = line.split(" ");
                origin = new BlockPos(Integer.parseInt(p[1]), Integer.parseInt(p[2]), Integer.parseInt(p[3]));
            }
        }
        dumpLines.add("origin " + origin.getX() + " " + origin.getY() + " " + origin.getZ());
        dumpLines.add(String.format(Locale.ROOT, "position %.1f %.1f %.1f", x, y, z));
        pump(500);
        dumpInventory();
        dumpBox(origin);
        dumpLight(origin);
        dumpContainers(origin);
    }

    static void dumpLight(BlockPos origin) {
        for (int dy = -1; dy <= 3; dy++)
            for (int dz = -3; dz <= 5; dz++)
                for (int dx = -3; dx <= 9; dx++) {
                    var p = origin.offset(dx, dy, dz);
                    if (block(p).getLightBlock(EmptyBlockGetter.INSTANCE, p) < 15)
                        dumpLines.add("light " + p.getX() + " " + p.getY() + " " + p.getZ() + " " + lightAt(p));
                }
    }

    // ---- Nether and End --------------------------------------------------------------------

    record Stage(String dimension, String name, int x, int y, int z) {}

    static final Stage[] STAGES = {
        new Stage("minecraft:the_nether", "nether", 296, 90, 8),
        new Stage("minecraft:the_end", "end", 1000, 90, 8),
    };

    static String box(Stage s, int fromX, int fromY, int fromZ, int toX, int toY, int toZ, String block) {
        return "execute in " + s.dimension() + " run fill " + (s.x() + fromX) + " " + (s.y() + fromY) + " " + (s.z() + fromZ)
                + " " + (s.x() + toX) + " " + (s.y() + toY) + " " + (s.z() + toZ) + " " + block;
    }

    /** The dirt lying within 12 blocks of `near`, and any item that does not say what it is. */
    static String lying(double nx, double nz) {
        var out = new ArrayList<String>();
        entities.forEach((id, e) -> {
            if (e.type() != EntityType.ITEM || Math.abs(e.at()[0] - nx) > 12 || Math.abs(e.at()[2] - nz) > 12) return;
            var stack = stacks.get(id);
            if (stack != null && !stack.is(Items.DIRT)) return;
            out.add(stack == null ? "unnamed" : "dirt*" + stack.getCount());
        });
        Collections.sort(out);
        return out.isEmpty() ? "nothing" : String.join(",", out);
    }

    static boolean travel(Stage s) throws Exception {
        window = null;
        command("execute in " + s.dimension() + " run tp " + NAME + " " + (s.x() + 0.5) + " " + s.y() + " " + (s.z() + 0.5));
        boolean there = until(30000, () -> !dimension.hasSkyLight() && Math.abs(x - s.x() - 0.5) < 2
                && chunks.containsKey(ChunkPos.asLong(s.x() >> 4, s.z() >> 4)));
        pump(2500);
        check(there, "travel to the " + s.name() + " (" + chunks.size() + " chunks)");
        return there;
    }

    static void settle() throws Exception {
        onGround = true;
        vy = 0;
        for (int i = 0; i < 10; i++) tick(0, 0, false);
    }

    /** Builds and leaves things in one dimension, where the player is then left for the restart. */
    static void dimsSession(Stage s) throws Exception {
        command("gamemode survival " + NAME);
        command("time set 40000");
        command("weather rain 100000");
        pump(500);
        if (!travel(s)) return;
        // A sealed stone room, so nothing outside flows in and only the torch lights it.
        command(box(s, -9, -2, -9, 9, 5, 9, "minecraft:stone"));
        command(box(s, -8, 0, -8, 8, 4, 8, "minecraft:air"));
        command("execute in " + s.dimension() + " run tp " + NAME + " " + (s.x() + 0.5) + " " + s.y() + " " + (s.z() + 0.5));
        pump(1500);
        settle();
        BlockPos origin = new BlockPos(s.x(), s.y(), s.z());
        check(block(origin.below()).is(Blocks.STONE) && block(origin).isAir(), "the room is built in the " + s.name());
        for (String give : new String[] {"chest 1", "dirt 4", "torch 4", "cobblestone 8"}) command("give " + NAME + " minecraft:" + give);
        pump(600);
        dumpLines.add("origin_" + s.name() + " " + s.x() + " " + s.y() + " " + s.z());
        int before = corrections;
        walkTo(s.x() + 4.5, s.z() + 0.5, 0.2158, 60);
        walkTo(s.x() + 0.5, s.z() + 0.5, 0.2158, 60);
        check(corrections == before, "walking in the " + s.name() + " draws no corrections (" + (corrections - before) + ")");
        BlockPos at = origin.offset(-2, -1, 2);
        int had = count(Items.DIRT);
        if (place(Items.DIRT, at)) {
            hold(8);
            dig(at.above(), "dirt in the " + s.name());
            walkTo(at.getX() + 0.5, at.getZ() + 0.5, 0.2158, 40);
            check(until(3000, () -> count(Items.DIRT) == had), "its drop is picked up in the " + s.name());
            walkTo(s.x() + 0.5, s.z() + 0.5, 0.2158, 40);
        }
        place(Items.TORCH, origin.offset(3, -1, -3));
        BlockPos chest = origin.offset(2, 0, 0);
        if (place(Items.CHEST, chest.below()) && open(chest, MenuType.GENERIC_9x3)) {
            move(Items.COBBLESTONE, 7);
            closeWindow();
            if (open(chest, MenuType.GENERIC_9x3)) {
                check(window.slots[7].is(Items.COBBLESTONE), "the chest in the " + s.name() + " keeps its stack");
                dumpWindow("chest_" + s.name(), 27);
                closeWindow();
            }
        }
        // A drop left lying out of reach, to be found again after the restart.
        BlockPos lose = origin.offset(-3, -1, -3);
        if (place(Items.DIRT, lose)) {
            hold(8);
            dig(lose.above(), "a block to leave behind in the " + s.name());
            pump(1000);
            check(lying(s.x(), s.z()).equals("dirt*1"), "its drop says what it is in the " + s.name() + ": " + lying(s.x(), s.z()));
            dumpLines.add("lying_" + s.name() + " " + lying(s.x(), s.z()));
        }
        dumpBox(origin);
    }

    /** Through a real portal: an obsidian frame on the overworld, lit and stood in. */
    static void portalSession() throws Exception {
        command("gamemode survival " + NAME);
        command("execute in minecraft:overworld run tp " + NAME + " 0.5 152 100.5");
        check(until(15000, () -> dimension.hasSkyLight() && chunks.containsKey(ChunkPos.asLong(0, 100 >> 4))), "travel back to the overworld");
        pump(2500);
        command("fill -4 149 96 6 149 104 minecraft:stone");
        command("fill -4 150 96 6 155 104 minecraft:air");
        command("fill 0 149 98 3 153 98 minecraft:obsidian");
        command("fill 1 150 98 2 152 98 minecraft:air");
        command("tp " + NAME + " 1.5 150 101.5");
        pump(1000);
        settle();
        command("give " + NAME + " minecraft:flint_and_steel");
        pump(500);
        hold(Math.max(0, hotbarWith(Items.FLINT_AND_STEEL)));
        useOn(new BlockPos(1, 149, 98), Direction.UP);
        check(block(new BlockPos(1, 150, 98)).is(Blocks.NETHER_PORTAL), "flint and steel lights a portal: " + describe(block(new BlockPos(1, 150, 98))));
        walkTo(1.5, 98.5, 0.1, 80);
        settle();
        check(until(45000, () -> !dimension.hasSkyLight()), "standing in the portal leads to the Nether");
        for (int i = 0; i < 6; i++) {
            pump(1000);
            settle();
        }
        check(!dimension.hasSkyLight(), "and staying in the one arrived at goes nowhere");
    }

    static void verifyDims(Path dump, Stage s) throws Exception {
        String where = dimension.hasSkyLight() ? "overworld" : dimension.ultraWarm() ? "nether" : "end";
        System.out.println("     logged in to the " + where);
        dumpLines.add(String.format(Locale.ROOT, "login %s %.0f %.0f %.0f", where, x, y, z));
        check(where.equals(s.name()), "the player logs back into the dimension they left");
        check(until(3000, () -> daytime >= 40000), "the clock carries on across the restart: " + daytime);
        command("gamemode survival " + NAME);
        if (!travel(s)) return;
        settle();
        BlockPos origin = new BlockPos(s.x(), s.y(), s.z());
        dumpBox(origin);
        dumpLight(origin);
        checkBlockEntities();
        dumpLines.add("lying_" + s.name() + " " + lying(s.x(), s.z()));
        check(lying(s.x(), s.z()).equals("dirt*1"), "the drop is still lying in the " + s.name() + ": " + lying(s.x(), s.z()));
        if (open(origin.offset(2, 0, 0), MenuType.GENERIC_9x3)) {
            dumpWindow("chest_" + s.name(), 27);
            closeWindow();
        }
        command("execute in minecraft:overworld run tp " + NAME + " 0.5 152 100.5");
        check(until(15000, () -> dimension.hasSkyLight() && raining), "it is still raining in the overworld");
    }

    // ---- two players -----------------------------------------------------------------------

    static void say(String text) throws Exception {
        play(new ServerboundChatPacket(text, java.time.Instant.now(), 0L, null,
                new net.minecraft.network.chat.LastSeenMessages.Update(0, new BitSet())));
    }

    static boolean hear(String text) throws Exception {
        boolean heard = until(30000, () -> chat.stream().anyMatch(line -> line.contains(text)));
        if (!heard) fail("never heard \"" + text + "\"");
        return heard;
    }

    static Map.Entry<Integer, Tracked> otherPlayer() {
        return entities.entrySet().stream().filter(e -> e.getValue().type() == EntityType.PLAYER).findFirst().orElse(null);
    }

    static final BlockPos BUILD = new BlockPos(-5, 150, 2), SHARED = new BlockPos(-7, 150, -2);

    /** The one who builds. */
    static void duoA() throws Exception {
        hear("B is here");
        command("fill -16 149 -8 4 149 10 minecraft:stone");
        command("fill -16 150 -8 4 154 10 minecraft:air");
        command("gamemode survival " + NAME);
        command("gamemode survival StockPal");
        command("tp " + NAME + " -9.5 150 0.5");
        command("tp StockPal -9.5 150 4.5");
        pump(1500);
        settle();
        say("go");
        hear("B is settled");
        check(listed.containsValue("StockPal"), "the other player is in the player list");
        check(otherPlayer() != null, "the other player appears in the world");
        walkTo(-5.5, 0.5, 0.2158, 80);
        say("A walked");
        hear("B saw the walk");
        for (String give : new String[] {"cobblestone 4", "iron_pickaxe 1", "chest 1", "gold_ingot 5"}) command("give " + NAME + " minecraft:" + give);
        pump(800);
        place(Items.COBBLESTONE, BUILD.below());
        say("A placed");
        hear("B saw the block");
        hold(hotbarWith(Items.IRON_PICKAXE));
        dig(BUILD, "cobblestone beside the other player");
        say("A dug");
        hear("B saw it go");
        raw(0x25, playerId, 0, 0); // start sneaking
        pump(300);
        say("A crouched");
        hear("B saw the crouch");
        raw(0x25, playerId, 1, 0);
        pump(300);
        say("A stood");
        hear("B saw that");
        beside(SHARED);
        if (place(Items.CHEST, SHARED.below()) && open(SHARED, MenuType.GENERIC_9x3)) {
            say("A opened");
            hear("B opened");
            move(Items.GOLD_INGOT, 4);
            say("A stored");
            hear("B took it");
            check(until(3000, () -> window.slots[4].isEmpty()), "what the other player takes leaves my open chest: " + describe(window.slots[4]));
            closeWindow();
        }
        var pal = otherPlayer();
        if (pal != null) {
            walkTo(pal.getValue().at()[0], pal.getValue().at()[2] - 1.5, 0.2158, 80);
            raw(0x16, pal.getKey(), 1, 0);
            say("A hit you");
            hear("B felt it");
        }
        // An axe on a raised shield.
        command("give StockPal minecraft:shield 1");
        command("give " + NAME + " minecraft:iron_axe 1");
        command("effect give StockPal minecraft:instant_health 1 4");
        check(until(3000, () -> hotbarWith(Items.IRON_AXE) >= 0), "given an axe");
        hold(Math.max(0, hotbarWith(Items.IRON_AXE)));
        say("A armed you");
        hear("B is guarding");
        pal = otherPlayer();
        if (pal != null) {
            walkTo(pal.getValue().at()[0], pal.getValue().at()[2] - 1.5, 0.2158, 80);
            // The axe is at full strength again.
            pump(1500);
            int before = shoved;
            raw(0x16, pal.getKey(), 1, 0);
            pump(800);
            dumpLines.add("duo chop pushed " + (shoved > before));
        }
        say("A chopped");
        hear("B checked");
        hear("B leaves");
        check(until(8000, () -> otherPlayer() == null && !listed.containsValue("StockPal")), "a player who leaves disappears");
    }

    /** The one who watches, then takes. */
    static void duoB() throws Exception {
        // The other one may still be joining, so keep saying it until answered.
        for (int i = 0; i < 20 && chat.stream().noneMatch(line -> line.equals("go") || line.endsWith("> go")); i++) {
            say("B is here");
            until(2000, () -> chat.stream().anyMatch(line -> line.equals("go") || line.endsWith("> go")));
        }
        hear("go");
        pump(500);
        settle();
        say("B is settled");
        hear("A walked");
        var a = otherPlayer();
        check(a != null && listed.containsValue("StockBot"), "the other player appears and is listed");
        check(a != null && until(3000, () -> Math.abs(a.getValue().at()[0] + 5.5) < 0.4 && Math.abs(a.getValue().at()[2] - 0.5) < 0.4),
                "their walk is seen: " + (a == null ? "nobody" : String.format(Locale.ROOT, "%.2f %.2f", a.getValue().at()[0], a.getValue().at()[2])));
        say("B saw the walk");
        hear("A placed");
        check(until(3000, () -> block(BUILD).is(Blocks.COBBLESTONE)), "their block appears: " + describe(block(BUILD)));
        check(a != null && swung.contains(a.getKey()), "their arm swings");
        say("B saw the block");
        hear("A dug");
        check(until(3000, () -> block(BUILD).isAir()), "their digging clears it: " + describe(block(BUILD)));
        check(a != null && until(3000, () -> holding.getOrDefault(a.getKey(), ItemStack.EMPTY).is(Items.IRON_PICKAXE)), "their held pickaxe is seen");
        check(burst.contains(BUILD), "the block they break bursts");
        say("B saw it go");
        hear("A crouched");
        check(a != null && until(3000, () -> crouching.contains(a.getKey())), "their sneaking is seen");
        say("B saw the crouch");
        hear("A stood");
        check(a != null && until(3000, () -> !crouching.contains(a.getKey())), "and their standing up");
        say("B saw that");
        hear("A opened");
        walkTo(SHARED.getX() + 2.5, SHARED.getZ() + 0.5, 0.2158, 80);
        if (open(SHARED, MenuType.GENERIC_9x3)) {
            say("B opened");
            hear("A stored");
            check(until(3000, () -> window.slots[4].is(Items.GOLD_INGOT)), "what they store shows in my open chest: " + describe(window.slots[4]));
            take(4);
            closeWindow();
        }
        // Stand still before answering, so the punch is aimed at where this player is.
        walkTo(-9.5, 6.5, 0.2158, 80);
        float before = health;
        say("B took it");
        hear("A hit you");
        check(until(3000, () -> health < before), "their punch hurts: " + before + " -> " + health);
        say("B felt it");
        hear("A armed you");
        check(until(3000, () -> hotbarWith(Items.SHIELD) >= 0), "given a shield");
        hold(Math.max(0, hotbarWith(Items.SHIELD)));
        swapHands(Items.SHIELD);
        // Facing the other player, who comes from the north.
        look(180, 0);
        useOffhand();
        pump(800);
        float guarded = health;
        say("B is guarding");
        hear("A chopped");
        check(until(2000, () -> cooldownTicks == 100), "an axe knocks the shield down: " + cooldownTicks);
        check(health >= guarded, "and hurts nothing: " + guarded + " -> " + health);
        dumpLines.add("duo guard health-kept " + (health >= guarded));
        dumpLines.add("duo guard cooldown " + cooldownTicks);
        release();
        say("B checked");
        pump(500);
        say("B leaves");
        pump(800);
    }

    // ---- more of everyday play -------------------------------------------------------------

    /** Empties the inventory and puts one kind of thing in the hand. */
    static void equip(String item, net.minecraft.world.item.Item as) throws Exception {
        command("clear " + NAME);
        command("give " + NAME + " minecraft:" + item);
        check(until(3000, () -> hotbarWith(as) >= 0), "given " + BuiltInRegistries.ITEM.getKey(as).getPath());
        hold(Math.max(0, hotbarWith(as)));
    }

    static boolean is(BlockPos p, String part) {
        return describe(block(p)).contains(part);
    }

    /** Stands the player on the stage and says where. */
    static BlockPos spot() throws Exception {
        stage(false);
        command("clear " + NAME);
        return BlockPos.containing(x, y + 0.1, z);
    }

    static void redstoneSession() throws Exception {
        BlockPos o = spot();
        hold(8);
        BlockPos lever = o.offset(2, 0, 0);
        set(lever, "lever[face=floor,facing=east]");
        for (int i = 1; i <= 3; i++) set(lever.offset(i, 0, 0), "redstone_wire");
        set(lever.offset(4, 0, 0), "redstone_lamp");
        useOn(lever, Direction.UP);
        check(until(3000, () -> is(lever.offset(4, 0, 0), "lit=true")), "a lever lights a lamp through dust");
        useOn(lever, Direction.UP);
        check(until(3000, () -> is(lever.offset(4, 0, 0), "lit=false")), "and puts it out again");
        BlockPos button = o.offset(2, 0, 2);
        set(button, "stone_button[face=floor,facing=east]");
        set(button.offset(1, 0, 0), "iron_door[half=lower,facing=east]");
        set(button.offset(1, 1, 0), "iron_door[half=upper,facing=east]");
        useOn(button, Direction.UP);
        check(until(2000, () -> is(button.offset(1, 0, 0), "open=true")), "a button opens an iron door");
        check(until(4000, () -> is(button.offset(1, 0, 0), "open=false")), "which shuts when the button comes up");
        BlockPos r = o.offset(2, 0, -2);
        set(r, "lever[face=floor,facing=east]");
        set(r.offset(1, 0, 0), "repeater[facing=west,delay=4]");
        set(r.offset(2, 0, 0), "redstone_lamp");
        useOn(r, Direction.UP);
        check(until(3000, () -> is(r.offset(2, 0, 0), "lit=true")), "a repeater passes the signal on");
        BlockPos p = o.offset(0, 0, 3);
        set(p, "lever[face=floor,facing=east]");
        set(p.offset(-1, 0, 0), "sticky_piston[facing=west]");
        set(p.offset(-2, 0, 0), "gold_block");
        useOn(p, Direction.UP);
        check(until(3000, () -> is(p.offset(-3, 0, 0), "gold_block")), "a sticky piston pushes a block");
        useOn(p, Direction.UP);
        check(until(3000, () -> is(p.offset(-2, 0, 0), "gold_block")), "and pulls it back");
        BlockPos t = o.offset(0, 0, -3);
        set(t.offset(-1, 0, 0), "stone");
        set(t.offset(-2, 0, 0), "redstone_wall_torch[facing=west]");
        set(t, "lever[face=wall,facing=east]");
        useOn(t, Direction.UP);
        check(until(3000, () -> is(t.offset(-2, 0, 0), "lit=false")), "a powered block puts its torch out");
        BlockPos d = o.offset(3, 0, 4);
        set(d, "dispenser[facing=up]{Items:[{Slot:0b,id:\"minecraft:diamond\",count:2}]}");
        set(d.offset(-1, 0, 0), "stone_button[face=floor,facing=east]");
        set(d.offset(0, 0, -1), "stone_button[face=floor,facing=east]");
        useOn(d.offset(-1, 0, 0), Direction.UP);
        check(until(3000, () -> stacks.values().stream().anyMatch(s -> s.is(Items.DIAMOND))), "a dispenser throws out what it holds");
        BlockPos h = o.offset(-3, 0, 0);
        set(h, "chest");
        set(h.above(), "hopper[facing=down]{Items:[{Slot:0b,id:\"minecraft:emerald\",count:3}]}");
        pump(3000);
        hold(8);
        useOn(h, Direction.EAST);
        check(until(3000, () -> window != null && window.filled && window.slots[0].getCount() == 3), "a hopper fills the chest below it");
        closeWindow();
        BlockPos c = o.offset(-3, 0, 3);
        set(c, "barrel{Items:[{Slot:0b,id:\"minecraft:stone\",count:64},{Slot:1b,id:\"minecraft:stone\",count:64}]}");
        set(c.offset(-1, 0, 0), "comparator[facing=east]");
        set(c.offset(-2, 0, 0), "redstone_wire");
        check(until(3000, () -> is(c.offset(-2, 0, 0), "power=2")), "a comparator reads a barrel");
        BlockPos b = o.offset(-3, 0, -3);
        set(b, "observer[facing=up]");
        set(b.below(), "redstone_lamp");
        pump(500);
        set(b.above(), "stone");
        check(until(2000, () -> is(b.below(), "lit=true")), "an observer sees a block appear");
        check(until(2000, () -> is(b.below(), "lit=false")), "for a moment");
    }

    static void fluidsSession() throws Exception {
        BlockPos o = spot();
        // Two shallow basins cut into the stage.
        command("fill " + (o.getX() + 2) + " 149 -3 " + (o.getX() + 8) + " 149 3 minecraft:stone");
        command("fill " + (o.getX() + 2) + " 148 -3 " + (o.getX() + 8) + " 148 3 minecraft:stone");
        command("fill " + (o.getX() + 3) + " 149 -2 " + (o.getX() + 7) + " 149 2 minecraft:air");
        BlockPos in = new BlockPos(o.getX() + 3, 148, 0);
        equip("water_bucket", Items.WATER_BUCKET);
        double dx = in.getX() + 0.5 - x, dy = 149 - (y + 1.62), dz = in.getZ() + 0.5 - z;
        look((float) -Math.toDegrees(Math.atan2(dx, dz)), (float) -Math.toDegrees(Math.atan2(dy, Math.hypot(dx, dz))));
        play(new ServerboundUseItemPacket(InteractionHand.MAIN_HAND, ++sequence, yaw, pitch));
        check(until(3000, () -> is(in.above(), "water")), "a bucket empties its water");
        check(until(3000, () -> hotbarWith(Items.BUCKET) >= 0), "and is left empty");
        check(until(8000, () -> is(in.above().offset(4, 0, 0), "water[level=4")), "water spreads and thins with distance");
        pump(1000);
        play(new ServerboundUseItemPacket(InteractionHand.MAIN_HAND, ++sequence, yaw, pitch));
        check(until(3000, () -> hotbarWith(Items.WATER_BUCKET) >= 0), "the bucket takes the source back");
        check(until(8000, () -> !is(in.above().offset(4, 0, 0), "water")), "and the rest dries up");
        pump(3000);
        BlockPos lava = in.above().offset(4, 0, 0);
        set(lava, "lava");
        check(until(8000, () -> is(lava.offset(-1, 0, 0), "lava[level=2")), "lava creeps");
        set(in.above(), "water");
        check(until(15000, () -> is(lava, "obsidian") || is(lava.offset(-1, 0, 0), "cobblestone") || is(lava.offset(-2, 0, 0), "cobblestone")), "water hardens lava");
        pump(3000);
        BlockPos drop = o.offset(-4, 0, 0);
        set(drop.offset(0, 3, 0), "water");
        check(until(6000, () -> is(drop, "water")), "water falls");
        pump(4000);
        set(drop.offset(0, 3, 0), "sand");
        check(until(8000, () -> is(drop, "sand")), "sand falls through it");
    }

    static void press(int slot, int button, ClickType type) throws Exception {
        play(new ServerboundContainerClickPacket(0, inventoryState, slot, button, type, ItemStack.EMPTY, new Int2ObjectOpenHashMap<>()));
        pump(300);
    }

    /** The player's own inventory window, each way of clicking in it. The client leaves its own guess
     * out of the packets, so the server says what every slot holds. */
    static void inventorySession() throws Exception {
        spot();
        command("give " + NAME + " minecraft:oak_log 5");
        command("give " + NAME + " minecraft:iron_helmet 1");
        command("give " + NAME + " minecraft:dirt 10");
        check(until(3000, () -> inventory[38].is(Items.DIRT)), "gifts fill the hotbar in order");
        press(37, 0, ClickType.QUICK_MOVE);
        check(until(3000, () -> inventory[5].is(Items.IRON_HELMET)), "shift-clicking a helmet wears it");
        press(38, 0, ClickType.QUICK_MOVE);
        check(until(3000, () -> inventory[9].is(Items.DIRT)), "shift-clicking dirt sends it to storage");
        press(9, 4, ClickType.SWAP);
        check(until(3000, () -> inventory[40].is(Items.DIRT)), "a number key swaps it into the hotbar");
        press(40, 1, ClickType.PICKUP);
        check(until(3000, () -> inventory[40].getCount() == 5), "a right click takes half");
        press(-999, 4, ClickType.QUICK_CRAFT);
        for (int s : new int[] {18, 19, 20}) press(s, 5, ClickType.QUICK_CRAFT);
        press(-999, 6, ClickType.QUICK_CRAFT);
        check(until(3000, () -> inventory[18].getCount() == 1 && inventory[20].getCount() == 1), "a right-button drag lays one in each slot");
        press(21, 0, ClickType.PICKUP);
        press(40, 0, ClickType.PICKUP);
        press(40, 0, ClickType.PICKUP_ALL);
        press(22, 0, ClickType.PICKUP);
        check(until(3000, () -> inventory[22].getCount() == 10), "a double click gathers the stack");
        press(22, 0, ClickType.THROW);
        check(until(3000, () -> inventory[22].getCount() == 9), "the drop key throws one out");
        press(22, 1, ClickType.THROW);
        check(until(3000, () -> inventory[22].isEmpty()), "and with control the stack");
        press(36, 0, ClickType.PICKUP);
        press(1, 0, ClickType.PICKUP);
        check(until(3000, () -> inventory[0].is(Items.OAK_PLANKS)), "a log in the small grid offers planks");
        press(0, 0, ClickType.QUICK_MOVE);
        check(until(3000, () -> count(Items.OAK_PLANKS) == 20 && inventory[1].isEmpty()), "shift-clicking the result crafts them all");
        play(new ServerboundContainerClosePacket(0));
        int planks = hotbarWith(Items.OAK_PLANKS);
        hold(Math.max(0, planks));
        play(new ServerboundPlayerActionPacket(ServerboundPlayerActionPacket.Action.SWAP_ITEM_WITH_OFFHAND, BlockPos.ZERO, Direction.DOWN));
        check(until(3000, () -> inventory[45].is(Items.OAK_PLANKS)), "the swap key moves the hand to the off hand");
        command("gamemode creative " + NAME);
        pump(500);
        play(new ServerboundSetCreativeModeSlotPacket(36, new ItemStack(Items.DIAMOND, 7)));
        pump(500);
        command("gamemode survival " + NAME);
        hold(0);
        play(new ServerboundPlayerActionPacket(ServerboundPlayerActionPacket.Action.DROP_ALL_ITEMS, BlockPos.ZERO, Direction.DOWN));
        check(until(3000, () -> stacks.values().stream().anyMatch(s -> s.is(Items.DIAMOND) && s.getCount() == 7)), "a creative stack is real when dropped");
    }

    /** Right click on an entity with the main hand. */
    static void touch(int entity) throws Exception {
        raw(0x16, entity, 0, 0, 0);
        pump(400);
    }

    static void animalsSession() throws Exception {
        BlockPos o = spot();
        pen(o.getX() + 2, o.getY(), o.getZ());
        int cow = summon(EntityType.COW, o.getX() + 2.5, o.getY(), o.getZ() + 0.5);
        equip("bucket", Items.BUCKET);
        touch(cow);
        check(until(3000, () -> hotbarWith(Items.MILK_BUCKET) >= 0), "a cow is milked");
        int mate = summon(EntityType.COW, o.getX() + 2.5, o.getY(), o.getZ() + 0.5);
        equip("wheat 5", Items.WHEAT);
        touch(cow);
        check(until(3000, () -> count(Items.WHEAT) == 4), "a cow eats wheat");
        touch(mate);
        check(until(3000, () -> count(Items.WHEAT) == 3), "and so does another");
        int before = entities.size();
        check(until(15000, () -> entities.size() > before), "they have a calf");
        pen(o.getX(), o.getY(), o.getZ() + 3);
        int sheep = summon(EntityType.SHEEP, o.getX() + 0.5, o.getY(), o.getZ() + 3.5);
        equip("red_dye 2", Items.RED_DYE);
        touch(sheep);
        check(until(3000, () -> count(Items.RED_DYE) == 1), "a sheep takes dye");
        equip("shears", Items.SHEARS);
        touch(sheep);
        check(until(3000, () -> inventory[36 + heldSlot].getDamageValue() == 1), "shearing wears the shears");
        check(until(3000, () -> stacks.values().stream().anyMatch(s -> s.is(Items.RED_WOOL))), "and drops its wool");
        pen(o.getX(), o.getY(), o.getZ() - 3);
        int pig = summon(EntityType.PIG, o.getX() + 0.5, o.getY(), o.getZ() - 2.5);
        equip("saddle", Items.SADDLE);
        touch(pig);
        check(until(3000, () -> count(Items.SADDLE) == 0), "a pig takes a saddle");
        equip("diamond_sword", Items.DIAMOND_SWORD);
        for (int i = 0; i < 4 && entities.containsKey(pig); i++) {
            raw(0x16, pig, 1, 0);
            pump(900);
        }
        check(until(3000, () -> !entities.containsKey(pig)), "a sword kills the pig");
        check(until(3000, () -> stacks.values().stream().anyMatch(s -> s.is(Items.PORKCHOP))), "which leaves meat");
    }

    static void farmSession() throws Exception {
        BlockPos o = spot();
        BlockPos soil = o.offset(2, -1, 0);
        for (int i = 0; i < 3; i++) set(soil.offset(0, 0, i), "dirt");
        set(soil.offset(1, 0, 0), "water");
        equip("wooden_hoe", Items.WOODEN_HOE);
        for (int i = 0; i < 2; i++) useOn(soil.offset(0, 0, i), Direction.UP);
        check(until(3000, () -> is(soil, "farmland") && is(soil.south(), "farmland")), "a hoe tills dirt");
        check(inventory[36 + heldSlot].getDamageValue() == 2, "and wears by one a block");
        equip("wheat_seeds 3", Items.WHEAT_SEEDS);
        useOn(soil, Direction.UP);
        check(until(3000, () -> is(soil.above(), "wheat[age=0")), "seeds are sown");
        check(until(3000, () -> count(Items.WHEAT_SEEDS) == 2), "one seed is used");
        equip("bone_meal 16", Items.BONE_MEAL);
        for (int i = 0; i < 6 && !is(soil.above(), "age=7"); i++) useOn(soil, Direction.UP);
        for (int i = 0; i < 6 && !is(soil.above(), "age=7"); i++) useOn(soil.above(), Direction.UP);
        check(until(3000, () -> is(soil.above(), "age=7")), "bone meal ripens wheat");
        hold(8);
        dig(soil.above(), "ripe wheat");
        check(until(3000, () -> stacks.values().stream().anyMatch(s -> s.is(Items.WHEAT))), "ripe wheat drops wheat");
        BlockPos cake = o.offset(-2, 0, 0);
        command("difficulty normal");
        give("hunger 60 255");
        check(hungry(15000, 15), "hungry");
        command("effect clear " + NAME);
        set(cake, "cake");
        hold(8);
        int hungry = food;
        useOn(cake, Direction.UP);
        check(until(3000, () -> is(cake, "bites=1") && food > hungry), "a slice of cake feeds");
        command("difficulty peaceful");
        BlockPos composter = o.offset(0, 0, 3);
        set(composter, "composter[level=7]");
        pump(1500);
        check(until(3000, () -> is(composter, "level=8")), "a full composter is ready");
        hold(8);
        useOn(composter, Direction.UP);
        check(until(3000, () -> is(composter, "level=0")), "and gives its bone meal");
    }

    static void buildSession() throws Exception {
        BlockPos o = spot();
        BlockPos f = o.offset(2, -1, 0);
        look(-90, 0);
        record Put(String item, net.minecraft.world.item.Item as, int dx, int dz, String want) {}
        for (var put : new Put[] {
                new Put("oak_door", Items.OAK_DOOR, 0, 0, "oak_door"),
                new Put("oak_stairs", Items.OAK_STAIRS, 0, 2, "oak_stairs"),
                new Put("oak_fence", Items.OAK_FENCE, 0, 3, "oak_fence"),
                new Put("oak_fence", Items.OAK_FENCE, 1, 3, "west=true"),
                new Put("glass_pane", Items.GLASS_PANE, 0, -2, "glass_pane"),
                new Put("cobblestone_wall", Items.COBBLESTONE_WALL, 1, -2, "cobblestone_wall"),
                new Put("oak_slab", Items.OAK_SLAB, 0, -3, "type=bottom"),
                new Put("red_bed", Items.RED_BED, -4, 3, "red_bed"),
                new Put("oak_log", Items.OAK_LOG, -4, -3, "axis=y"),
                new Put("carved_pumpkin", Items.CARVED_PUMPKIN, -4, -2, "facing=west"),
                new Put("white_banner", Items.WHITE_BANNER, -5, -2, "white_banner"),
                new Put("rail", Items.RAIL, -2, 3, "rail"),
                new Put("rail", Items.RAIL, -2, 4, "rail")}) {
            equip(put.item, put.as);
            BlockPos on = f.offset(put.dx, 0, put.dz);
            useOn(on, Direction.UP);
            check(until(3000, () -> is(on.above(), put.want)), "build " + put.item);
        }
        equip("oak_slab", Items.OAK_SLAB);
        useOn(f.offset(0, 1, -3), Direction.UP);
        check(until(3000, () -> is(f.offset(0, 1, -3), "type=double")), "a second slab completes the block");
        hold(8);
        useOn(f.above(), Direction.WEST);
        check(until(3000, () -> is(f.above(), "open=true") && is(f.above(2), "open=true")), "a hand opens both halves of a door");
        dig(f.above(), "a door");
        check(until(3000, () -> block(f.above(2)).isAir()), "the other half goes with it");
        equip("torch 2", Items.TORCH);
        useOn(f.offset(-4, 1, -3), Direction.SOUTH);
        check(until(3000, () -> is(f.offset(-4, 1, -2), "carved_pumpkin")), "a torch does not replace a block");
        useOn(f.offset(-4, 1, -3), Direction.EAST);
        check(until(3000, () -> is(f.offset(-3, 1, -3), "wall_torch[facing=east")), "a torch stands on a wall");
        hold(8);
        dig(f.offset(-4, 1, -3), "the log behind the torch");
        check(until(3000, () -> block(f.offset(-3, 1, -3)).isAir()), "the torch falls with it");
        set(f.offset(-2, 1, -4), "chest");
        BlockPos sand = f.offset(-1, 4, 4);
        set(sand, "gravel");
        check(until(3000, () -> is(f.offset(-1, 1, 4), "gravel")), "gravel falls to the floor");
        set(f.offset(1, 1, -4), "scaffolding");
        pump(1000);
    }

    static void sleepSession() throws Exception {
        BlockPos o = spot();
        BlockPos bed = o.offset(2, 0, 0);
        set(bed, "red_bed[part=foot,facing=east]");
        set(bed.east(), "red_bed[part=head,facing=east]");
        hold(8);
        useOn(bed, Direction.UP);
        check(until(3000, () -> !chat.isEmpty()), "no sleep by day");
        command("time set 13000");
        pump(500);
        useOn(bed, Direction.UP);
        check(until(3000, () -> is(bed, "occupied=true")), "the bed is taken at night");
        check(until(12000, () -> daytime % 24000 < 1000), "and it is morning");
        check(until(3000, () -> is(bed, "occupied=false")), "the player gets up");
        command("time set 13000");
        pump(500);
        useOn(bed, Direction.UP);
        pump(500);
        raw(0x25, playerId, 2, 0); // the leave-bed button
        check(until(3000, () -> is(bed, "occupied=false")), "leaving the bed early works");
        command("kill " + NAME);
        pump(500);
        respawn();
        check(Math.hypot(x - bed.getX(), z - bed.getZ()) < 5, "the bed is where the player comes back");
    }

    public static void main(String[] args) throws Exception {
        int port = Integer.parseInt(args[0]);
        String mode = args[3];
        Path dump = Path.of(args[4]);
        traced = new java.io.PrintWriter(java.nio.file.Files.newBufferedWriter(Path.of(dump + ".trace")));
        if (args.length > 5) NAME = args[5];
        trace("T", Long.toString(System.currentTimeMillis()));
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        knownPacks = new KnownPacksManager();
        loadEntityClasses();
        carried = ItemStack.EMPTY;
        Arrays.fill(inventory, ItemStack.EMPTY);
        rcon = new Socket("127.0.0.1", Integer.parseInt(args[1]));
        try {
            rconCall(3, args[2]);
            // Before two worlds are compared, nothing may happen by chance: no grass, fire or grazing.
            if (mode.equals("settle")) {
                rconCall(2, "gamerule randomTickSpeed 0");
                rconCall(2, "gamerule mobGriefing false");
                rconCall(2, "gamerule spawnRadius 0");
            }
            if (mode.equals("socket")) serverList(port);
            join(port);
            traceNames();
            feature(mode);
            switch (mode) {
                case "world" -> dumpWorld();
                // Stands by while the water and lava the chunks were saved with run out.
                case "settle" -> pump(12000);
                case "move" -> stage(true);
                case "play" -> playSession();
                case "craft" -> craftSession();
                case "smith" -> smithSession();
                case "books" -> booksSession();
                case "gear" -> gearSession();
                case "survival" -> survivalSession();
                case "mobs" -> mobsSession();
                case "blows" -> blowsSession();
                case "shield" -> shieldSession();
                case "hands" -> handsSession();
                case "linger" -> lingerSession();
                case "crossbow" -> crossbowSession();
                case "trident" -> tridentSession();
                case "comparator" -> comparatorSession();
                case "village" -> villageSession();
                case "village-verify" -> villageVerify(dump);
                case "nether" -> dimsSession(STAGES[0]);
                case "end" -> dimsSession(STAGES[1]);
                case "portal" -> portalSession();
                case "verify-nether" -> verifyDims(dump, STAGES[0]);
                case "verify-end" -> verifyDims(dump, STAGES[1]);
                case "rules" -> rulesSession();
                case "flat-build" -> flatBuild();
                case "flat" -> flatSession();
                case "duo-a" -> duoA();
                case "duo-b" -> duoB();
                case "verify" -> verifySession(dump);
                case "redstone" -> redstoneSession();
                case "fluids" -> fluidsSession();
                case "inventory" -> inventorySession();
                case "animals" -> animalsSession();
                case "farm" -> farmSession();
                case "build" -> buildSession();
                case "sleep" -> sleepSession();
                case "socket" -> socketSession();
                default -> throw new IllegalArgumentException(mode);
            }
            pump(500);
        } catch (Throwable e) {
            e.printStackTrace(System.out);
            fail("session ended: " + e);
        }
        // Leaving is an act like any other: whoever is still there is told of it.
        if (socket != null) {
            trace("Q", "leaves");
            socket.close();
        }
        Files.write(dump, dumpLines);
        System.out.println("     packets " + seen);
        System.out.println("RESULT " + mode + ": " + failures.size() + " distinct failures " + failures);
        if (traced != null) traced.close();
        System.exit(failures.isEmpty() ? 0 : 1);
    }
}
