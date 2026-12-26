package mchyper;

import java.io.File;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import net.kyori.adventure.text.Component;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.World;
import org.bukkit.block.Block;
import org.bukkit.block.data.BlockData;
import org.bukkit.entity.Player;

/** One dimension of the served world; {@code CraftWorld} stubs the rest of {@code World}. */
public abstract class WorldBase implements World {
    public org.bukkit.Difficulty getDifficulty() {
        return org.bukkit.Difficulty.values()[(int) Bridge.world(Bridge.DIFFICULTY, dim, 0, 0)];
    }

    /** No spawn chunks are kept ticking. */
    public boolean getKeepSpawnInMemory() { return false; }

    private boolean spawnWarned;

    /** Chunks are loaded for the players near them; no spawn area is held. */
    public void setKeepSpawnInMemory(boolean keep) {
        if (keep && !spawnWarned) {
            spawnWarned = true;
            Log.log("[warning/MC Hyper] " + name + ": a spawn area kept loaded is not built; chunks load around players");
        }
    }

    public boolean getPVP() { return Bridge.world(Bridge.PVP, dim, -1, 0) != 0; }
    public void setPVP(boolean on) { Bridge.world(Bridge.PVP, dim, on ? 1 : 0, 0); }
    public boolean isClearWeather() { return !hasStorm() && !isThundering(); }

    public boolean isAutoSave() { return Bridge.world(Bridge.AUTOSAVE, dim, -1, 0) != 0; }
    public void setAutoSave(boolean on) { Bridge.world(Bridge.AUTOSAVE, dim, on ? 1 : 0, 0); }
    public void setDifficulty(org.bukkit.Difficulty difficulty) { Bridge.world(Bridge.SET_DIFFICULTY, dim, difficulty.getValue(), 0); }
    public boolean hasSkyLight() { return getEnvironment() == org.bukkit.World.Environment.NORMAL; }
    public double getCoordinateScale() { return getEnvironment() == org.bukkit.World.Environment.NETHER ? 8 : 1; }

    org.bukkit.WorldBorder border;

    public org.bukkit.WorldBorder getWorldBorder() { return border; }

    final int dim;
    private final String name;
    private final long seed;
    private final File folder;

    protected WorldBase(int dim, String name, long seed, File folder) {
        this.dim = dim;
        this.name = name;
        this.seed = seed;
        this.folder = folder;
    }

    public String getName() { return name; }
    public UUID getUID() { return UUID.nameUUIDFromBytes(("mchyper:" + name).getBytes(java.nio.charset.StandardCharsets.UTF_8)); }
    public NamespacedKey getKey() { return NamespacedKey.minecraft(dim == 0 ? "overworld" : dim == 1 ? "the_nether" : "the_end"); }
    public Environment getEnvironment() { return dim == 0 ? Environment.NORMAL : dim == 1 ? Environment.NETHER : Environment.THE_END; }
    public int getMinHeight() { return dim == 0 ? -64 : 0; }
    public int getMaxHeight() { return dim == 0 ? 320 : 256; }
    public int getLogicalHeight() { return dim == 0 ? 384 : dim == 1 ? 128 : 256; }
    public int getSeaLevel() { return dim == 0 ? 63 : dim == 1 ? 32 : 0; }
    public long getSeed() { return seed; }
    public File getWorldFolder() { return folder; }

    public List<Player> getPlayers() {
        ArrayList<Player> here = new ArrayList<>();
        for (Player p : org.bukkit.Bukkit.getServer().getOnlinePlayers()) {
            if (p.getWorld() == this) here.add(p);
        }
        return here;
    }

    public void sendMessage(Component message) {
        for (Player p : getPlayers()) p.sendMessage(message);
    }

