package net.minecraft.world.level.levelgen;

import com.mojang.serialization.Lifecycle;
import java.io.*;
import java.lang.reflect.*;
import java.nio.file.*;
import java.util.*;
import java.util.regex.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.*;
import net.minecraft.server.Bootstrap;
import net.minecraft.tags.TagKey;
import net.minecraft.util.RandomSource;
import net.minecraft.world.entity.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.placement.PlacedFeature;
import net.minecraft.world.level.levelgen.structure.*;
import net.minecraft.world.level.material.*;

/**
 * Chunks with the game's own features and structures in them, written to a file. No server. Arguments: file, seed, features_1211.blood,
 * structures_1211.blood, chunks a biome, and perhaps the only biomes to look for, or `+` and the only structures: then it takes the chunks of
 * that many of each. Of each biome it takes that many chunks, gives each and its eight neighbours the features the table has ported, x then z,
 * and writes the middle one: blocks, what is to settle, the ticks asked for, and what is filled from which loot. With `-Dworld=nether` or
 * `-Dworld=end` it is of that world and has all of its features; of the End also the chunks of its towers and platform and
 * of three gateways.
 */
public class FeatureCheck {
    static final class Made { ProtoChunk c; boolean grown; final List<int[]> ticks = new ArrayList<>(); final Set<Long> asked = new HashSet<>(); final List<Object[]> mobs = new ArrayList<>(); }
    /** Mobs that only say what they are and where they were put; a real one needs a running level. */
    interface Shy { String kind(); }
    static final ThreadLocal<double[]> LAST = new ThreadLocal<>();
    static RegistryAccess blocks;
    static final class ShyWitch extends net.minecraft.world.entity.monster.Witch implements Shy { ShyWitch() { super(null, null); } public String kind() { return "minecraft:witch"; } @Override public void load(net.minecraft.nbt.CompoundTag c) { } @Override public void setPersistenceRequired() { } @Override public void moveTo(double x, double y, double z, float a, float b) { LAST.set(new double[]{x, y, z}); } @Override public SpawnGroupData finalizeSpawn(ServerLevelAccessor l, net.minecraft.world.DifficultyInstance d, MobSpawnType t, SpawnGroupData g) { return null; } }
    static final class ShyCat extends net.minecraft.world.entity.animal.Cat implements Shy { ShyCat() { super(null, null); } public String kind() { return "minecraft:cat"; } @Override public void load(net.minecraft.nbt.CompoundTag c) { } @Override public void setPersistenceRequired() { } @Override public void moveTo(double x, double y, double z, float a, float b) { LAST.set(new double[]{x, y, z}); } @Override public SpawnGroupData finalizeSpawn(ServerLevelAccessor l, net.minecraft.world.DifficultyInstance d, MobSpawnType t, SpawnGroupData g) { return null; } }
    static final class ShyDrowned extends net.minecraft.world.entity.monster.Drowned implements Shy { ShyDrowned() { super(null, null); } public String kind() { return "minecraft:drowned"; } @Override public void load(net.minecraft.nbt.CompoundTag c) { } @Override public void setPersistenceRequired() { } @Override public void moveTo(double x, double y, double z, float a, float b) { LAST.set(new double[]{x, y, z}); } @Override public SpawnGroupData finalizeSpawn(ServerLevelAccessor l, net.minecraft.world.DifficultyInstance d, MobSpawnType t, SpawnGroupData g) { return null; } }

