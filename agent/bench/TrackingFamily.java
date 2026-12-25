// The game's own ChunkMap.move(player), the sweep over every tracked entity, with the game's own TrackedEntity, ServerEntity and pairing code;
// only the objects around them (level, server, connections) are stand-ins. Positions are seeded inside the region's 512x512 blocks: a saved
// world holds too few entities to reach the sweep size the drop-in takes. See "Adding a family" in agent/README.md.
import java.lang.reflect.*;
import java.nio.ByteBuffer;
import java.security.MessageDigest;
import java.util.*;
import com.google.common.collect.ImmutableList;
import it.unimi.dsi.fastutil.ints.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.SectionPos;
import net.minecraft.network.protocol.*;
import net.minecraft.network.protocol.game.*;
import net.minecraft.network.syncher.SynchedEntityData;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.level.*;
import net.minecraft.server.network.*;
import net.minecraft.world.entity.*;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.entity.EntityInLevelCallback;
import net.minecraft.world.phys.Vec3;

public class TrackingFamily {
    static final int ENTITIES = 1500, TICKS = 100, LAPS = 12, VIEW = 10;

    static final sun.misc.Unsafe U;
    static {
        try {
            Field f = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
            f.setAccessible(true);
            U = (sun.misc.Unsafe) f.get(null);
        } catch (Exception e) { throw new AssertionError(e); }
    }

    static <T> T blank(Class<T> c) throws Exception { return c.cast(U.allocateInstance(c)); }

    static void set(Object o, Class<?> declaring, String field, Object value) throws Exception {
        U.putObject(o, U.objectFieldOffset(declaring.getDeclaredField(field)), value);
    }

    static void setInt(Object o, Class<?> declaring, String field, int value) throws Exception {
        U.putInt(o, U.objectFieldOffset(declaring.getDeclaredField(field)), value);
    }

    /** What the game sends, in order: the outcome of a sweep as a client would see it. */
    static long sent = 1, packets = 0;

    static void saw(long v) { sent = sent * 0x100000001b3L ^ v; }

    static class Wire extends ServerGamePacketListenerImpl {
        int player;
        Wire() { super(null, null, null, null); } // never run: allocated without it
        @Override public void send(Packet<?> p) {
            packets++;
            saw(player);
            record(p);
        }
        static void record(Packet<?> p) {
            saw(p.getClass().getName().hashCode());
            if (p instanceof ClientboundBundlePacket b) b.subPackets().forEach(Wire::record);
            else if (p instanceof ClientboundAddEntityPacket a) { saw(a.getId()); saw(Double.doubleToLongBits(a.getX())); saw(Double.doubleToLongBits(a.getZ())); }
            else if (p instanceof ClientboundRemoveEntitiesPacket r) r.getEntityIds().forEach((int id) -> saw(id));
        }
    }

    static <T extends Entity> T entity(Class<T> c, EntityType<?> type, int id) throws Exception {
        T e = blank(c);
        setInt(e, Entity.class, "id", id);
        set(e, Entity.class, "uuid", new UUID(7, id));
        set(e, Entity.class, "type", type);
        set(e, Entity.class, "passengers", ImmutableList.of());
        set(e, Entity.class, "deltaMovement", Vec3.ZERO);
        set(e, Entity.class, "position", Vec3.ZERO);
        set(e, Entity.class, "blockPosition", BlockPos.ZERO);
        set(e, Entity.class, "chunkPosition", ChunkPos.ZERO);
        set(e, Entity.class, "levelCallback", EntityInLevelCallback.NULL);
        SynchedEntityData data = blank(SynchedEntityData.class);
        set(data, SynchedEntityData.class, "itemsById", Array.newInstance(Class.forName("net.minecraft.network.syncher.SynchedEntityData$DataItem"), 0));
        set(e, Entity.class, "entityData", data);
        return e;
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        java.io.PrintStream out = System.out; // Bootstrap routes it into the game log, where the harness cannot read it
        Bootstrap.bootStrap();
        System.setOut(out);
        scene("entity-tick.tracking-sweep", 4, 512, 48);
        scene("entity-tick.tracking-crowd", 20, 160, 12);
    }

