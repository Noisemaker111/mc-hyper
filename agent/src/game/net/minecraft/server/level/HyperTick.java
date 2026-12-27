// A level's chunk tick (ServerChunkCache.tickChunks): Blood walks the chunks, rolls where creatures try to spawn and which blocks are picked, drawing from the game's own random
// numbers one for one (blood-dropin/ticks.blood). Where a creature could spawn, a picked block ticks, weather falls or a mod has a say, the game's own code runs, in its order.
package net.minecraft.server.level;

import java.lang.ref.WeakReference;
import java.nio.*;
import java.util.*;
import java.util.concurrent.CompletableFuture;
import mchyper.bridge.*;
import net.minecraft.core.BlockPos;
import net.minecraft.util.BitStorage;
import net.minecraft.util.profiling.InactiveProfiler;
import net.minecraft.world.entity.MobCategory;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.state.*;
import net.minecraft.world.level.border.WorldBorder;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.levelgen.*;

public final class HyperTick {
    private static final int DONE = 1, SPAWN = 2, WEATHER = 3, BLOCK = 4, TICK = 5, BUILD = 6, ASKED = 7;
    // places in the walk's state, as blood-dropin/ticks.blood has them
    private static final int I = 0, STEP = 1, K = 2, SEC = 3, ROLL = 4, SEED = 5, PICK = 6, X = 7, Y = 8, Z = 9, WHAT = 10, COUNT = 11, SPEED = 12, STORM = 13, FLOOR = 14, CEILING = 15, KINDS = 16, PLAYERS = 17, STATE = 18;

    private final ServerChunkCache of;
    private final ServerLevel level;
    private final Thread owner = Thread.currentThread();
    private final WeakReference<HyperTick> self = new WeakReference<>(this);
    private LevelChunk[] chunks = new LevelChunk[Ticks.ROWS];
    private ChunkHolder[] holders = new ChunkHolder[Ticks.ROWS];
    /** By row: the listing it was last in. */
    private final int[] seen = new int[Ticks.ROWS];
    private int[] listed = new int[1024];
    private int count, listing, lists = -1;
    /** How far this level read {@link Ticks#changed}. */
    private int read, emptied = -1;
    /** From a chunk's packed place to one more than its row. */
    private long[] keys = new long[4096];
    private int[] rowAt = new int[4096];
    private Object map;
    private final ArrayList<CompletableFuture<?>> pending = new ArrayList<>();
    private ByteBuffer orderB, tickedB;
    private IntBuffer order;
    private long orderAt, tickedAt;
    private final ByteBuffer stateB = Moves.room(STATE * 8), numbersB = Moves.room((4 + 2 * 1024) * 8), capsB = Moves.room(1 << 17);
    private final LongBuffer s = stateB.asLongBuffer();
    private final DoubleBuffer numbers = numbersB.asDoubleBuffer();
    private final IntBuffer caps = capsB.asIntBuffer();
    private final long stateAt = Moves.address(stateB), numbersAt = Moves.address(numbersB), capsAt = Moves.address(capsB);
    private MobCategory[] kinds = new MobCategory[0];
    private ServerPlayer[] players = new ServerPlayer[0];
    private NaturalSpawner.SpawnState spawns;
    private int flushed, ticks;
    private boolean grew;

    private HyperTick(ServerChunkCache of) {
        this.of = of;
        this.level = of.level;
        room(1024);
    }

    private void room(int n) {
        orderB = Moves.room(n * 4);
        tickedB = Moves.room(n);
        order = orderB.asIntBuffer();
        orderAt = Moves.address(orderB);
        tickedAt = Moves.address(tickedB);
    }

    // ---- what the game says of a block ----

    private static final BlockBehaviour.StatePredicate PLAIN = BlockBehaviour.Properties.of().isRedstoneConductor;