    static final class ShyEvoker extends net.minecraft.world.entity.monster.Evoker implements Shy { ShyEvoker() { super(null, null); } public String kind() { return "minecraft:evoker"; } @Override public void setPersistenceRequired() { } @Override public void moveTo(double x, double y, double z, float a, float b) { LAST.set(new double[]{x, y, z}); } @Override public SpawnGroupData finalizeSpawn(ServerLevelAccessor l, net.minecraft.world.DifficultyInstance d, MobSpawnType t, SpawnGroupData g) { return null; } }
    static final class ShyVindicator extends net.minecraft.world.entity.monster.Vindicator implements Shy { ShyVindicator() { super(null, null); } public String kind() { return "minecraft:vindicator"; } @Override public void setPersistenceRequired() { } @Override public void moveTo(double x, double y, double z, float a, float b) { LAST.set(new double[]{x, y, z}); } @Override public SpawnGroupData finalizeSpawn(ServerLevelAccessor l, net.minecraft.world.DifficultyInstance d, MobSpawnType t, SpawnGroupData g) { return null; } }
    static final class ShyAllay extends net.minecraft.world.entity.animal.allay.Allay implements Shy { ShyAllay() { super(null, null); } public String kind() { return "minecraft:allay"; } @Override public void setPersistenceRequired() { } @Override public void moveTo(double x, double y, double z, float a, float b) { LAST.set(new double[]{x, y, z}); } @Override public SpawnGroupData finalizeSpawn(ServerLevelAccessor l, net.minecraft.world.DifficultyInstance d, MobSpawnType t, SpawnGroupData g) { return null; } }
    static final class ShyElder extends net.minecraft.world.entity.monster.ElderGuardian implements Shy { ShyElder() { super(null, null); } public String kind() { return "minecraft:elder_guardian"; } @Override public void setPersistenceRequired() { } @Override public void moveTo(double x, double y, double z, float a, float b) { LAST.set(new double[]{x, y, z}); } @Override public SpawnGroupData finalizeSpawn(ServerLevelAccessor l, net.minecraft.world.DifficultyInstance d, MobSpawnType t, SpawnGroupData g) { return null; } @Override public void heal(float by) { } @Override public double getAttributeValue(Holder<net.minecraft.world.entity.ai.attributes.Attribute> a) { return 0.0; } }
    static final class ShyShulker extends net.minecraft.world.entity.monster.Shulker implements Shy { ShyShulker() { super(null, null); } public String kind() { return "minecraft:shulker"; } @Override public void setPos(double x, double y, double z) { LAST.set(new double[]{x, y, z}); } }
    static final class Nobody extends net.minecraft.server.dedicated.DedicatedPlayerList { Nobody() { super(null, null, null); } @Override public void broadcast(net.minecraft.world.entity.player.Player p, double x, double y, double z, double far, ResourceKey<Level> in, net.minecraft.network.protocol.Packet<?> k) { } }
    static final String WORLD = System.getProperty("world", "overworld"); static final boolean OVER = WORLD.equals("overworld");
    static final int LOW = OVER ? -64 : 0, TALL = OVER ? 384 : 256;
    static final class ShyCrystal extends net.minecraft.world.entity.boss.enderdragon.EndCrystal implements Shy { ShyCrystal() { super(null, null); } public String kind() { return "minecraft:end_crystal " + Math.round(turn * 1000.0); } @Override public void setBeamTarget(BlockPos p) { } @Override public void setInvulnerable(boolean b) { } @Override public void moveTo(double x, double y, double z, float a, float b) { LAST.set(new double[]{x, y, z}); turn = a; } float turn; @Override public BlockPos blockPosition() { double[] l = LAST.get(); return BlockPos.containing(l[0], l[1], l[2]); } }
    static HolderLookup.Provider all; static long seed; static RandomState rs; static Holder<NoiseGeneratorSettings> settings; static NoiseBasedChunkGenerator gen; static BiomeSource src;
    static MappedRegistry<Biome> reg; static LevelHeightAccessor h = LevelHeightAccessor.create(LOW, TALL); static BiomeManager zoom;
    /** The chunks of the sample a thread is at. */
    static final ThreadLocal<Map<ChunkPos, List<StructureStart>>> starts = ThreadLocal.withInitial(HashMap::new);
    static final ThreadLocal<Map<ChunkPos, Made>> made = ThreadLocal.withInitial(HashMap::new); static final ThreadLocal<Set<ChunkPos>> done = ThreadLocal.withInitial(HashSet::new);
    static final List<net.minecraft.world.level.levelgen.carver.ConfiguredWorldCarver<?>> carvers = new ArrayList<>(); static Method fill; static Field pick;

    /** The game's block and fluid tags, which a server binds when it loads its data. */
    static <T> void bind(Registry<T> r, String dir) throws Exception {
        Map<TagKey<T>, List<Holder<T>>> m = new HashMap<>();
        try (var fs = FileSystems.newFileSystem(Path.of(java.net.URI.create(Block.class.getResource("/data/minecraft/tags/" + dir + (dir.equals("fluid") ? "/water.json" : "/logs.json")).toString().replaceAll("^jar:|!.*", ""))))) {
            Path root = fs.getPath("/data/minecraft/tags/" + dir);
            for (Path p : (Iterable<Path>) Files.walk(root).filter(q -> q.toString().endsWith(".json"))::iterator) {
                String n = root.relativize(p).toString().replace(".json", "");
                Set<Holder<T>> l = new LinkedHashSet<>(); read(r, root, n, l);
                m.put(TagKey.create(r.key(), ResourceLocation.withDefaultNamespace(n)), List.copyOf(l));
            }
        }
        r.bindTags(m);
    }
    static <T> void read(Registry<T> r, Path root, String n, Set<Holder<T>> into) throws Exception {
        for (var v : com.google.gson.JsonParser.parseString(Files.readString(root.resolve(n + ".json"))).getAsJsonObject().getAsJsonArray("values")) {
            String s = v.getAsString();
            if (s.startsWith("#")) read(r, root, s.substring(s.indexOf(':') + 1), into); else into.add(r.getHolder(ResourceLocation.parse(s)).get());
        }
    }