    public Block getBlockAt(int x, int y, int z) { return Blocks.at(this, x, y, z); }
    public Block getBlockAt(Location at) { return getBlockAt(at.getBlockX(), at.getBlockY(), at.getBlockZ()); }
    public Material getType(int x, int y, int z) { return getBlockAt(x, y, z).getType(); }
    public Material getType(Location at) { return getBlockAt(at).getType(); }
    public BlockData getBlockData(int x, int y, int z) { return getBlockAt(x, y, z).getBlockData(); }
    public BlockData getBlockData(Location at) { return getBlockAt(at).getBlockData(); }
    public void setType(int x, int y, int z, Material type) { getBlockAt(x, y, z).setType(type); }
    public void setType(Location at, Material type) { getBlockAt(at).setType(type); }
    public void setBlockData(int x, int y, int z, BlockData data) { getBlockAt(x, y, z).setBlockData(data); }
    public void setBlockData(Location at, BlockData data) { getBlockAt(at).setBlockData(data); }

    /** The highest block that is not air, as CraftWorld's heightmap answers. */
    public int getHighestBlockYAt(int x, int z) { return (int) Bridge.ask(Bridge.HIGHEST, dim, x, 0, z, 0); }
    public int getHighestBlockYAt(Location at) { return getHighestBlockYAt(at.getBlockX(), at.getBlockZ()); }
    public Block getHighestBlockAt(int x, int z) { return getBlockAt(x, getHighestBlockYAt(x, z), z); }
    public Block getHighestBlockAt(Location at) { return getHighestBlockAt(at.getBlockX(), at.getBlockZ()); }

    public boolean isChunkGenerated(int x, int z) { return Bridge.chunk(dim, x, z, false); }
    public org.bukkit.Chunk getChunkAt(int x, int z) { return getChunkAt(x, z, true); }
    public org.bukkit.Chunk getChunkAt(Location at) { return getChunkAt(at.getBlockX() >> 4, at.getBlockZ() >> 4); }
    public org.bukkit.Chunk getChunkAt(Block block) { return getChunkAt(block.getX() >> 4, block.getZ() >> 4); }

    public org.bukkit.Chunk getChunkAt(int x, int z, boolean generate) {
        if (generate) Bridge.chunk(dim, x, z, true);
        return Blocks.chunks.apply(this, new int[] {x, z});
    }

    /** Done when asked: the server generates the chunk before the plugin's call returns. */
    public java.util.concurrent.CompletableFuture<org.bukkit.Chunk> getChunkAtAsync(int x, int z, boolean generate, boolean urgent) {
        return java.util.concurrent.CompletableFuture.completedFuture(
                !generate && !isChunkGenerated(x, z) ? null : getChunkAt(x, z, generate));
    }

    public long getGameTime() { return Bridge.world(Bridge.GAME_TIME, dim, 0, 0); }
    public long getTime() { return Math.floorMod(getFullTime(), 24000L); }
    public long getFullTime() { return Bridge.world(Bridge.TIME, dim, 0, 0); }
    public void setTime(long time) {
        long full = getFullTime();
        Bridge.world(Bridge.SET_TIME, dim, (int) (full + Math.floorMod(time - full, 24000L)), 0);
    }
    public boolean hasStorm() { return Bridge.world(Bridge.STORM, dim, 0, 0) != 0; }
    public void setStorm(boolean storm) { Bridge.world(Bridge.SET_STORM, dim, storm ? 1 : 0, 0); }
    public boolean isThundering() { return Bridge.world(Bridge.THUNDER, dim, 0, 0) != 0; }
    public void setThundering(boolean thunder) { Bridge.world(Bridge.SET_THUNDER, dim, thunder ? 1 : 0, 0); }
    public boolean isChunkLoaded(int x, int z) { return Bridge.world(Bridge.CHUNK_LOADED, dim, x, z) != 0; }
    public void save() { Bridge.world(Bridge.SAVE, dim, 0, 0); }
    public void save(boolean flush) { save(); }