    private static void start() {
        Ticks.kinds = new Ticks.Kinds() {
            @Override public int of(Object o) {
                BlockState b = (BlockState) o;
                return (surely(b) ? 1 : 0) | (b.isRandomlyTicking() || b.getFluidState().isRandomlyTicking() ? 2 : 0);
            }
            @Override public void heights(Object map) { int row = ((Heightmap) map).mchyper$row; if (row != 0) HyperTick.heights((Heightmap) map, row - 1); }
        };
    }

    /** Whether the block conducts redstone wherever it stands: it leaves that to its shape, and its shape never changes. */
    private static boolean surely(BlockState b) {
        return b.isRedstoneConductor == PLAIN && !b.getBlock().hasDynamicShape() && b.isCollisionShapeFullBlock(EmptyBlockGetter.INSTANCE, BlockPos.ZERO);
    }

    private static final class Fill {
        static final ByteBuffer RAW = Moves.room(4096 * 8), KINDS = Moves.room(256);
        static final LongBuffer LONGS = RAW.asLongBuffer();
        static final long R = Moves.address(RAW), K = Moves.address(KINDS);
    }

    /** Builds the map of a section, or notes that it is all one block. */
    private void build(int row, int section) {
        PalettedContainer<BlockState> c = chunks[row].getSections()[section].getStates();
        BitStorage raw = c.mchyper$storage();
        Palette<BlockState> palette = c.mchyper$palette();
        int bits = raw.getBits();
        if (bits == 0) { Ticks.set(row, Ticks.CODES + section, -1 - Ticks.kinds.of(palette.valueFor(0))); return; }
        long to = Ticks.map(row, section);
        if (to == 0) return;
        if (bits <= 8) {
            int n = Math.min(palette.getSize(), 1 << bits);
            for (int i = 0; i < n; i++) Fill.KINDS.put(i, (byte) Ticks.kinds.of(palette.valueFor(i)));
            long[] longs = raw.getRaw();
            Fill.LONGS.clear();
            Fill.LONGS.put(longs);
            if (TickNative.map(Fill.R, longs.length, bits, Fill.K, 256, to, Ticks.WORDS) != 0) return;
        }
        int code = Ticks.get(row, Ticks.CODES + section);
        for (int i = 0; i < 4096; i++) Ticks.stored(row * 64 + section + 1, i, palette.valueFor(raw.get(i)));
        if (Ticks.get(row, Ticks.CODES + section) != code) throw new IllegalStateException("a map moved while it was filled");
    }

    // ---- the tick ----

    /** Stands in for {@code tickChunks}; false when the game must do it. */
    static boolean run(ServerChunkCache c) {
        if (!Ticks.PART.on()) return false;
        if (Ticks.kinds == null) start();
        HyperTick t = (HyperTick) c.mchyper$tick;
        if (t == null) c.mchyper$tick = t = new HyperTick(c);
        return t.tick();
    }