    /** Players walk circles among entities spread over a square; chunks wait to be sent now and then, and entities come and go. */
    static void scene(String name, int PLAYERS, double spread, double circle) throws Exception {
        sent = 1;
        packets = 0;
        ServerLevel level = blank(ServerLevel.class);
        ChunkMap map = blank(ChunkMap.class);
        Int2ObjectMap<Object> tracked = new Int2ObjectLinkedOpenHashMap<>();
        set(map, ChunkMap.class, "entityMap", tracked);
        set(map, ChunkMap.class, "level", level);
        setInt(map, ChunkMap.class, "serverViewDistance", VIEW);
        Class<?> pm = Class.forName("net.minecraft.server.level.PlayerMap");
        Constructor<?> newPm = pm.getDeclaredConstructor();
        newPm.setAccessible(true);
        set(map, ChunkMap.class, "playerMap", newPm.newInstance());
        set(level, ServerLevel.class, "server", blank(net.minecraft.gametest.framework.GameTestServer.class));
        List<ServerPlayer> players = new ArrayList<>();
        set(level, ServerLevel.class, "players", players);

        Constructor<?> track = Class.forName("net.minecraft.server.level.ChunkMap$TrackedEntity").getDeclaredConstructors()[0];
        track.setAccessible(true);
        Random random = new Random(1);
        Entity[] entities = new Entity[ENTITIES];
        double[] x = new double[ENTITIES], z = new double[ENTITIES];
        for (int i = 0; i < ENTITIES; i++) {
            entities[i] = entity(Interaction.class, EntityType.INTERACTION, i + 1);
            x[i] = random.nextDouble() * spread;
            z[i] = random.nextDouble() * spread;
            entities[i].setPosRaw(x[i], 64, z[i]);
            tracked.put(i + 1, track.newInstance(map, entities[i], 32 + 16 * random.nextInt(9), 3, false));
        }
        it.unimi.dsi.fastutil.longs.LongSet[] waiting = new it.unimi.dsi.fastutil.longs.LongSet[PLAYERS];
        Field pending = PlayerChunkSender.class.getDeclaredField("pendingChunks");
        pending.setAccessible(true);
        double[] px = new double[PLAYERS], pz = new double[PLAYERS];
        for (int i = 0; i < PLAYERS; i++) {
            ServerPlayer p = entity(ServerPlayer.class, EntityType.PLAYER, ENTITIES + 1 + i);
            Wire wire = blank(Wire.class);
            wire.player = i;
            set(wire, ServerGamePacketListenerImpl.class, "chunkSender", new PlayerChunkSender(false));
            waiting[i] = (it.unimi.dsi.fastutil.longs.LongSet) pending.get(wire.chunkSender);
            set(wire, ServerGamePacketListenerImpl.class, "player", p);
            set(p, ServerPlayer.class, "connection", wire);
            set(p, ServerPlayer.class, "gameMode", blank(ServerPlayerGameMode.class));
            setInt(p, ServerPlayer.class, "requestedViewDistance", VIEW);
            px[i] = spread * (0.2 + 0.6 * random.nextDouble());
            pz[i] = spread * (0.2 + 0.6 * random.nextDouble());
            players.add(p);
        }

        Meter sweep = new Meter();
        for (int lap = 0; lap < LAPS; lap++) {
            // Every lap walks the same path, so the laps cost the same and the best one is comparable.
            Random walk = new Random(2);
            for (int i = 0; i < ENTITIES; i++) {
                entities[i].setPosRaw(x[i], 64, z[i]);
                if (!tracked.containsKey(i + 1)) tracked.put(i + 1, track.newInstance(map, entities[i], 64, 3, false));
            }
            sweep.start();
            for (int t = 0; t < TICKS; t++) {
                for (int i = 0; i < ENTITIES / 10; i++) { // a tenth of the entities move each tick
                    Entity e = entities[walk.nextInt(ENTITIES)];
                    e.setPosRaw(e.getX() + walk.nextDouble() - 0.5, 64, e.getZ() + walk.nextDouble() - 0.5);
                }
                if (t % 4 == 0) { // one leaves and one it knows comes back, as when a mob dies and another spawns
                    int gone = 1 + walk.nextInt(ENTITIES);
                    Object te = tracked.remove(gone);
                    if (te == null) tracked.put(gone, track.newInstance(map, entities[gone - 1], 64, 3, false));
                }
                for (int i = 0; i < PLAYERS; i++) {
                    ServerPlayer p = players.get(i);
                    if (t % 10 == i % 10) waiting[i].add(ChunkPos.asLong((int) Math.floor(px[i] / 16) + walk.nextInt(5) - 2, (int) Math.floor(pz[i] / 16) + walk.nextInt(5) - 2));
                    if (t % 10 == (i + 5) % 10) waiting[i].clear();
                    double phase = 2 * Math.PI * t / TICKS;
                    p.setPosRaw(px[i] + circle * Math.sin(phase), 64, pz[i] + circle * Math.cos(phase));
                    // what the server keeps beside the position, so move() does the sweep and no chunk sending
                    set(p, ServerPlayer.class, "lastSectionPos", SectionPos.of((net.minecraft.world.level.entity.EntityAccess) p));
                    set(p, ServerPlayer.class, "chunkTrackingView", ChunkTrackingView.of(p.chunkPosition(), VIEW));
                    map.move(p);
                }
            }
            sweep.stop();
        }
        if (packets == 0) throw new AssertionError("no pairing was sent: the sweep did nothing");
        MessageDigest d = MessageDigest.getInstance("SHA-256");
        d.update(ByteBuffer.allocate(16).putLong(sent).putLong(packets).array());
        Field seenBy = track.getDeclaringClass().getDeclaredField("seenBy");
        seenBy.setAccessible(true);
        for (Object te : tracked.values()) {
            Set<?> seen = (Set<?>) seenBy.get(te);
            long bits = 0;
            for (int i = 0; i < PLAYERS; i++) if (seen.contains(players.get(i).connection)) bits |= 1L << i;
            d.update(ByteBuffer.allocate(8).putLong(bits).array());
        }
        sweep.print(name, TICKS * PLAYERS, HexFormat.of().formatHex(d.digest()));
    }
}