    /** The chunks the server holds in memory now. */
    public org.bukkit.Chunk[] getLoadedChunks() {
        int count = (int) Bridge.world(Bridge.LOADED_COUNT, dim, 0, 0);
        org.bukkit.Chunk[] chunks = new org.bukkit.Chunk[count];
        for (int i = 0; i < count; i++) {
            long at = Bridge.world(Bridge.LOADED_AT, dim, i, 0);
            chunks[i] = Blocks.chunks.apply(this, new int[] {(int) (at >> 32), (int) at});
        }
        return chunks;
    }

    /** Tickets as the plugins hold them: a ticketed chunk is loaded when taken, and again on any later access. */
    private final java.util.Map<Long, java.util.Set<org.bukkit.plugin.Plugin>> tickets = new java.util.HashMap<>();
    private static long at(int x, int z) { return (long) x << 32 | z & 0xFFFFFFFFL; }

    public boolean addPluginChunkTicket(int x, int z, org.bukkit.plugin.Plugin plugin) {
        getChunkAt(x, z, true);
        return tickets.computeIfAbsent(at(x, z), k -> new java.util.HashSet<>()).add(plugin);
    }

    public boolean removePluginChunkTicket(int x, int z, org.bukkit.plugin.Plugin plugin) {
        java.util.Set<org.bukkit.plugin.Plugin> held = tickets.get(at(x, z));
        boolean removed = held != null && held.remove(plugin);
        if (held != null && held.isEmpty()) tickets.remove(at(x, z));
        return removed;
    }

    public void removePluginChunkTickets(org.bukkit.plugin.Plugin plugin) {
        tickets.values().forEach(held -> held.remove(plugin));
        tickets.values().removeIf(java.util.Set::isEmpty);
    }

    public java.util.Collection<org.bukkit.plugin.Plugin> getPluginChunkTickets(int x, int z) {
        return java.util.List.copyOf(tickets.getOrDefault(at(x, z), java.util.Set.of()));
    }

    public java.util.Map<org.bukkit.plugin.Plugin, java.util.Collection<org.bukkit.Chunk>> getPluginChunkTickets() {
        java.util.Map<org.bukkit.plugin.Plugin, java.util.Collection<org.bukkit.Chunk>> all = new java.util.HashMap<>();
        tickets.forEach((key, held) -> {
            org.bukkit.Chunk chunk = Blocks.chunks.apply(this, new int[] {(int) (key >> 32), key.intValue()});
            for (org.bukkit.plugin.Plugin plugin : held) all.computeIfAbsent(plugin, k -> new ArrayList<>()).add(chunk);
        });
        return all;
    }

    /**
     * Plugins see players and mobs. The server's dropped items are not handed to them, so while it has any, a
     * query they could answer fails instead of leaving them out.
     */
    private <T> List<T> entities(java.util.function.Predicate<Class<?>> wanted) {
        List<T> found = new ArrayList<>();
        for (Player p : getPlayers()) {
            if (wanted.test(p.getClass())) {
                @SuppressWarnings("unchecked") T one = (T) p;
                found.add(one);
            }
        }
        if (dim == 0) {
            for (org.bukkit.entity.LivingEntity mob : Mobs.all()) {
                if (wanted.test(mob.getClass())) {
                    @SuppressWarnings("unchecked") T one = (T) mob;
                    found.add(one);
                }
            }
        }
        if (wanted.test(org.bukkit.entity.Item.class)) {
            for (org.bukkit.entity.Item item : Drops.all(dim)) {
                @SuppressWarnings("unchecked") T one = (T) item;
                found.add(one);
            }
        }
        return found;
    }

    public List<org.bukkit.entity.Entity> getEntities() { return entities(c -> true); }
    public List<org.bukkit.entity.LivingEntity> getLivingEntities() {
        return entities(org.bukkit.entity.LivingEntity.class::isAssignableFrom);
    }

    public java.util.Collection<org.bukkit.entity.Entity> getNearbyEntities(Location at, double dx, double dy, double dz) {
        return getNearbyEntities(org.bukkit.util.BoundingBox.of(at, dx, dy, dz), null);
    }