    private boolean tick() {
        ServerLevel l = level;
        if (Thread.currentThread() != owner || l.isDebug() || !l.tickRateManager().runsNormally() || l.getProfiler() != InactiveProfiler.INSTANCE || l.random.getClass() != LegacyRandomSource.class || !list()) {
            Ticks.PART.fallback();
            return false;
        }
        long now = l.getGameTime(), since = now - of.lastInhabitedUpdate;
        of.lastInhabitedUpdate = now;
        int near = of.distanceManager.getNaturalSpawnChunkCount();
        spawns = NaturalSpawner.createState(near, l.getAllEntities(), of::mchyper$full, new LocalMobCapCalculator(of.chunkMap));
        of.lastSpawnState = spawns;
        boolean spawning = l.getGameRules().getBoolean(GameRules.RULE_DOMOBSPAWNING);
        int speed = l.getGameRules().getInt(GameRules.RULE_RANDOMTICKING);
        boolean lasting = l.getLevelData().getGameTime() % 400L == 0;

        for (int i = 0; i < count; i++) order.put(i, listed[i]);
        s.put(I, 0).put(STEP, 5).put(K, 0).put(SEC, 0).put(ROLL, 0).put(COUNT, count).put(SPEED, speed);
        s.put(STORM, l.isRaining() && l.isThundering() ? 1 : 0).put(FLOOR, l.getMinBuildHeight()).put(CEILING, l.getMaxBuildHeight());
        ArrayList<MobCategory> may = new ArrayList<>();
        if (spawning && (of.spawnFriendlies || of.spawnEnemies)) for (MobCategory m : NaturalSpawner.SPAWNING_CATEGORIES)
            if ((of.spawnFriendlies || !m.isFriendly()) && (of.spawnEnemies || m.isFriendly()) && (lasting || !m.isPersistent())) may.add(m);
        kinds = may.toArray(kinds.length == may.size() ? kinds : new MobCategory[may.size()]);
        WorldBorder b = l.getWorldBorder();
        numbers.put(0, b.getMinX()).put(1, b.getMaxX()).put(2, b.getMinZ()).put(3, b.getMaxZ());
        flushed = 0;
        LegacyRandomSource random = (LegacyRandomSource) l.random;
        if (Ticks.asks && count > 0) { int row = listed[ticks % count]; Ticks.set(row, 2, Ticks.get(row, 2) | 64); } // each is asked about again now and then
        people();
        caps();
        gates();

        boolean trapped = false;
        int calls = 0, look = ticks++ < 8 ? -1 : ticks * 31 % Math.max(1, count); // one stretch of the walk a tick is walked in Java too, all of them at first
        for (;;) {
            s.put(SEED, random.seed.get()).put(PICK, l.randValue & 0xffffffffL);
            int why;
            if (trapped) why = walk();
            else {
                Ticks.PART.count();
                long[] before = look < 0 || calls++ == look ? state() : null;
                why = (int) TickNative.run(Ticks.rows(), (long) Ticks.ROWS * Ticks.ROW, Ticks.maps(), (long) Ticks.MAPS * Ticks.WORDS, orderAt, orderB.capacity() / 4, stateAt, STATE, numbersAt, 4 + 2L * players.length, capsAt, capsB.capacity() / 4, tickedAt, tickedB.capacity());
                if (why == 0) { // Blood stopped short and wrote nothing: the reference walk ends this tick
                    trapped = true;
                    Ticks.PART.mismatch("the walk stopped short at chunk " + s.get(I));
                    why = walk();
                } else if (before != null && why != BUILD) {
                    why = compare(before, why);
                    trapped = !Ticks.PART.on();
                }
            }
            random.seed.set(s.get(SEED));
            l.randValue = (int) s.get(PICK);
            for (int last = (int) Math.min(s.get(I), count - 1); flushed <= last; flushed++) {
                if (flushed == s.get(I) && s.get(STEP) == 0) break; // not judged yet
                if (tickedB.get(flushed) != 0) chunks[order.get(flushed)].incrementInhabitedTime(since);
            }
            if (why == DONE) break;
            int row = order.get((int) s.get(I) - (why == TICK ? 1 : 0));
            LevelChunk c = chunks[row];
            BlockPos at;
            switch (why) {
                case BUILD:
                    build(row, (int) s.get(WHAT));
                    continue;
                case ASKED:
                    Ticks.set(row, 2, Ticks.get(row, 2) & ~64 | (of.chunkMap.anyPlayerCloseEnoughForSpawning(c.getPos()) ? 32 : 0));
                    continue;
                case SPAWN:
                    NaturalSpawner.SpawnState st = spawns;
                    NaturalSpawner.spawnCategoryForChunk(kinds[(int) s.get(WHAT)], l, c, st::mchyper$may, (m, k) -> { grew = true; st.mchyper$spawned(m, k); });
                    if (grew) { grew = false; caps(); }
                    break;
                case WEATHER:
                    l.tickPrecipitation(new BlockPos((int) s.get(X), (int) s.get(Y), (int) s.get(Z)));
                    break;
                case BLOCK:
                    at = new BlockPos((int) s.get(X), (int) s.get(Y), (int) s.get(Z));
                    BlockState is = c.getSections()[(int) s.get(WHAT)].getBlockState(at.getX() & 15, at.getY() & 15, at.getZ() & 15);
                    if (is.isRandomlyTicking()) is.randomTick(l, at, l.random);
                    net.minecraft.world.level.material.FluidState wet = is.getFluidState();
                    if (wet.isRandomlyTicking()) wet.randomTick(l, at, l.random);
                    break;
                case TICK:
                    Ticks.set(row, 2, Ticks.get(row, 2) & ~16);
                    l.tickChunk(c, speed);
                    people(); // a mod's own work
                    break;
                default: throw new IllegalStateException("the walk stopped for " + why);
            }
            gates();
        }
        spawns = null;
        if (spawning) l.tickCustomSpawners(of.spawnEnemies, of.spawnFriendlies);
        tell();
        return true;
    }

