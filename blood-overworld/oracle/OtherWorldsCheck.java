package net.minecraft.world.level.levelgen;

import com.mojang.serialization.Lifecycle;
import java.io.*;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.*;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.*;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.levelgen.blending.Blender;

/**
 * The game's own chunks of the Nether and the End, written to a file. No server. Arguments: file, seed, `nether` or `end`, how many chunks.
 * For each: where it is, its biomes (16 x 32 x 16 blocks' cells of four), then its blocks as filled, as covered and as carved, y 0 to 127,
 * each with the fluids that have yet to run.
 */
public class OtherWorldsCheck {
    static void dump(DataOutputStream o, ChunkAccess c) throws IOException {
        for (int y = 0; y < 128; y++) for (int z = 0; z < 16; z++) for (int x = 0; x < 16; x++) o.writeShort(Block.getId(c.getSection(y >> 4).getBlockState(x, y & 15, z)));
        TreeSet<Integer> u = new TreeSet<>();
        for (int s = 0; s < 8; s++) if (c.getPostProcessing()[s] != null) for (short p : c.getPostProcessing()[s]) u.add(s << 12 | (p >> 4 & 15) << 8 | (p >> 8 & 15) << 4 | p & 15);
        o.writeInt(u.size()); for (int i : u) o.writeInt(i);
    }
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion(); Bootstrap.bootStrap();
        var all = VanillaRegistries.createLookup(); long seed = Long.parseLong(a[1]); boolean nether = a[2].equals("nether"); int count = Integer.parseInt(a[3]);
        var key = nether ? NoiseGeneratorSettings.NETHER : NoiseGeneratorSettings.END;
        RandomState rs = RandomState.create(all.asGetterLookup(), key, seed);
        var settings = all.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(key);
        MappedRegistry<Biome> reg = new MappedRegistry<>(Registries.BIOME, Lifecycle.stable());
        all.lookupOrThrow(Registries.BIOME).listElements().forEach(h -> reg.register(h.key(), h.value(), RegistrationInfo.BUILT_IN));
        reg.freeze();
        BiomeSource src = nether ? MultiNoiseBiomeSource.createFromPreset(all.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST).getOrThrow(MultiNoiseBiomeSourceParameterLists.NETHER))
            : TheEndBiomeSource.create(all.lookupOrThrow(Registries.BIOME));
        NoiseBasedChunkGenerator gen = new NoiseBasedChunkGenerator(src, settings);
        LevelHeightAccessor h = LevelHeightAccessor.create(0, 256);
        Set<ChunkPos> at = new LinkedHashSet<>();
        for (int i = 0; at.size() < count; i++) at.add(i % 3 == 0 ? new ChunkPos(i / 3 % 5 - 2, i / 15 - 2) : new ChunkPos((i * 7919) % 401 - 200, (i * 104729) % 397 - 198));
        List<Holder<Block>> soft = new ArrayList<>(); GroundCheck.tag("nether_carver_replaceables", soft);
        var repl = net.minecraft.world.level.levelgen.carver.CarverConfiguration.class.getDeclaredField("replaceable"); repl.setAccessible(true);
        var cave = all.lookupOrThrow(Registries.CONFIGURED_CARVER).getOrThrow(net.minecraft.data.worldgen.Carvers.NETHER_CAVE).value(); repl.set(cave.config(), HolderSet.direct(soft));
        RegistryAccess access = new RegistryAccess.ImmutableRegistryAccess(List.of(reg));
        Map<ChunkPos, ProtoChunk> biomes = new HashMap<>();
        var zoom = new BiomeManager((x, y, z) -> biomes.computeIfAbsent(new ChunkPos(x >> 2, z >> 2), q -> {
            ProtoChunk c = new ProtoChunk(q, UpgradeData.EMPTY, h, reg, null);
            Thread t = new Thread(() -> c.fillBiomesFromNoise(src, rs.sampler())); t.start();
            try { t.join(); c.setPersistedStatus(net.minecraft.world.level.chunk.status.ChunkStatus.BIOMES); } catch (InterruptedException e) { throw new RuntimeException(e); }
            return c; }).getNoiseBiome(x, y, z), BiomeManager.obfuscateSeed(seed));
        var pick = NoiseBasedChunkGenerator.class.getDeclaredField("globalFluidPicker"); pick.setAccessible(true);
        var fill = NoiseBasedChunkGenerator.class.getDeclaredMethod("doFill", Blender.class, StructureManager.class, RandomState.class, ChunkAccess.class, int.class, int.class); fill.setAccessible(true);
        List<String> names = new ArrayList<>(nether ? List.of("nether_wastes", "soul_sand_valley", "crimson_forest", "warped_forest", "basalt_deltas") : List.of("the_end", "end_highlands", "end_midlands", "small_end_islands", "end_barrens"));
        int[] seen = new int[5];
        int tall = settings.value().noiseSettings().getCellHeight();
        try (DataOutputStream o = new DataOutputStream(new BufferedOutputStream(Files.newOutputStream(Path.of(a[0]))))) {
            o.writeInt(at.size());
            for (ChunkPos p : at) {
                ProtoChunk c = new ProtoChunk(p, UpgradeData.EMPTY, h, reg, null);
                o.writeInt(p.x); o.writeInt(p.z);
                for (int y = 0; y < 32; y++) for (int z = 0; z < 4; z++) for (int x = 0; x < 4; x++) {
                    int b = names.indexOf(src.getNoiseBiome((p.x << 2) + x, y, (p.z << 2) + z, rs.sampler()).unwrapKey().get().location().getPath()); seen[b]++; o.writeByte(b); }
                c.getOrCreateNoiseChunk(k -> NoiseChunk.forChunk(k, rs, DensityFunctions.BeardifierMarker.INSTANCE, settings.value(), ((java.util.function.Supplier<Aquifer.FluidPicker>) GroundCheck.get(pick, gen)).get(), Blender.empty()));
                fill.invoke(gen, Blender.empty(), null, rs, c, 0, 128 / tall);
                dump(o, c);
                gen.buildSurface(c, new WorldGenerationContext(gen, h), rs, null, zoom, reg, Blender.empty());
                dump(o, c);
                if (nether) {
                    var random = new WorldgenRandom(new LegacyRandomSource(0L));
                    NoiseChunk nc = c.getOrCreateNoiseChunk(null);
                    var ctx = new net.minecraft.world.level.levelgen.carver.CarvingContext(gen, access, h, nc, rs, settings.value().surfaceRule());
                    CarvingMask mask = c.getOrCreateCarvingMask(GenerationStep.Carving.AIR);
                    for (int dx = -8; dx <= 8; dx++) for (int dz = -8; dz <= 8; dz++) {
                        ChunkPos q = new ChunkPos(p.x + dx, p.z + dz);
                        random.setLargeFeatureSeed(seed, q.x, q.z);
                        if (cave.isStartChunk(random)) cave.carve(ctx, c, zoom::getBiome, random, nc.aquifer(), q, mask);
                    }
                }
                dump(o, c);
            }
            System.out.println(at.size() + " chunks, cells of " + names + ": " + Arrays.toString(seen));
        }
        System.exit(0);
    }
}