    static Made carved(ChunkPos p) {
        return made.get().computeIfAbsent(p, q -> { try {
            Made m = new Made(); ProtoChunk c = m.c = new ProtoChunk(p, UpgradeData.EMPTY, h, reg, null);
            Thread t = new Thread(() -> c.fillBiomesFromNoise(src, rs.sampler())); t.start(); t.join();
            c.setPersistedStatus(ChunkStatus.BIOMES);
            return m;
        } catch (Exception e) { throw new RuntimeException(e); } });
    }
    /** `Beardifier.forStructuresInChunk`, of what begins near. */
    static DensityFunctions.BeardifierOrMarker room(ChunkPos p) {
        var pieces = new it.unimi.dsi.fastutil.objects.ObjectArrayList<Beardifier.Rigid>(); var seams = new it.unimi.dsi.fastutil.objects.ObjectArrayList<net.minecraft.world.level.levelgen.structure.pools.JigsawJunction>();
        int bx = p.getMinBlockX(), bz = p.getMinBlockZ();
        for (int x = p.x - 8; x <= p.x + 8; x++) for (int z = p.z - 8; z <= p.z + 8; z++) for (StructureStart t : begun(new ChunkPos(x, z))) {
            TerrainAdjustment how = t.getStructure().terrainAdaptation(); if (how == TerrainAdjustment.NONE || !t.getBoundingBox().intersects(bx, bz, bx + 15, bz + 15)) continue;
            for (StructurePiece q : t.getPieces()) if (q.isCloseToChunk(p, 12)) {
                if (!(q instanceof PoolElementStructurePiece e)) { pieces.add(new Beardifier.Rigid(q.getBoundingBox(), how, 0)); continue; }
                if (e.getElement().getProjection() == net.minecraft.world.level.levelgen.structure.pools.StructureTemplatePool.Projection.RIGID) pieces.add(new Beardifier.Rigid(e.getBoundingBox(), how, e.getGroundLevelDelta()));
                for (var j : e.getJunctions()) if (j.getSourceX() > bx - 12 && j.getSourceZ() > bz - 12 && j.getSourceX() < bx + 27 && j.getSourceZ() < bz + 27) seams.add(j);
            }
        }
        return new Beardifier(pieces.iterator(), seams.iterator());
    }
    static Made ground(ChunkPos p) {
        Made m = carved(p);
        if (!done.get().add(p)) return m;
        ProtoChunk c = m.c;
        try {
            c.getOrCreateNoiseChunk(k -> { try { return NoiseChunk.forChunk(k, rs, room(p), settings.value(), ((java.util.function.Supplier<Aquifer.FluidPicker>) pick.get(gen)).get(), Blender.empty()); } catch (Exception e) { throw new RuntimeException(e); } });
            { int cell = settings.value().noiseSettings().getCellHeight(); fill.invoke(gen, Blender.empty(), null, rs, c, LOW / cell, settings.value().noiseSettings().height() / cell); }
        } catch (Exception e) { throw new RuntimeException(e); }
        gen.buildSurface(c, new WorldGenerationContext(gen, h), rs, null, zoom, reg, Blender.empty());
        var random = new WorldgenRandom(new LegacyRandomSource(0L)); NoiseChunk nc = c.getOrCreateNoiseChunk(null);
        var ctx = new net.minecraft.world.level.levelgen.carver.CarvingContext(gen, new RegistryAccess.ImmutableRegistryAccess(List.of(reg)), h, nc, rs, settings.value().surfaceRule());
        CarvingMask mask = c.getOrCreateCarvingMask(GenerationStep.Carving.AIR);
        for (int dx = -8; dx <= 8; dx++) for (int dz = -8; dz <= 8; dz++) { ChunkPos q = new ChunkPos(p.x + dx, p.z + dz);
            for (int i = 0; i < carvers.size(); i++) { random.setLargeFeatureSeed(seed + i, q.x, q.z); if (carvers.get(i).isStartChunk(random)) carvers.get(i).carve(ctx, c, zoom::getBiome, random, nc.aquifer(), q, mask); } }
        c.setPersistedStatus(ChunkStatus.CARVERS);
        Heightmap.primeHeightmaps(c, EnumSet.of(Heightmap.Types.MOTION_BLOCKING, Heightmap.Types.MOTION_BLOCKING_NO_LEAVES, Heightmap.Types.OCEAN_FLOOR, Heightmap.Types.WORLD_SURFACE));
        return m;
    }

