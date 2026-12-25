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

/** The game's own fill and surface of one chunk per biome, written to a file. No server. */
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
        List<Holder<Block>> soft = new ArrayList<>(); tag("overworld_carver_replaceables", soft);
        var repl = net.minecraft.world.level.levelgen.carver.CarverConfiguration.class.getDeclaredField("replaceable"); repl.setAccessible(true);
        List<net.minecraft.world.level.levelgen.carver.ConfiguredWorldCarver<?>> carvers = new ArrayList<>();
        for (var k : List.of(net.minecraft.data.worldgen.Carvers.CAVE, net.minecraft.data.worldgen.Carvers.CAVE_EXTRA_UNDERGROUND, net.minecraft.data.worldgen.Carvers.CANYON)) {
            var c = all.lookupOrThrow(Registries.CONFIGURED_CARVER).getOrThrow(k).value(); repl.set(c.config(), HolderSet.direct(soft)); carvers.add(c); }
        RegistryAccess access = new RegistryAccess.ImmutableRegistryAccess(List.of(reg));
        LevelHeightAccessor h = LevelHeightAccessor.create(-64, 384);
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
                o.writeInt(p.x); o.writeInt(p.z); dump(o, c);
                t = System.nanoTime();
                gen.buildSurface(c, new WorldGenerationContext(gen, h), rs, null, zoom, reg, Blender.empty());
                ns += System.nanoTime() - t;
                dump(o, c);
                var random = new WorldgenRandom(new LegacyRandomSource(0L));
                NoiseChunk nc = c.getOrCreateNoiseChunk(null);
                var ctx = new net.minecraft.world.level.levelgen.carver.CarvingContext(gen, access, h, nc, rs, settings.value().surfaceRule());
                CarvingMask mask = c.getOrCreateCarvingMask(GenerationStep.Carving.AIR);
                for (int dx = -8; dx <= 8; dx++) for (int dz = -8; dz <= 8; dz++) {
                    ChunkPos q = new ChunkPos(p.x + dx, p.z + dz);
                    for (int i = 0; i < 3; i++) { random.setLargeFeatureSeed(seed + i, q.x, q.z); if (carvers.get(i).isStartChunk(random)) carvers.get(i).carve(ctx, c, zoom::getBiome, random, nc.aquifer(), q, mask); }
                }
                dump(o, c);
            }
            System.out.println(at.size() + " chunks, " + ns / at.size() / 1000 + " us each: " + at);
        }
        System.exit(0);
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