    /** Sends what changed in each chunk to its players, in the walk's order; a chunk nothing was reported of has nothing to send. */
    private void tell() {
        boolean idle = Ticks.IDLE.on(), check = idle && Ticks.IDLE.sample();
        for (int i = 0; i < count; i++) {
            int row = order.get(i);
            ChunkHolder h = holders[row];
            if (idle && !Ticks.news[row]) {
                if (!check || !h.hasChangedSections && h.skyChangedLightSectionFilter.isEmpty() && h.blockChangedLightSectionFilter.isEmpty()) continue;
                Ticks.IDLE.mismatch("chunk " + chunks[row].getPos().x + " " + chunks[row].getPos().z + " changed and nobody said");
            }
            Ticks.news[row] = h.getClass() != ChunkHolder.class; // another kind of holder is always asked
            h.broadcastChanges(chunks[row]);
        }
        if (check) Ticks.IDLE.verified();
    }

    // ---- what the walk reads ----

    /** The chunks that tick, in the game's order; false when there is no room for them. */
    private boolean list() {
        boolean same = lists == Ticks.lists && map == of.chunkMap.visibleChunkMap;
        for (int i = 0; same && i < pending.size(); i++) same = !pending.get(i).isDone();
        if (same) return true;
        lists = Ticks.lists;
        map = of.chunkMap.visibleChunkMap;
        pending.clear();
        int was = count, n = 0;
        int[] old = listed.clone();
        listing++;
        boolean room = true;
        for (ChunkHolder h : of.chunkMap.getChunks()) {
            LevelChunk c = h.getTickingChunk();
            if (c == null) {
                CompletableFuture<?> f = h.getTickingChunkFuture();
                if (!f.isDone()) pending.add(f);
                continue;
            }
            int row = c.mchyper$row - 1;
            if (row < 0 || chunks[row] != c) row = room ? row(c) : -1;
            if (row < 0) { room = false; continue; }
            if (holders[row] != h) {
                holders[row] = h;
                Ticks.news[row] = true;
                if (Ticks.IDLE.on()) h.mchyper$row = row + 1;
            }
            seen[row] = listing;
            if (n == listed.length) listed = Arrays.copyOf(listed, n * 2);
            listed[n++] = row;
        }
        for (int i = 0; i < was; i++) if (seen[old[i]] != listing) drop(old[i]);
        count = n;
        if (n > tickedB.capacity()) room(Math.max(n, tickedB.capacity() * 2));
        if (!room) lists = Ticks.lists - 1;
        if (n * 4 > keys.length) { keys = new long[Integer.highestOneBit(n) * 8]; rowAt = new int[keys.length]; }
        else Arrays.fill(rowAt, 0);
        for (int i = 0; i < n; i++) {
            long at = chunks[listed[i]].getPos().toLong();
            int k = place(at);
            keys[k] = at;
            rowAt[k] = listed[i] + 1;
        }
        return room;
    }