    /** The structures ported so far by their step, and in the order the game numbers them in it. */
    static final List<List<Structure>> raised = new ArrayList<>(); static final Map<Structure, String> called = new IdentityHashMap<>(); static final Map<Structure, Integer> order = new IdentityHashMap<>();
    static ChunkGeneratorStructureState places; static StructureManager manager; static RegistryAccess access;
    static <T> void tag(HolderSet<Biome> s, Map<String, Holder.Reference<Biome>> by, Map<Holder.Reference<Biome>, Set<TagKey<Biome>>> tags) throws Exception {
        if (s.unwrapKey().isEmpty()) return;
        TagKey<Biome> k = s.unwrapKey().get(); Set<String> in = new LinkedHashSet<>(); biomes(k.location().getPath(), in);
        List<Holder<Biome>> l = new ArrayList<>(); for (String n : in) { l.add(by.get(n)); tags.computeIfAbsent(by.get(n), x -> new HashSet<>()).add(k); }
        Method b = HolderSet.Named.class.getDeclaredMethod("bind", List.class); b.setAccessible(true); b.invoke(s, l);
    }
    static void biomes(String tag, Set<String> into) throws Exception {
        try (var in = Block.class.getResourceAsStream("/data/minecraft/tags/worldgen/biome/" + tag + ".json")) {
            for (var v : com.google.gson.JsonParser.parseReader(new InputStreamReader(in)).getAsJsonObject().getAsJsonArray("values")) { String s = v.getAsString(); if (s.startsWith("#")) biomes(s.substring(s.indexOf(':') + 1), into); else into.add(s); }
        }
    }
    @SuppressWarnings("unchecked")
    static void plan(String table) throws Exception {
        String[] names = list(table, "STRUCTURE_NAMES"), kinds = list(table, "STRUCTURE_KINDS"); Set<String> has = new HashSet<>();
        for (int i = 0; i < names.length; i++) if (!kinds[i].equals("0")) has.add(names[i].replace("\"", ""));
        for (var s : GenerationStep.Decoration.values()) raised.add(new ArrayList<>());
        TreeMap<String, Structure> byFile = new TreeMap<>();
        all.lookupOrThrow(Registries.STRUCTURE).listElements().forEach(x -> byFile.put(x.key().location().getPath() + ".json", x.value()));
        Map<String, Holder.Reference<Biome>> by = new HashMap<>(); Map<Holder.Reference<Biome>, Set<TagKey<Biome>>> tags = new IdentityHashMap<>();
        all.lookupOrThrow(Registries.BIOME).listElements().forEach(x -> by.put(x.key().location().toString(), x));
        Map<Integer, Integer> count = new HashMap<>();
        for (var e : byFile.entrySet()) {
            Structure s = e.getValue(); String n = e.getKey().replace(".json", "");
            order.put(s, count.merge(s.step().ordinal(), 1, Integer::sum) - 1); called.put(s, n); tag(s.biomes(), by, tags);
            if (has.contains(n)) raised.get(s.step().ordinal()).add(s);
        }
        biomes("mineshaft_blocking", new HashSet<>());
        Set<String> no = new HashSet<>(); biomes("mineshaft_blocking", no); for (String n : no) tags.computeIfAbsent(by.get(n), x -> new HashSet<>()).add(net.minecraft.tags.BiomeTags.MINESHAFT_BLOCKING);
        Set<String> sea = new HashSet<>(); biomes("required_ocean_monument_surrounding", sea); for (String n : sea) tags.computeIfAbsent(by.get(n), x -> new HashSet<>()).add(net.minecraft.tags.BiomeTags.REQUIRED_OCEAN_MONUMENT_SURROUNDING);
        all.lookupOrThrow(Registries.STRUCTURE_SET).listElements().toList().forEach(x -> { try { if (x.value().placement() instanceof net.minecraft.world.level.levelgen.structure.placement.ConcentricRingsStructurePlacement y) tag(y.preferredBiomes(), by, tags); } catch (Exception z) { throw new RuntimeException(z); } });
        Method b = Holder.Reference.class.getDeclaredMethod("bindTags", Collection.class); b.setAccessible(true); for (var e : tags.entrySet()) b.invoke(e.getKey(), e.getValue());
        List<Holder<StructureSet>> sets = new ArrayList<>();
        all.lookupOrThrow(Registries.STRUCTURE_SET).listElements().forEach(x -> { if (has.contains(called.get(x.value().structures().get(0).structure().value()))) sets.add(x); });
        Constructor<?> c = ChunkGeneratorStructureState.class.getDeclaredConstructor(RandomState.class, BiomeSource.class, long.class, long.class, List.class); c.setAccessible(true);
        places = (ChunkGeneratorStructureState) c.newInstance(rs, src, seed, seed, sets);
        // a tag nobody loaded cannot be listed, which the game does before it draws the rings; what it draws does not hang on that
        Method draw = ChunkGeneratorStructureState.class.getDeclaredMethod("generateRingPositions", Holder.class, net.minecraft.world.level.levelgen.structure.placement.ConcentricRingsStructurePlacement.class); draw.setAccessible(true);
        Field drawn = ChunkGeneratorStructureState.class.getDeclaredField("ringPositions"), ready = ChunkGeneratorStructureState.class.getDeclaredField("hasGeneratedPositions"); drawn.setAccessible(true); ready.setAccessible(true);
        for (var x : sets) if (x.value().placement() instanceof net.minecraft.world.level.levelgen.structure.placement.ConcentricRingsStructurePlacement y) ((Map<Object, Object>) drawn.get(places)).put(y, draw.invoke(places, x, y));
        ready.set(places, true);
        manager = new StructureManager(null, new WorldOptions(seed, true, false), null);
        var pools = new MappedRegistry<net.minecraft.world.level.levelgen.structure.pools.StructureTemplatePool>(Registries.TEMPLATE_POOL, Lifecycle.stable());
        all.lookupOrThrow(Registries.TEMPLATE_POOL).listElements().forEach(x -> pools.register(x.key(), x.value(), RegistrationInfo.BUILT_IN)); pools.freeze();
        access = new RegistryAccess.ImmutableRegistryAccess(List.of(reg, pools));
    }
    /** What the game begins in a chunk. */
    static List<StructureStart> begun(ChunkPos p) {
        return starts.get().computeIfAbsent(p, q -> {
            ProtoChunk c = new ProtoChunk(q, UpgradeData.EMPTY, h, reg, null);
            // a fortress and a city count what they have in fields all threads share
            synchronized (places) { gen.createStructures(access, places, manager, c, templates.getServer().getStructureManager()); }
            List<StructureStart> l = c.getAllStarts().values().stream().filter(StructureStart::isValid).toList();
            return l;
        });
    }

