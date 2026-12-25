package net.minecraft.world.level.levelgen;

import com.mojang.serialization.Lifecycle;
import java.io.*;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.*;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.*;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.levelgen.blending.Blender;

/**
 * The game's own chunks, written to a file. No server. Two arguments, file and seed: the fill, surface and carvers of one chunk per biome.
 * A third, a count: that many mineshafts of each kind, every chunk they touch, once it is carved and they are in.
 */
public class GroundCheck {
    static void dump(DataOutputStream o, ChunkAccess c) throws IOException {
        for (int y = -64; y < 320; y++) for (int z = 0; z < 16; z++) for (int x = 0; x < 16; x++) o.writeShort(Block.getId(c.getSection((y + 64) >> 4).getBlockState(x, y & 15, z)));
        TreeSet<Integer> u = new TreeSet<>();
        for (int s = 0; s < 24; s++) if (c.getPostProcessing()[s] != null) for (short p : c.getPostProcessing()[s]) u.add(s << 12 | (p >> 4 & 15) << 8 | (p >> 8 & 15) << 4 | p & 15);
        o.writeInt(u.size()); for (int i : u) o.writeInt(i);
    }
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion(); Bootstrap.bootStrap();
        var all = VanillaRegistries.createLookup(); long seed = Long.parseLong(a[1]);
        RandomState rs = RandomState.create(all.asGetterLookup(), NoiseGeneratorSettings.OVERWORLD, seed);
        var settings = all.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        MappedRegistry<Biome> reg = new MappedRegistry<>(Registries.BIOME, Lifecycle.stable());
        all.lookupOrThrow(Registries.BIOME).listElements().forEach(h -> reg.register(h.key(), h.value(), RegistrationInfo.BUILT_IN));
        reg.freeze();
        BiomeSource src = MultiNoiseBiomeSource.createFromPreset(all.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST).getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD));
        NoiseBasedChunkGenerator gen = new NoiseBasedChunkGenerator(src, settings);
        Map<String, ChunkPos> at = new LinkedHashMap<>();
        for (int r = 0; r < 160; r++) for (int x = -r; x <= r; x++) for (int z = -r; z <= r; z++) if (Math.max(Math.abs(x), Math.abs(z)) == r)
            for (int y : new int[]{16, 0, -12}) { int bx = x * 24, bz = z * 24; at.putIfAbsent(src.getNoiseBiome(bx + 2, y, bz + 2, rs.sampler()).unwrapKey().get().location().getPath(), new ChunkPos(bx >> 2, bz >> 2)); }
        at.put("origin", new ChunkPos(0, 0));
        LevelHeightAccessor h = LevelHeightAccessor.create(-64, 384);
        Shafts shafts = a.length > 2 ? new Shafts(all, gen, src, rs, seed, h) : null;
        if (shafts != null) { at.clear(); shafts.find(Integer.parseInt(a[2]), at); }
        List<Holder<Block>> soft = new ArrayList<>(); tag("overworld_carver_replaceables", soft);
        var repl = net.minecraft.world.level.levelgen.carver.CarverConfiguration.class.getDeclaredField("replaceable"); repl.setAccessible(true);
        List<net.minecraft.world.level.levelgen.carver.ConfiguredWorldCarver<?>> carvers = new ArrayList<>();
        for (var k : List.of(net.minecraft.data.worldgen.Carvers.CAVE, net.minecraft.data.worldgen.Carvers.CAVE_EXTRA_UNDERGROUND, net.minecraft.data.worldgen.Carvers.CANYON)) {
            var c = all.lookupOrThrow(Registries.CONFIGURED_CARVER).getOrThrow(k).value(); repl.set(c.config(), HolderSet.direct(soft)); carvers.add(c); }
        RegistryAccess access = new RegistryAccess.ImmutableRegistryAccess(List.of(reg));
        Map<ChunkPos, ProtoChunk> biomes = new HashMap<>();
        // each chunk on a thread of its own: a tie goes to the last biome the thread found
        var zoom = new BiomeManager((x, y, z) -> biomes.computeIfAbsent(new ChunkPos(x >> 2, z >> 2), q -> {
            ProtoChunk c = new ProtoChunk(q, UpgradeData.EMPTY, h, reg, null);
            Thread t = new Thread(() -> c.fillBiomesFromNoise(src, rs.sampler())); t.start();
            try { t.join(); c.setPersistedStatus(net.minecraft.world.level.chunk.status.ChunkStatus.BIOMES); } catch (InterruptedException e) { throw new RuntimeException(e); }
            return c; }).getNoiseBiome(x, y, z), BiomeManager.obfuscateSeed(seed));
        var pick = NoiseBasedChunkGenerator.class.getDeclaredField("globalFluidPicker"); pick.setAccessible(true);
        var fill = NoiseBasedChunkGenerator.class.getDeclaredMethod("doFill", Blender.class, StructureManager.class, RandomState.class, ChunkAccess.class, int.class, int.class); fill.setAccessible(true);
        try (DataOutputStream o = new DataOutputStream(new BufferedOutputStream(Files.newOutputStream(Path.of(a[0]))))) {
            o.writeInt(at.size()); o.writeInt((int) 0);
            long ns = 0;
            for (var e : at.entrySet()) {
                ChunkPos p = e.getValue(); ProtoChunk c = new ProtoChunk(p, UpgradeData.EMPTY, h, reg, null);
                long t = System.nanoTime();
                c.getOrCreateNoiseChunk(k -> NoiseChunk.forChunk(k, rs, DensityFunctions.BeardifierMarker.INSTANCE, settings.value(), ((java.util.function.Supplier<Aquifer.FluidPicker>) get(pick, gen)).get(), Blender.empty()));
                fill.invoke(gen, Blender.empty(), null, rs, c, -8, 48);
                ns += System.nanoTime() - t;
                o.writeInt(p.x); o.writeInt(p.z); if (shafts == null) dump(o, c);
                t = System.nanoTime();
                gen.buildSurface(c, new WorldGenerationContext(gen, h), rs, null, zoom, reg, Blender.empty());
                ns += System.nanoTime() - t;
                if (shafts == null) dump(o, c);
                var random = new WorldgenRandom(new LegacyRandomSource(0L));
                NoiseChunk nc = c.getOrCreateNoiseChunk(null);
                var ctx = new net.minecraft.world.level.levelgen.carver.CarvingContext(gen, access, h, nc, rs, settings.value().surfaceRule());
                CarvingMask mask = c.getOrCreateCarvingMask(GenerationStep.Carving.AIR);
                for (int dx = -8; dx <= 8; dx++) for (int dz = -8; dz <= 8; dz++) {
                    ChunkPos q = new ChunkPos(p.x + dx, p.z + dz);
                    for (int i = 0; i < 3; i++) { random.setLargeFeatureSeed(seed + i, q.x, q.z); if (carvers.get(i).isStartChunk(random)) carvers.get(i).carve(ctx, c, zoom::getBiome, random, nc.aquifer(), q, mask); }
                }
                if (shafts != null) shafts.place(c, zoom);
                dump(o, c);
                if (shafts != null) { o.writeInt(shafts.carts.size()); for (long v : shafts.carts) o.writeLong(v); }
            }
            System.out.println(at.size() + " chunks, " + ns / at.size() / 1000 + " us each" + (shafts == null ? ": " + at : ", " + shafts.said));
        }
        System.exit(0);
    }

    /** The game's own mineshafts: where they begin, and what they put in a chunk. */
    static final class Shafts {
        final net.minecraft.world.level.levelgen.structure.Structure[] kinds = new net.minecraft.world.level.levelgen.structure.Structure[2];
        final List<Set<String>> homes = new ArrayList<>();
        final NoiseBasedChunkGenerator gen; final BiomeSource src; final RandomState rs; final long seed; final LevelHeightAccessor h;
        final Map<ChunkPos, Optional<net.minecraft.world.level.levelgen.structure.StructureStart>> known = new HashMap<>();
        final List<Long> carts = new ArrayList<>(); final Set<String> barred = new HashSet<>(); String said = "";
        Shafts(HolderLookup.Provider all, NoiseBasedChunkGenerator gen, BiomeSource src, RandomState rs, long seed, LevelHeightAccessor h) throws Exception {
            this.gen = gen; this.src = src; this.rs = rs; this.seed = seed; this.h = h;
            var l = all.lookupOrThrow(Registries.STRUCTURE);
            kinds[0] = l.getOrThrow(net.minecraft.world.level.levelgen.structure.BuiltinStructures.MINESHAFT).value();
            kinds[1] = l.getOrThrow(net.minecraft.world.level.levelgen.structure.BuiltinStructures.MINESHAFT_MESA).value();
            for (String n : new String[]{"has_structure/mineshaft", "has_structure/mineshaft_mesa"}) { Set<String> b = new HashSet<>(); biomes(n, b); homes.add(b); }
            biomes("mineshaft_blocking", barred);
        }
        static void biomes(String tag, Set<String> into) throws Exception {
            try (var in = Block.class.getResourceAsStream("/data/minecraft/tags/worldgen/biome/" + tag + ".json")) {
                for (var v : com.google.gson.JsonParser.parseReader(new java.io.InputStreamReader(in)).getAsJsonObject().getAsJsonArray("values")) {
                    String s = v.getAsString();
                    if (s.startsWith("#")) biomes(s.substring(s.indexOf(':') + 1), into); else into.add(s);
                }
            }
        }
        Optional<net.minecraft.world.level.levelgen.structure.StructureStart> start(ChunkPos p) {
            return known.computeIfAbsent(p, q -> {
                var place = new net.minecraft.world.level.levelgen.structure.placement.RandomSpreadStructurePlacement(Vec3i.ZERO, net.minecraft.world.level.levelgen.structure.placement.StructurePlacement.FrequencyReductionMethod.LEGACY_TYPE_3, 0.004F, 0, Optional.empty(), 1, 0, net.minecraft.world.level.levelgen.structure.placement.RandomSpreadType.LINEAR);
                if (!place.applyAdditionalChunkRestrictions(q.x, q.z, seed)) return Optional.empty();
                WorldgenRandom r = new WorldgenRandom(new LegacyRandomSource(0L)); r.setLargeFeatureSeed(seed, q.x, q.z);
                int first = r.nextInt(2);
                for (int i : new int[]{first, 1 - first}) {
                    Set<String> home = homes.get(i);
                    var s = kinds[i].generate(null, gen, src, rs, null, seed, q, 0, h, b -> home.contains(b.unwrapKey().get().location().toString()));
                    if (s.isValid()) return Optional.of(s);
                }
                return Optional.empty();
            });
        }
        void find(int count, Map<String, ChunkPos> into) {
            int[] left = {count, count};
            for (int r = 0; r < 400 && left[0] + left[1] > 0; r++) for (int x = -r; x <= r; x++) for (int z = -r; z <= r; z++) {
                if (Math.max(Math.abs(x), Math.abs(z)) != r) continue;
                var s = start(new ChunkPos(x, z));
                if (s.isEmpty()) continue;
                int k = s.get().getStructure() == kinds[0] ? 0 : 1;
                if (left[k] == 0) continue;
                left[k]--;
                said += " " + (k == 0 ? "common" : "mesa") + "@" + x + "," + z + " of " + s.get().getPieces().size();
                var b = s.get().getBoundingBox();
                for (int cx = b.minX() >> 4; cx <= b.maxX() >> 4; cx++) for (int cz = b.minZ() >> 4; cz <= b.maxZ() >> 4; cz++) into.putIfAbsent(cx + "," + cz, new ChunkPos(cx, cz));
            }
        }
        void place(ProtoChunk c, BiomeManager zoom) {
            ChunkPos p = c.getPos(); carts.clear();
            // as a carved chunk is when it is decorated: the maps of the ground no longer change
            c.setPersistedStatus(net.minecraft.world.level.chunk.status.ChunkStatus.CARVERS);
            var level = (WorldGenLevel) java.lang.reflect.Proxy.newProxyInstance(GroundCheck.class.getClassLoader(), new Class<?>[]{WorldGenLevel.class}, (me, m, v) -> switch (m.getName()) {
                case "getBlockState" -> c.getBlockState((BlockPos) v[0]);
                case "getFluidState" -> c.getFluidState((BlockPos) v[0]);
                case "setBlock" -> { var s = (net.minecraft.world.level.block.state.BlockState) v[1]; c.setBlockState((BlockPos) v[0], s, false); if (s.hasPostProcess(c, (BlockPos) v[0])) c.markPosForPostprocessing((BlockPos) v[0]); yield true; }
                case "getBiome" -> { var b = zoom.getBiome((BlockPos) v[0]); yield java.lang.reflect.Proxy.newProxyInstance(GroundCheck.class.getClassLoader(), new Class<?>[]{Holder.class}, (o1, m1, v1) -> { if (m1.getName().equals("is")) return barred.contains(b.unwrapKey().get().location().toString()); throw new IllegalStateException(m1.toString()); }); }
                case "getHeight" -> v == null ? 384 : c.getHeight((Heightmap.Types) v[0], (Integer) v[1], (Integer) v[2]) + 1;
                case "getMinBuildHeight" -> -64;
                case "getMaxBuildHeight" -> 320;
                case "getChunk" -> c;
                case "getBlockEntity", "getLevel" -> null;
                case "addFreshEntity" -> { var e = (net.minecraft.world.entity.vehicle.MinecartChest) v[0]; carts.add((long) e.getBlockX()); carts.add((long) e.getBlockY()); carts.add((long) e.getBlockZ()); carts.add(e.getLootTableSeed()); yield true; }
                default -> throw new IllegalStateException(m.toString());
            });
            WorldgenRandom r = new WorldgenRandom(new XoroshiroRandomSource(0L));
            long own = r.setDecorationSeed(seed, p.getMinBlockX(), p.getMinBlockZ());
            for (int k = 0; k < 2; k++) {
                var refs = new it.unimi.dsi.fastutil.longs.LongOpenHashSet();
                for (int x = p.x - 8; x <= p.x + 8; x++) for (int z = p.z - 8; z <= p.z + 8; z++) {
                    var s = start(new ChunkPos(x, z));
                    if (s.isPresent() && s.get().getStructure() == kinds[k] && s.get().getBoundingBox().intersects(p.getMinBlockX(), p.getMinBlockZ(), p.getMaxBlockX(), p.getMaxBlockZ())) refs.add(ChunkPos.asLong(x, z));
                }
                r.setFeatureSeed(own, k + 1, 3);
                for (long q : refs) start(new ChunkPos(q)).get().placeInChunk(level, null, gen, r, new net.minecraft.world.level.levelgen.structure.BoundingBox(p.getMinBlockX(), -63, p.getMinBlockZ(), p.getMaxBlockX(), 319, p.getMaxBlockZ()), p);
            }
        }
    }

    /** A block tag's blocks, read from the game's own data. */
    static void tag(String name, Collection<Holder<Block>> into) throws Exception {
        try (var in = Block.class.getResourceAsStream("/data/minecraft/tags/block/" + name + ".json")) {
            for (var v : com.google.gson.JsonParser.parseReader(new java.io.InputStreamReader(in)).getAsJsonObject().getAsJsonArray("values")) {
                String s = v.getAsString();
                if (s.startsWith("#")) tag(s.substring(s.indexOf(':') + 1), into);
                else into.add(net.minecraft.core.registries.BuiltInRegistries.BLOCK.get(net.minecraft.resources.ResourceLocation.parse(s)).builtInRegistryHolder());
            }
        }
    }
    static Object get(java.lang.reflect.Field f, Object o) { try { return f.get(o); } catch (Exception e) { throw new RuntimeException(e); } }
}