    private int row(LevelChunk c) {
        LevelChunkSection[] sections = c.getSections();
        int low = c.getMinBuildHeight() >> 4;
        if (sections.length > Ticks.SECTIONS || low * 16 < level.getMinBuildHeight()) return -1;
        int row = Ticks.take(self);
        if (row < 0) return -1;
        chunks[row] = c;
        ChunkPos p = c.getPos();
        Ticks.set(row, 0, p.x);
        Ticks.set(row, 1, p.z);
        Ticks.set(row, 2, 16); // a mod may have left it work before anyone listened
        Ticks.set(row, 3, sections.length);
        Ticks.set(row, 4, 0);
        Ticks.set(row, 5, 0);
        Ticks.set(row, 6, low);
        for (int i = 0; i < sections.length; i++) {
            int at = row * 64 + i + 1;
            sections[i].getStates().mchyper$tick = at;
            Ticks.counted(at, sections[i].isRandomlyTicking());
        }
        c.getHeight(Heightmap.Types.WORLD_SURFACE, 0, 0); // the game makes one it lacks at the first look
        Heightmap h = c.getOrCreateHeightmapUnprimed(Heightmap.Types.WORLD_SURFACE);
        h.mchyper$row = row + 1;
        heights(h, row);
        c.mchyper$row = row + 1;
        gate(row);
        return row;
    }

    private static void heights(Heightmap h, int row) {
        for (int z = 0; z < 16; z++) for (int x = 0; x < 16; x++) Ticks.height(row, x + z * 16, h.getFirstAvailable(x, z));
    }

    private void drop(int row) {
        LevelChunk c = chunks[row];
        for (LevelChunkSection sec : c.getSections()) if (sec.getStates().mchyper$tick - 1 >> 6 == row) sec.getStates().mchyper$tick = 0;
        c.getOrCreateHeightmapUnprimed(Heightmap.Types.WORLD_SURFACE).mchyper$row = 0;
        c.mchyper$row = 0;
        chunks[row] = null;
        if (Ticks.IDLE.on() && holders[row].mchyper$row == row + 1) holders[row].mchyper$row = 0;
        holders[row] = null;
        Ticks.free(row);
    }

    /** Where a chunk is among the keys, or the free place it belongs in. */
    private int place(long at) {
        int k = (int) (at * -7046029254386353131L >>> 40) & keys.length - 1;
        while (rowAt[k] != 0 && keys[k] != at) k = k + 1 & keys.length - 1;
        return k;
    }

    /** Asks the game again about the chunks where something changed. */
    private void gates() {
        if (emptied != Ticks.emptied) {
            emptied = Ticks.emptied;
            read = Ticks.changes;
            for (int i = 0; i < count; i++) gate(listed[i]);
            read = Math.min(read, Ticks.changes);
        }
        while (emptied == Ticks.emptied && read < Ticks.changes) { // asking runs the game's own late updates, which can add more
            int row = rowAt[place(Ticks.changed[read++])] - 1;
            if (row >= 0) gate(row);
        }
    }

    private void gate(int row) { Ticks.set(row, 2, Ticks.get(row, 2) & 16 | gate(chunks[row].getPos())); }

    private int gate(ChunkPos p) {
        long at = p.toLong();
        return (level.isNaturalSpawningAllowed(p) ? 1 : 0) | (of.distanceManager.hasPlayersNearby(at) ? 2 : 0) | (of.distanceManager.shouldForceTicks(at) ? 4 : 0) | (level.shouldTickBlocksAt(at) ? 8 : 0) | (Ticks.asks ? 64 : 0);
    }

    /** Where the players are; a spectator is nowhere. */
    private void people() {
        Set<ServerPlayer> all = of.chunkMap.playerMap.getAllPlayers();
        int n = all.size();
        if (n > 1024) throw new IllegalStateException("over 1,024 players in one level");
        if (n != players.length) { players = all.toArray(new ServerPlayer[0]); if (spawns != null && kinds != null) caps(); }
        else { int i = 0; for (ServerPlayer p : all) if (players[i++] != p) { players = all.toArray(players); caps(); break; } }
        for (int i = 0; i < players.length; i++) {
            ServerPlayer p = players[i];
            boolean nowhere = p.isSpectator();
            numbers.put(4 + i * 2, nowhere ? Double.NaN : p.getX()).put(5 + i * 2, nowhere ? Double.NaN : p.getZ());
        }
        s.put(PLAYERS, players.length);
    }