    /** What the game's region of chunks does for the one at `mid`. */
    static WorldGenLevel level(ChunkPos mid) {
        RandomSource loose = rs.getOrCreateRandomFactory(ResourceLocation.withDefaultNamespace("worldgen_region_random")).at(mid.getWorldPosition());
        InvocationHandler on = (me, m, v) -> {
            BlockPos at = v != null && v.length > 0 && v[0] instanceof BlockPos b ? b : null;
            switch (m.getName()) {
                // chunks further out have only their structures begun, so they are still blank
                case "getBlockState": return !writes(mid, at) ? Blocks.AIR.defaultBlockState() : near(mid, at).c.getBlockState(at);
                case "getFluidState": return !writes(mid, at) ? Fluids.EMPTY.defaultFluidState() : near(mid, at).c.getFluidState(at);
                case "isStateAtPosition": return ((java.util.function.Predicate<BlockState>) v[1]).test(near(mid, at).c.getBlockState(at));
                case "isFluidAtPosition": return ((java.util.function.Predicate<FluidState>) v[1]).test(near(mid, at).c.getFluidState(at));
                case "ensureCanWrite": return writes(mid, at);
                case "setBlock": {
                    if (!writes(mid, at)) return false;
                    ProtoChunk c = near(mid, at).c; BlockState s = (BlockState) v[1], old = c.setBlockState(at, s, false);
                    if (s.hasBlockEntity()) { if (c.getBlockEntity(at) == null || !c.getBlockEntity(at).getType().isValid(s)) c.setBlockEntity(((EntityBlock) s.getBlock()).newBlockEntity(at.immutable(), s)); } else if (old != null && old.hasBlockEntity()) c.removeBlockEntity(at);
                    if (s.hasPostProcess((BlockGetter) me, at)) c.markPosForPostprocessing(at);
                    return true;
                }
                case "scheduleTick": {
                    Made in = near(mid, at); boolean fluid = v[1] instanceof Fluid; int what = fluid ? Block.getId(((Fluid) v[1]).defaultFluidState().createLegacyBlock()) : Block.getId(((Block) v[1]).defaultBlockState());
                    if (in.asked.add(at.asLong() * 31 + what * 2 + (fluid ? 1 : 0))) in.ticks.add(new int[]{at.getY() + 64 << 8 | (at.getZ() & 15) << 4 | at.getX() & 15, fluid ? -what : what});
                    return null;
                }
                case "getBlockEntity": { BlockEntity e = near(mid, at).c.getBlockEntity(at); return v.length == 1 ? e : Optional.ofNullable(e).filter(x -> x.getType() == v[1]); }
                case "getBiome": return zoom.getBiome(at);
                case "getHeight": return v == null ? TALL : !writes(mid, new BlockPos((Integer) v[1], 0, (Integer) v[2])) ? LOW : near(mid, new BlockPos((Integer) v[1], 0, (Integer) v[2])).c.getHeight((Heightmap.Types) v[0], (Integer) v[1], (Integer) v[2]) + 1;
                case "getMinBuildHeight": return LOW;
                case "getSeed": return seed;
                case "getSeaLevel": return gen.getSeaLevel();
                case "getRandom": return loose;
                case "getChunk": return at != null ? near(mid, at).c : ground(new ChunkPos((Integer) v[0], (Integer) v[1])).c;
                case "getLevel": return templates;
                case "getBrightness": return OVER && v[0] == LightLayer.SKY ? 15 : 0;
                case "getRawBrightness": return OVER ? 15 : 0;
                case "levelEvent", "gameEvent", "playSound": return null;
                case "addFreshEntity":
                    if (v[0] instanceof Shy y) { double[] to = LAST.get(); near(mid, BlockPos.containing(to[0], to[1], to[2])).mobs.add(new Object[]{y.kind(), to}); }
                    else if (v[0] instanceof net.minecraft.world.entity.decoration.ItemFrame f) near(mid, f.blockPosition()).mobs.add(new Object[]{"minecraft:item_frame " + Math.round(f.getYRot() * 1000.0), new double[]{f.getX(), f.getY(), f.getZ()}});
                    return true;
                case "addFreshEntityWithPassengers": { Entity e = (Entity) v[0]; double[] to = e instanceof Shy ? LAST.get() : new double[]{e.getX(), e.getY(), e.getZ()}; near(mid, BlockPos.containing(to[0], to[1], to[2])).mobs.add(new Object[]{e instanceof Shy s ? s.kind() : EntityType.getKey(e.getType()).toString(), to}); return null; }
                case "registryAccess": return blocks;
                case "enabledFeatures": return net.minecraft.world.flag.FeatureFlags.DEFAULT_FLAGS;
                case "getCurrentDifficultyAt": return new net.minecraft.world.DifficultyInstance(net.minecraft.world.Difficulty.NORMAL, 0L, 0L, 0.0F);
                case "getEntities", "getEntitiesOfClass": return List.of();
                case "isClientSide": return false;
                case "dimensionType": return all.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(net.minecraft.world.level.dimension.BuiltinDimensionTypes.OVERWORLD).value();
                default:
                    if (m.isDefault()) return InvocationHandler.invokeDefault(me, m, v);
                    throw new IllegalStateException(m.toString());
            }
        };
        return (WorldGenLevel) Proxy.newProxyInstance(FeatureCheck.class.getClassLoader(), new Class<?>[]{WorldGenLevel.class}, on);
    }
    /** A level that knows only the game's templates. */
    static net.minecraft.server.level.ServerLevel templates;
    static void learn() throws Exception {
        Field u = sun.misc.Unsafe.class.getDeclaredField("theUnsafe"); u.setAccessible(true); var unsafe = (sun.misc.Unsafe) u.get(null);
        Map<ResourceLocation, Optional<net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplate>> known = new java.util.concurrent.ConcurrentHashMap<>();
        try (var fs = FileSystems.newFileSystem(Path.of(java.net.URI.create(Block.class.getResource("/data/minecraft/structure/igloo/top.nbt").toString().replaceAll("^jar:|!.*", ""))))) {
            Path root = fs.getPath("/data/minecraft/structure");
            for (Path p : (Iterable<Path>) Files.walk(root).filter(q -> q.toString().endsWith(".nbt"))::iterator) {
                var t = new net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplate();
                t.load(BuiltInRegistries.BLOCK.asLookup(), net.minecraft.nbt.NbtIo.readCompressed(new ByteArrayInputStream(Files.readAllBytes(p)), net.minecraft.nbt.NbtAccounter.unlimitedHeap()));
                known.put(ResourceLocation.withDefaultNamespace(root.relativize(p).toString().replace(".nbt", "")), Optional.of(t));
            }
        }
        // a city names one the game does not have, for which `getOrCreate` makes an empty one
        known.put(ResourceLocation.withDefaultNamespace("ancient_city/walls/intact_horizontal_wall_stairs_5"), Optional.of(new net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplate()));
        var manager = unsafe.allocateInstance(net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager.class);
        put(unsafe, manager, manager.getClass(), "structureRepository", known);
        var server = unsafe.allocateInstance(net.minecraft.server.dedicated.DedicatedServer.class);
        put(unsafe, server, net.minecraft.server.MinecraftServer.class, "structureTemplateManager", manager);
        for (var e : List.of(Map.entry(EntityType.WITCH, ShyWitch.class), Map.entry(EntityType.CAT, ShyCat.class), Map.entry(EntityType.DROWNED, ShyDrowned.class), Map.entry(EntityType.END_CRYSTAL, ShyCrystal.class), Map.entry(EntityType.SHULKER, ShyShulker.class), Map.entry(EntityType.EVOKER, ShyEvoker.class), Map.entry(EntityType.VINDICATOR, ShyVindicator.class), Map.entry(EntityType.ALLAY, ShyAllay.class), Map.entry(EntityType.ELDER_GUARDIAN, ShyElder.class))) {
            Class<?> c = e.getValue(); EntityType.EntityFactory<?> make = (t, l) -> { try { return (Entity) unsafe.allocateInstance(c); } catch (InstantiationException x) { throw new RuntimeException(x); } };
            put(unsafe, e.getKey(), EntityType.class, "factory", make);
        }
        blocks = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        put(unsafe, server, net.minecraft.server.MinecraftServer.class, "worldData", Proxy.newProxyInstance(FeatureCheck.class.getClassLoader(), new Class<?>[]{net.minecraft.world.level.storage.WorldData.class}, (me, m, v) -> switch (m.getName()) {
            case "worldGenOptions" -> new WorldOptions(seed, true, false);
            case "enabledFeatures" -> net.minecraft.world.flag.FeatureFlags.DEFAULT_FLAGS;
            default -> throw new IllegalStateException(m.toString());
        }));
        templates = (net.minecraft.server.level.ServerLevel) unsafe.allocateInstance(net.minecraft.server.level.ServerLevel.class);
        put(unsafe, templates, net.minecraft.server.level.ServerLevel.class, "server", server);
        put(unsafe, templates, Level.class, "registryAccess", blocks);
        // a framed elytra clicks as it is put in
        put(unsafe, templates, Level.class, "threadSafeRandom", RandomSource.create(0L));
        put(unsafe, server, net.minecraft.server.MinecraftServer.class, "playerList", unsafe.allocateInstance(Nobody.class));
        put(unsafe, templates, Level.class, "levelData", Proxy.newProxyInstance(FeatureCheck.class.getClassLoader(), new Class<?>[]{net.minecraft.world.level.storage.WritableLevelData.class}, (me, m, v) -> {
            if (m.getReturnType() == long.class) return 0L; throw new IllegalStateException(m.toString());
        }));
    }
    @SuppressWarnings("deprecation")
    static void put(sun.misc.Unsafe u, Object o, Class<?> c, String f, Object v) throws Exception { u.putObject(o, u.objectFieldOffset(c.getDeclaredField(f)), v); }
    static boolean writes(ChunkPos mid, BlockPos at) { return Math.abs((at.getX() >> 4) - mid.x) <= 1 && Math.abs((at.getZ() >> 4) - mid.z) <= 1; }
    static Made near(ChunkPos mid, BlockPos at) {
        if (!writes(mid, at)) throw new IllegalStateException("too far: " + at + " from " + mid);
        return ground(new ChunkPos(at.getX() >> 4, at.getZ() >> 4));
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion(); Bootstrap.bootStrap();
        bind(BuiltInRegistries.BLOCK, "block"); bind(BuiltInRegistries.FLUID, "fluid");
        // a bees' nest hangs on whichever side a random nobody seeded says; here on the first
        Field loose = Collections.class.getDeclaredField("r"); loose.setAccessible(true);
        loose.set(null, new Random() { @Override public int nextInt(int n) { return n - 1; } });
        learn();
        all = VanillaRegistries.createLookup(); seed = Long.parseLong(a[1]);
        var key = OVER ? NoiseGeneratorSettings.OVERWORLD : WORLD.equals("nether") ? NoiseGeneratorSettings.NETHER : NoiseGeneratorSettings.END;
        rs = RandomState.create(all.asGetterLookup(), key, seed);
        settings = all.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(key);
        reg = new MappedRegistry<>(Registries.BIOME, Lifecycle.stable());
        all.lookupOrThrow(Registries.BIOME).listElements().forEach(x -> reg.register(x.key(), x.value(), RegistrationInfo.BUILT_IN));
        reg.freeze();
        src = WORLD.equals("end") ? TheEndBiomeSource.create(all.lookupOrThrow(Registries.BIOME))
            : MultiNoiseBiomeSource.createFromPreset(all.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST).getOrThrow(OVER ? MultiNoiseBiomeSourceParameterLists.OVERWORLD : MultiNoiseBiomeSourceParameterLists.NETHER));
        gen = new NoiseBasedChunkGenerator(src, settings);
        pick = NoiseBasedChunkGenerator.class.getDeclaredField("globalFluidPicker"); pick.setAccessible(true);
        fill = NoiseBasedChunkGenerator.class.getDeclaredMethod("doFill", Blender.class, StructureManager.class, RandomState.class, ChunkAccess.class, int.class, int.class); fill.setAccessible(true);
        for (var k : OVER ? List.of(net.minecraft.data.worldgen.Carvers.CAVE, net.minecraft.data.worldgen.Carvers.CAVE_EXTRA_UNDERGROUND, net.minecraft.data.worldgen.Carvers.CANYON) : WORLD.equals("nether") ? List.of(net.minecraft.data.worldgen.Carvers.NETHER_CAVE) : List.<ResourceKey<net.minecraft.world.level.levelgen.carver.ConfiguredWorldCarver<?>>>of()) carvers.add(all.lookupOrThrow(Registries.CONFIGURED_CARVER).getOrThrow(k).value());
        zoom = new BiomeManager((x, y, z) -> carved(new ChunkPos(x >> 2, z >> 2)).c.getNoiseBiome(x, y, z), BiomeManager.obfuscateSeed(seed));