    public java.util.Collection<org.bukkit.entity.Entity> getNearbyEntities(Location at, double dx, double dy, double dz,
            java.util.function.Predicate<? super org.bukkit.entity.Entity> filter) {
        return getNearbyEntities(org.bukkit.util.BoundingBox.of(at, dx, dy, dz), filter);
    }

    public java.util.Collection<org.bukkit.entity.Entity> getNearbyEntities(org.bukkit.util.BoundingBox box,
            java.util.function.Predicate<? super org.bukkit.entity.Entity> filter) {
        return getEntities().stream().filter(e -> box.contains(e.getLocation().toVector()) && (filter == null || filter.test(e))).toList();
    }

    private java.util.stream.Stream<org.bukkit.entity.Player> within(double x, double y, double z, double range) {
        return getPlayers().stream().filter(p -> p.getLocation().toVector().distanceSquared(new org.bukkit.util.Vector(x, y, z)) <= range * range);
    }

    public void playSound(Location at, org.bukkit.Sound sound, float volume, float pitch) {
        playSound(at, sound, org.bukkit.SoundCategory.MASTER, volume, pitch);
    }
    public void playSound(Location at, String sound, float volume, float pitch) {
        playSound(at, sound, org.bukkit.SoundCategory.MASTER, volume, pitch);
    }
    public void playSound(Location at, org.bukkit.Sound sound, org.bukkit.SoundCategory category, float volume, float pitch) {
        playSound(at, sound.getKey().toString(), category, volume, pitch);
    }
    public void playSound(Location at, String sound, org.bukkit.SoundCategory category, float volume, float pitch) {
        within(at.getX(), at.getY(), at.getZ(), 16 * Math.max(volume, 1)).forEach(p -> p.playSound(at, sound, category, volume, pitch));
    }

    public <T> void spawnParticle(org.bukkit.Particle particle, java.util.List<org.bukkit.entity.Player> receivers,
            org.bukkit.entity.Player source, double x, double y, double z, int count, double dx, double dy, double dz,
            double extra, T data, boolean force) {
        var packet = new net.minecraft.network.protocol.game.ClientboundLevelParticlesPacket(
                org.bukkit.craftbukkit.CraftParticle.createParticleParam(particle, data), force, x, y, z,
                (float) dx, (float) dy, (float) dz, (float) extra, count);
        var to = receivers != null ? receivers.stream() : within(x, y, z, force ? 512 : 32);
        to.forEach(p -> Packets.send((PlayerBase) p, packet));
    }
    public <T> void spawnParticle(org.bukkit.Particle particle, double x, double y, double z, int count, double dx, double dy,
            double dz, double extra, T data, boolean force) {
        spawnParticle(particle, null, null, x, y, z, count, dx, dy, dz, extra, data, force);
    }
    public <T> void spawnParticle(org.bukkit.Particle particle, double x, double y, double z, int count, double dx, double dy,
            double dz, double extra, T data) {
        spawnParticle(particle, x, y, z, count, dx, dy, dz, extra, data, false);
    }
    public void spawnParticle(org.bukkit.Particle particle, double x, double y, double z, int count, double dx, double dy,
            double dz, double extra) {
        spawnParticle(particle, x, y, z, count, dx, dy, dz, extra, null);
    }
    public <T> void spawnParticle(org.bukkit.Particle particle, double x, double y, double z, int count, double dx, double dy,
            double dz, T data) {
        spawnParticle(particle, x, y, z, count, dx, dy, dz, 1, data);
    }
    public void spawnParticle(org.bukkit.Particle particle, double x, double y, double z, int count, double dx, double dy, double dz) {
        spawnParticle(particle, x, y, z, count, dx, dy, dz, 1, null);
    }
    public <T> void spawnParticle(org.bukkit.Particle particle, double x, double y, double z, int count, T data) {
        spawnParticle(particle, x, y, z, count, 0, 0, 0, 1, data);
    }
    public void spawnParticle(org.bukkit.Particle particle, double x, double y, double z, int count) {
        spawnParticle(particle, x, y, z, count, 0, 0, 0, 1, null);
    }
    public <T> void spawnParticle(org.bukkit.Particle particle, Location at, int count, double dx, double dy, double dz,
            double extra, T data, boolean force) {
        spawnParticle(particle, at.getX(), at.getY(), at.getZ(), count, dx, dy, dz, extra, data, force);
    }
    public <T> void spawnParticle(org.bukkit.Particle particle, Location at, int count, double dx, double dy, double dz,
            double extra, T data) {
        spawnParticle(particle, at, count, dx, dy, dz, extra, data, false);
    }
    public void spawnParticle(org.bukkit.Particle particle, Location at, int count, double dx, double dy, double dz, double extra) {
        spawnParticle(particle, at, count, dx, dy, dz, extra, null);
    }
    public <T> void spawnParticle(org.bukkit.Particle particle, Location at, int count, double dx, double dy, double dz, T data) {
        spawnParticle(particle, at, count, dx, dy, dz, 1, data);
    }
    public void spawnParticle(org.bukkit.Particle particle, Location at, int count, double dx, double dy, double dz) {
        spawnParticle(particle, at, count, dx, dy, dz, 1, null);
    }
    public <T> void spawnParticle(org.bukkit.Particle particle, Location at, int count, T data) {
        spawnParticle(particle, at, count, 0, 0, 0, 1, data);
    }
    public void spawnParticle(org.bukkit.Particle particle, Location at, int count) {
        spawnParticle(particle, at, count, 0, 0, 0, 1, null);
    }