    /** How many creatures of each kind there may still be, in all and near each player. */
    private void caps() {
        int n = kinds.length, w = 0;
        s.put(KINDS, n);
        for (MobCategory m : kinds) {
            caps.put(w++, spawns.mobCategoryCounts.getInt(m) < m.getMaxInstancesPerChunk() * spawns.spawnableChunkCount / NaturalSpawner.MAGIC_NUMBER ? 1 : 0);
            caps.put(w++, m.getMaxInstancesPerChunk());
        }
        for (ServerPlayer p : players) {
            LocalMobCapCalculator.MobCounts c = spawns.localMobCapCalculator.playerMobCounts.get(p);
            caps.put(w++, c == null ? 0 : 1);
            for (MobCategory m : kinds) caps.put(w++, c == null ? 0 : c.counts.getOrDefault(m, 0));
        }
    }

    // ---- the same walk in Java, over the live world ----

    private long[] state() { long[] a = new long[STATE]; for (int i = 0; i < STATE; i++) a[i] = s.get(i); return a; }

    private int compare(long[] before, int why) {
        long[] blood = state();
        byte[] ticked = new byte[count];
        int[] went = new int[count];
        for (int i = 0; i < count; i++) {
            ticked[i] = tickedB.get(i);
            went[i] = order.get(i);
            if (before[STEP] == 5) order.put(i, listed[i]);
        }
        for (int i = 0; i < STATE; i++) s.put(i, before[i]);
        int real = walk();
        Ticks.PART.verified();
        boolean same = real == why;
        for (int i = 0; same && i < STATE; i++) if (blood[i] != s.get(i) && !(i == WHAT && (why == WEATHER || why == TICK || why == DONE || why == ASKED)) && !(i >= X && i <= Z && why != WEATHER && why != BLOCK)) same = false;
        for (int i = 0; same && i < Math.min(blood[I], count); i++) same = ticked[i] == tickedB.get(i);
        for (int i = 0; same && i < count; i++) same = went[i] == order.get(i);
        if (!same) Ticks.PART.mismatch("from " + Arrays.toString(before) + " Blood stopped for " + why + " at " + Arrays.toString(blood) + ", the world gives " + real + " at " + Arrays.toString(state()));
        return real;
    }

    private long seed;

    private int next() { seed = seed * 25214903917L + 11L & (1L << 48) - 1; return (int) (seed >> 17); }

    private int below(int n) {
        int r = next();
        if ((n & n - 1) == 0) return (int) ((long) n * r >> 31);
        int m = r % n;
        while (r - m + (n - 1) < 0) { r = next(); m = r % n; }
        return m;
    }