        String table = Files.readString(Path.of(a[2])); int each = Integer.parseInt(a[4]); boolean built = a.length > 5 && a[5].startsWith("+"); Set<String> only = a.length > 5 ? Set.of(a[5].replace("+", "").split(",")) : null; plan(Files.readString(Path.of(a[3])));
        String[] names = list(table, "FEATURE_NAMES"), at = list(table, "FEATURE_AT");
        Set<PlacedFeature> ported = Collections.newSetFromMap(new IdentityHashMap<>());
        if (OVER) for (int i = 0; i < names.length; i++) if (!at[i].equals("0")) ported.add(all.lookupOrThrow(Registries.PLACED_FEATURE).getOrThrow(ResourceKey.create(Registries.PLACED_FEATURE, ResourceLocation.parse(names[i].replace("\"", "")))).value());
        List<FeatureSorter.StepFeatureData> steps = FeatureSorter.buildFeaturesPerStep(List.copyOf(src.possibleBiomes()), b -> b.value().getGenerationSettings().features(), true);
        if (!OVER) for (var s : steps) ported.addAll(s.features());

        Map<String, List<ChunkPos>> want = new LinkedHashMap<>();
        int kinds = only == null ? src.possibleBiomes().size() : only.size(); long began = System.nanoTime();
        if (built) { for (int r = 0; r < 500 && !(want.size() == kinds && want.values().stream().allMatch(l -> l.size() >= each)); r++) for (int x = -r; x <= r; x++) for (int z = -r; z <= r; z++) if (Math.max(Math.abs(x), Math.abs(z)) == r) {
            ChunkPos q = new ChunkPos(x, z); boolean any = false;
            for (var s : places.possibleStructureSets()) any |= only.stream().anyMatch(n -> s.value().structures().stream().anyMatch(e -> n.equals(called.get(e.structure().value()))) && want.getOrDefault(n, List.of()).size() < each) && s.value().placement().isStructureChunk(places, x, z);
            if (any) for (StructureStart s : begun(q)) { String n = called.get(s.getStructure()); if (!only.contains(n)) continue; var l = want.computeIfAbsent(n, k -> new ArrayList<>()); if (l.size() >= each) continue;
                var b = s.getBoundingBox(); var to = new LinkedHashSet<ChunkPos>();
                // of one with many pieces, the chunks some of them stand in; of the others, those at its corners
                if (s.getPieces().size() > 6) for (int i = 0; i < s.getPieces().size(); i += Math.max(1, s.getPieces().size() / 6)) to.add(new ChunkPos(s.getPieces().get(i).getBoundingBox().getCenter()));
                else to.addAll(List.of(new ChunkPos(b.minX() >> 4, b.minZ() >> 4), new ChunkPos(b.maxX() >> 4, b.maxZ() >> 4), new ChunkPos(b.maxX() >> 4, b.minZ() >> 4)));
                for (ChunkPos c : to) if (l.size() < each) l.add(c); }
        } } else for (int r = 0; r < 260 && !(want.size() == kinds && want.values().stream().allMatch(l -> l.size() == each)); r++) for (int x = -r; x <= r; x++) for (int z = -r; z <= r; z++) if (Math.max(Math.abs(x), Math.abs(z)) == r)
            for (int y : new int[]{16, 0, -12}) { int bx = x * 20, bz = z * 20; String b = src.getNoiseBiome(bx + 2, y, bz + 2, rs.sampler()).unwrapKey().get().location().getPath(); if (only != null && !only.contains(b)) continue; var l = want.computeIfAbsent(b, k -> new ArrayList<>()); if (l.size() < each) l.add(new ChunkPos(bx >> 2, bz >> 2)); }
        long found = System.nanoTime();
        record One(String biome, ChunkPos at) { }
        List<One> todo = new ArrayList<>(); want.forEach((b, l) -> l.forEach(q -> todo.add(new One(b, q))));
        if (WORLD.equals("end") && !built) {
            for (int x = -4; x <= 4; x++) for (int z = -4; z <= 4; z++) todo.add(new One("towers", new ChunkPos(x, z)));
            for (int x = 5; x <= 7; x++) todo.add(new One("platform", new ChunkPos(x, 0)));
            int gates = 0; WorldgenRandom w = new WorldgenRandom(new XoroshiroRandomSource(0L));
            for (int x = 65; x < 400 && gates < 3; x++) for (int z = -200; z < 200 && gates < 3; z++) {
                w.setFeatureSeed(w.setDecorationSeed(seed, x << 4, z << 4), 0, 4);
                if (w.nextFloat() < 1.0F / 700 && src.getNoiseBiome((x << 2) + 2, 0, (z << 2) + 2, rs.sampler()).is(Biomes.END_HIGHLANDS)) { todo.add(new One("gateway", new ChunkPos(x, z))); gates++; }
            }
        }
        int count = todo.size();
        List<byte[]> parts = todo.parallelStream().map(t -> { try { return sample(t.biome, t.at, steps, ported); } catch (IOException e) { throw new RuntimeException(e); } }).toList();
        try (DataOutputStream o = new DataOutputStream(new BufferedOutputStream(Files.newOutputStream(Path.of(a[0]))))) { o.writeInt(count); for (byte[] b : parts) o.write(b); }
        System.out.println("found in " + (found - began) / 1000000 + " ms, made in " + (System.nanoTime() - found) / 1000000 + " ms");
        System.out.println(count + " chunks of " + want.size() + " biomes, " + ported.size() + " of " + (OVER ? names.length : ported.size()) + " features");
        System.exit(0);
    }
    static byte[] sample(String biome, ChunkPos p, List<FeatureSorter.StepFeatureData> steps, Set<PlacedFeature> ported) throws IOException {
        made.get().clear(); done.get().clear(); starts.get().clear();
        for (int x = p.x - 1; x <= p.x + 1; x++) for (int z = p.z - 1; z <= p.z + 1; z++) grow(new ChunkPos(x, z), steps, ported);
        Made m = ground(p); ProtoChunk c = m.c; var kept = new ByteArrayOutputStream(); var o = new DataOutputStream(kept);
        byte[] n = biome.getBytes(); o.writeInt(n.length); o.write(n); o.writeInt(p.x); o.writeInt(p.z);
        for (int y = -64; y < 320; y++) for (int z = 0; z < 16; z++) for (int x = 0; x < 16; x++) o.writeShort(y < LOW || y >= LOW + TALL ? 0 : Block.getId(c.getSection((y - LOW) >> 4).getBlockState(x, y & 15, z)));
        TreeSet<Integer> u = new TreeSet<>();
        for (int s = 0; s < TALL / 16; s++) if (c.getPostProcessing()[s] != null) for (short q : c.getPostProcessing()[s]) u.add(s + (LOW + 64) / 16 << 12 | (q >> 4 & 15) << 8 | (q >> 8 & 15) << 4 | q & 15);
        o.writeInt(u.size()); for (int i : u) o.writeInt(i);
        o.writeInt(m.ticks.size()); for (int[] t : m.ticks) { o.writeInt(t[0]); o.writeInt(t[1]); }
        List<Object[]> fill = new ArrayList<>();
        for (var e : c.getBlockEntities().entrySet()) {
            BlockPos q = e.getKey(); Object loot = null; long s = 0;
            if (e.getValue() instanceof net.minecraft.world.RandomizableContainer b) { loot = b.getLootTable(); s = b.getLootTableSeed(); }
            else if (e.getValue() instanceof net.minecraft.world.level.block.entity.BrushableBlockEntity b) try { Field f = b.getClass().getDeclaredField("lootTable"), g = b.getClass().getDeclaredField("lootTableSeed"); f.setAccessible(true); g.setAccessible(true); loot = f.get(b); s = g.getLong(b); } catch (Exception x) { throw new RuntimeException(x); }
            if (loot != null) fill.add(new Object[]{q.getY() + 64 << 8 | (q.getZ() & 15) << 4 | q.getX() & 15, ((ResourceKey<?>) loot).location().toString(), s});
        }
        o.writeInt(fill.size()); for (Object[] f : fill) { o.writeInt((Integer) f[0]); o.writeLong((Long) f[2]); byte[] s = ((String) f[1]).getBytes(); o.writeInt(s.length); o.write(s); }
        o.writeInt(m.mobs.size()); for (Object[] f : m.mobs) { for (double d : (double[]) f[1]) o.writeDouble(d); byte[] s = ((String) f[0]).getBytes(); o.writeInt(s.length); o.write(s); }
        return kept.toByteArray();
    }
    static String[] list(String table, String name) {
        Matcher m = Pattern.compile("const " + name + ": \\[\\w+; \\d+\\] = \\[(.*?)\\]", Pattern.DOTALL).matcher(table);
        if (!m.find()) throw new IllegalStateException(name);
        return Arrays.stream(m.group(1).split(",")).map(String::trim).filter(s -> !s.isEmpty()).toArray(String[]::new);
    }

    /** `ChunkGenerator.applyBiomeDecoration`, for the features in `ported` and the structures in `raised`. */
    static void grow(ChunkPos p, List<FeatureSorter.StepFeatureData> steps, Set<PlacedFeature> ported) {
        WorldGenLevel level = level(p); BlockPos corner = new BlockPos(p.getMinBlockX(), LOW, p.getMinBlockZ());
        Set<Holder<Biome>> has = new LinkedHashSet<>();
        for (int x = p.x - 1; x <= p.x + 1; x++) for (int z = p.z - 1; z <= p.z + 1; z++) for (LevelChunkSection s : ground(new ChunkPos(x, z)).c.getSections()) s.getBiomes().getAll(has::add);
        WorldgenRandom r = new WorldgenRandom(new XoroshiroRandomSource(0L));
        long own = r.setDecorationSeed(seed, corner.getX(), corner.getZ());
        for (int step = 0; step < Math.max(raised.size(), steps.size()); step++) {
            for (Structure s : step < raised.size() ? raised.get(step) : List.<Structure>of()) {
                r.setFeatureSeed(own, order.get(s), step);
                var table = new it.unimi.dsi.fastutil.longs.LongOpenHashSet(); Map<Long, StructureStart> by = new HashMap<>();
                for (int x = p.x - 8; x <= p.x + 8; x++) for (int z = p.z - 8; z <= p.z + 8; z++) for (StructureStart t : begun(new ChunkPos(x, z))) if (t.getStructure() == s && t.getBoundingBox().intersects(p.getMinBlockX(), p.getMinBlockZ(), p.getMaxBlockX(), p.getMaxBlockZ())) { table.add(ChunkPos.asLong(x, z)); by.put(ChunkPos.asLong(x, z), t); }
                for (long k : table) by.get(k).placeInChunk(level, manager, gen, r, new BoundingBox(p.getMinBlockX(), LOW + 1, p.getMinBlockZ(), p.getMaxBlockX(), LOW + TALL - 1, p.getMaxBlockZ()), p);
            }
            Set<Integer> in = new TreeSet<>();
            if (step < steps.size()) for (var b : has) { var f = b.value().getGenerationSettings().features(); if (step < f.size()) for (var x : f.get(step)) in.add(steps.get(step).indexMapping().applyAsInt(x.value())); }
            for (int i : in) { PlacedFeature f = steps.get(step).features().get(i); if (!ported.contains(f)) continue; r.setFeatureSeed(own, i, step); f.placeWithBiomeCheck(level, gen, r, corner); }
        }
    }
}