    public org.bukkit.entity.Item dropItem(Location at, org.bukkit.inventory.ItemStack item) {
        return Drops.drop(this, at, item, null, false);
    }

    public org.bukkit.entity.Item dropItem(Location at, org.bukkit.inventory.ItemStack item,
            java.util.function.Consumer<? super org.bukkit.entity.Item> before) {
        return Drops.drop(this, at, item, before, false);
    }

    public org.bukkit.entity.Item dropItemNaturally(Location at, org.bukkit.inventory.ItemStack item) {
        return Drops.drop(this, at, item, null, true);
    }

    public org.bukkit.entity.Item dropItemNaturally(Location at, org.bukkit.inventory.ItemStack item,
            java.util.function.Consumer<? super org.bukkit.entity.Item> before) {
        return Drops.drop(this, at, item, before, true);
    }

    public <T extends org.bukkit.entity.Entity> java.util.Collection<T> getEntitiesByClass(Class<T> type) {
        if (org.bukkit.entity.Player.class.isAssignableFrom(type)) {
            return getPlayers().stream().filter(type::isInstance).map(type::cast).toList();
        }
        return entities(type::isAssignableFrom);
    }

    public java.util.Collection<org.bukkit.entity.Entity> getEntitiesByClasses(Class<?>... types) {
        return entities(c -> java.util.Arrays.stream(types).anyMatch(t -> t.isAssignableFrom(c)));
    }

    public org.bukkit.entity.Entity spawnEntity(Location at, org.bukkit.entity.EntityType type) { return Mobs.spawn(this, at, type); }

    public <T extends org.bukkit.entity.Entity> T spawn(Location at, Class<T> type) {
        for (org.bukkit.entity.EntityType one : org.bukkit.entity.EntityType.values()) {
            if (one.getEntityClass() == type) return type.cast(Mobs.spawn(this, at, one));
        }
        throw Log.missing("World.spawn " + type.getSimpleName());
    }

    /** A spawn a plugin gave the Nether or the End, which the game itself never uses. */
    private Location otherSpawn;