    private int walk() {
        seed = s.get(SEED);
        int pick = (int) s.get(PICK), i = (int) s.get(I), step = (int) s.get(STEP), k = (int) s.get(K), sec = (int) s.get(SEC), roll = (int) s.get(ROLL), speed = (int) s.get(SPEED), why = 0;
        if (step == 5) {
            for (int j = count; j > 1; j--) {
                int o = below(j), was = order.get(j - 1);
                order.put(j - 1, order.get(o));
                order.put(o, was);
            }
            step = 0;
        }
        while (why == 0) {
            if (i >= count) { why = DONE; break; }
            int row = order.get(i), flags = Ticks.get(row, 2);
            LevelChunk c = chunks[row];
            ChunkPos p = c.getPos();
            long at = p.toLong();
            boolean close = of.distanceManager.hasPlayersNearby(at) && near(p);
            if (step == 0) {
                boolean on = of.distanceManager.shouldForceTicks(at) || level.isNaturalSpawningAllowed(p) && (close || (flags & 32) != 0);
                tickedB.put(i, (byte) (on ? 1 : 0));
                if (!on && (flags & 65) == 65) { why = ASKED; break; }
                if (!on) { i++; continue; }
                k = 0;
                step = kinds.length > 0 && level.getWorldBorder().isWithinBounds(p) ? 1 : 2;
            }
            if (step == 1) {
                for (; k < kinds.length; k++) {
                    if (!spawns.mchyper$open$canSpawnForCategory(kinds[k], p)) continue;
                    long before = seed;
                    int x = below(16), z = below(16), floor = level.getMinBuildHeight(), top = c.getHeight(Heightmap.Types.WORLD_SURFACE, x, z) + 1, y = below(top - floor + 1) + floor;
                    if (y < floor + 1) continue;
                    int in = (y >> 4) - (c.getMinBuildHeight() >> 4);
                    if (y > floor + 1 && y < level.getMaxBuildHeight() - 1 && in < c.getSections().length) {
                        BlockState b = c.getSections()[in].getBlockState(x, y & 15, z);
                        if (surely(b) && Ticks.get(row, Ticks.CODES + in) != Ticks.ASK && b.isRedstoneConductor(c, new BlockPos(p.x * 16 + x, y, p.z * 16 + z))) continue;
                    }
                    seed = before;
                    s.put(WHAT, k++);
                    why = SPAWN;
                    break;
                }
                if (why != 0) break;
                step = 2;
            }
            if (step == 2) {
                if (!level.shouldTickBlocksAt(at)) { i++; step = 0; continue; }
                long before = seed;
                if ((flags & 16) != 0 || s.get(STORM) != 0 && below(100000) == 0) {
                    seed = before;
                    i++;
                    step = 0;
                    why = TICK;
                    break;
                }
                k = 0;
                step = 3;
            }
            if (step == 3) {
                while (k < speed) {
                    k++;
                    if (below(48) != 0) continue;
                    pick = pick * 3 + 1013904223;
                    s.put(X, p.x * 16 + (pick >> 2 & 15)).put(Y, pick >> 18 & 15).put(Z, p.z * 16 + (pick >> 10 & 15));
                    why = WEATHER;
                    break;
                }
                if (why != 0) break;
                sec = roll = 0;
                step = 4;
            }
            LevelChunkSection[] sections = c.getSections();
            for (int n = speed > 0 ? sections.length : 0; sec < n; sec++, roll = 0) {
                if (roll == 0 && !sections[sec].isRandomlyTicking()) continue; // the game asks once, before its picks
                while (why == 0 && roll < speed) {
                    roll++;
                    pick = pick * 3 + 1013904223;
                    int x = pick >> 2 & 15, y = pick >> 18 & 15, z = pick >> 10 & 15;
                    BlockState b = sections[sec].getBlockState(x, y, z);
                    if (!b.isRandomlyTicking() && !b.getFluidState().isRandomlyTicking() && Ticks.get(row, Ticks.CODES + sec) != Ticks.ASK) continue;
                    s.put(X, p.x * 16 + x).put(Y, c.getMinBuildHeight() + sec * 16 + y).put(Z, p.z * 16 + z).put(WHAT, sec);
                    why = BLOCK;
                }
                if (why != 0) break;
            }
            if (why == 0) { i++; step = 0; }
        }
        s.put(I, i).put(STEP, step).put(K, k).put(SEC, sec).put(ROLL, roll).put(SEED, seed).put(PICK, pick & 0xffffffffL);
        return why;
    }

    private boolean near(ChunkPos p) {
        for (ServerPlayer q : players) {
            double dx = p.x * 16 + 8 - q.getX(), dz = p.z * 16 + 8 - q.getZ();
            if (!q.isSpectator() && dx * dx + dz * dz < 16384.0) return true;
        }
        return false;
    }
}
