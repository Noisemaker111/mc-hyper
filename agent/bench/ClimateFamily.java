// The game's own biome search over the vanilla overworld's real parameter list, asked in the order chunk generation asks: every chunk of a
// real region, section by section, one 4x4x4 of quart positions each. See "Adding a family" in agent/README.md.
import java.nio.file.*;
import java.security.MessageDigest;
import java.util.*;
import com.mojang.datafixers.util.Pair;
import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.levelgen.*;

public class ClimateFamily {
    /** Chunks taken from the region, and the sections of each (y -64 to 320). */
    static final int CHUNKS = 16, SECTIONS = 24, PER_SECTION = 64, SCATTERED = 20000;

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        java.io.PrintStream out = System.out; // Bootstrap routes it into the game log, where the harness cannot read it
        Bootstrap.bootStrap();
        System.setOut(out);
        net.minecraft.core.HolderLookup.Provider registries = VanillaRegistries.createLookup();
        net.minecraft.core.HolderGetter<Biome> biomes = registries.lookupOrThrow(Registries.BIOME);
        Climate.ParameterList<Holder<Biome>> list = new MultiNoiseBiomeSourceParameterList(MultiNoiseBiomeSourceParameterList.Preset.OVERWORLD, biomes).parameters();
        MultiNoiseBiomeSource source = MultiNoiseBiomeSource.createFromList(list);
        Climate.Sampler sampler = RandomState.create(registries.asGetterLookup(), NoiseGeneratorSettings.OVERWORLD, 8675309L).sampler();

        // The chunks the region really holds, from its location table.
        byte[] table = Arrays.copyOf(Files.readAllBytes(Path.of(a[1])), 4096);
        List<int[]> chunks = new ArrayList<>();
        for (int i = 0; i < 1024 && chunks.size() < CHUNKS; i++)
            if ((table[i * 4] | table[i * 4 + 1] | table[i * 4 + 2] | table[i * 4 + 3]) != 0) chunks.add(new int[] {i & 31, i >> 5});
        int n = chunks.size() * SECTIONS * PER_SECTION;
        int[][] at = new int[n][];
        int k = 0;
        for (int[] c : chunks)
            for (int s = -4; s < SECTIONS - 4; s++)
                for (int x = 0; x < 4; x++) for (int y = 0; y < 4; y++) for (int z = 0; z < 4; z++) at[k++] = new int[] {c[0] * 4 + x, s * 4 + y, c[1] * 4 + z};
        Climate.TargetPoint[] points = new Climate.TargetPoint[n];
        for (int i = 0; i < n; i++) points[i] = sampler.sample(at[i][0], at[i][1], at[i][2]);
        // Points with no neighbourhood: a useless last-result hint, far outside the boxes, many equal distances.
        Random random = new Random(1);
        Climate.TargetPoint[] scattered = new Climate.TargetPoint[SCATTERED];
        for (int i = 0; i < SCATTERED; i++) {
            float[] v = new float[6];
            for (int j = 0; j < 6; j++) v[j] = random.nextInt(8) == 0 ? (random.nextInt(9) - 4) * 0.25f : (random.nextFloat() - 0.5f) * 5f;
            scattered[i] = Climate.target(v[0], v[1], v[2], v[3], v[4], v[5]);
        }

        Meter search = new Meter(), wild = new Meter(), lookup = new Meter();
        Object[] found = new Object[n], far = new Object[SCATTERED], whole = new Object[n];
        for (int lap = 0; lap < 8; lap++) {
            search.start();
            for (int i = 0; i < n; i++) found[i] = list.findValue(points[i]);
            search.stop();
            wild.start();
            for (int i = 0; i < SCATTERED; i++) far[i] = list.findValue(scattered[i]);
            wild.stop();
            lookup.start();
            for (int i = 0; i < n; i++) whole[i] = source.getNoiseBiome(at[i][0], at[i][1], at[i][2], sampler);
            lookup.stop();
        }
        search.print("worldgen-chunks.climate-search", n, digest(found));
        wild.print("worldgen-chunks.climate-scattered", SCATTERED, digest(far));
        lookup.print("worldgen-chunks.biome-lookup", n, digest(whole));
    }

    @SuppressWarnings("unchecked")
    static String digest(Object[] biomes) throws Exception {
        MessageDigest d = MessageDigest.getInstance("SHA-256");
        for (Object b : biomes) d.update(((Holder<Biome>) b).unwrapKey().get().location().toString().getBytes("UTF-8"));
        return HexFormat.of().formatHex(d.digest());
    }
}