    public boolean setSpawnLocation(int x, int y, int z) {
        if (dim == 0) Bridge.ask(Bridge.SPAWN, 3, x, y, z, 0);
        else otherSpawn = new Location(this, x, y, z);
        return true;
    }
    public boolean setSpawnLocation(int x, int y, int z, float angle) { return setSpawnLocation(x, y, z); }
    public boolean setSpawnLocation(Location at) { return setSpawnLocation(at.getBlockX(), at.getBlockY(), at.getBlockZ()); }

    public Location getSpawnLocation() {
        if (otherSpawn != null) return otherSpawn.clone();
        return new Location(this, Double.longBitsToDouble(Bridge.ask(Bridge.SPAWN, 0, 0, 0, 0, 0)),
                Double.longBitsToDouble(Bridge.ask(Bridge.SPAWN, 1, 0, 0, 0, 0)),
                Double.longBitsToDouble(Bridge.ask(Bridge.SPAWN, 2, 0, 0, 0, 0)));
    }

    public String toString() { return "CraftWorld{name=" + name + '}'; }


    public boolean isChunkLoaded(org.bukkit.Chunk chunk) { return isChunkLoaded(chunk.getX(), chunk.getZ()); }
    public org.bukkit.generator.ChunkGenerator getGenerator() { return null; }

    public int getHighestBlockYAt(int x, int z, org.bukkit.HeightMap map) {
        var matches = net.minecraft.world.level.levelgen.Heightmap.Types.valueOf(map.name()).isOpaque();
        for (int y = getMaxHeight() - 1; y >= getMinHeight(); y--) {
            if (matches.test(((org.bukkit.craftbukkit.block.data.CraftBlockData) getBlockAt(x, y, z).getBlockData()).getState())) return y;
        }
        return getMinHeight() - 1;
    }
    public int getHighestBlockYAt(Location at, org.bukkit.HeightMap map) { return getHighestBlockYAt(at.getBlockX(), at.getBlockZ(), map); }
    public Block getHighestBlockAt(int x, int z, org.bukkit.HeightMap map) { return getBlockAt(x, getHighestBlockYAt(x, z, map), z); }
    public Block getHighestBlockAt(Location at, org.bukkit.HeightMap map) { return getHighestBlockAt(at.getBlockX(), at.getBlockZ(), map); }

    public java.util.Collection<org.bukkit.entity.Entity> getNearbyEntities(org.bukkit.util.BoundingBox box) {
        return getEntities().stream().filter(e -> box.overlaps(e.getBoundingBox())).toList();
    }

    @Deprecated
    @SuppressWarnings("unchecked")
    public <T extends org.bukkit.entity.Entity> java.util.Collection<T> getEntitiesByClass(Class<T>... types) {
        return (java.util.Collection<T>) getEntitiesByClasses(types);
    }

    public void playEffect(Location at, org.bukkit.Effect effect, int data) { playEffect(at, effect, data, 64); }
    public void playEffect(Location at, org.bukkit.Effect effect, int data, int radius) {
        var packet = new net.minecraft.network.protocol.game.ClientboundLevelEventPacket(effect.getId(),
                new net.minecraft.core.BlockPos(at.getBlockX(), at.getBlockY(), at.getBlockZ()), data, false);
        for (Player p : getPlayers()) {
            if (radius > 0 && p.getLocation().toVector().distanceSquared(at.toVector()) > (double) radius * radius) continue;
            Packets.send((PlayerBase) p, packet);
        }
    }
    public <T> void playEffect(Location at, org.bukkit.Effect effect, T data) { playEffect(at, effect, data, 64); }
    public <T> void playEffect(Location at, org.bukkit.Effect effect, T data, int radius) {
        if (data != null) {
            if (effect.getData() == null || !effect.getData().isAssignableFrom(data.getClass())) {
                throw new IllegalArgumentException("Wrong kind of data for the " + effect + " effect");
            }
        }
        playEffect(at, effect, org.bukkit.craftbukkit.CraftEffect.getDataValue(effect, data), radius);
    }
}
