// The surface of new land (patch/SurfacePatch, src/game/.../HyperSurface): which of the game's rules are known to be its own code, what a mod's rule is by its shape, and a noise as Blood reads it.
package mchyper.bridge;

import java.lang.reflect.*;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import mchyper.agent.Log;

public final class Surfaces {
    private Surfaces() {}

    public static final Around.Part PART = new Around.Part("worldgen-chunks.surface");
    private static final Set<String> OWN = Collections.newSetFromMap(new ConcurrentHashMap<String, Boolean>());
    /** Mods have code of their own beside each column's start. */
    public static volatile boolean beside;

    /** What a mod's rule is, read from its code: see known-rules.txt. */
    public interface Judge { String shape(Class<?> rule); }

    public static volatile Judge judge;

    public static void own(String cls) { OWN.add(cls); }

    public static void define(java.lang.invoke.MethodHandles.Lookup in) {
        String why = GameClasses.all(in, "HyperSurface");
        if (why != null) PART.refuse(why);
    }

    /** Whether these classes of the game's hold its own code; loads those that are not yet. Names after the class the lookup is for, spaces between. */
    public static boolean own(ClassLoader l, String within, String names) {
        for (String n : names.split(" ")) {
            String c = within + n;
            if (OWN.contains(c)) continue;
            try { Class.forName(c.replace('/', '.'), false, l); } catch (ClassNotFoundException e) { return false; }
            if (!OWN.contains(c)) { Log.info(PART.id() + ": " + c + " is not the game's own, so the game answers it"); return false; }
        }
        return true;
    }

    private static final ClassValue<String> SHAPES = new ClassValue<String>() {
        @Override protected String computeValue(Class<?> c) {
            Judge j = judge;
            String s = j == null ? null : j.shape(c);
            Log.info(PART.id() + ": " + c.getName() + (s == null ? " is a mod's own, so it answers each block" : " only " + s));
            return s == null ? "" : s;
        }
    };

    public static String shape(Class<?> c) { return SHAPES.get(c); }

    /** The one field of a type in a rule. */
    public static Object part(Object o, Class<?> type) {
        Field at = null;
        for (Field f : o.getClass().getDeclaredFields()) if (!Modifier.isStatic(f.getModifiers()) && type == f.getType()) { if (at != null) throw new IllegalStateException("two of " + type); at = f; }
        if (at == null) throw new IllegalStateException("no " + type + " in " + o.getClass());
        try { at.setAccessible(true); return at.get(o); } catch (IllegalAccessException e) { throw new IllegalStateException(e); }
    }

    /** A place's random as Blood draws it: 0 the new kind or 1 the old, then its seed; null for any other. */
    public static long[] random(Object factory) {
        String n = factory.getClass().getName();
        if (n.endsWith("XoroshiroRandomSource$XoroshiroPositionalRandomFactory")) return new long[] { 0, (Long) TerrainGraph.get(factory, "seedLo"), (Long) TerrainGraph.get(factory, "seedHi") };
        if (n.endsWith("LegacyRandomSource$LegacyPositionalRandomFactory")) return new long[] { 1, (Long) TerrainGraph.get(factory, "seed"), 0 };
        return null;
    }

    /** Adds a noise's octaves to the tables; answers its row: first octave and how many, twice, and the place of its factor. */
    public static int[] noise(Object noise, List<Double> tab, java.io.ByteArrayOutputStream perm, List<Double> k) {
        int[] row = new int[5];
        for (int i = 0; i < 2; i++) {
            Object p = TerrainGraph.get(noise, i == 0 ? "first" : "second");
            Object[] levels = (Object[]) TerrainGraph.get(p, "noiseLevels");
            List<?> amps = (List<?>) TerrainGraph.get(p, "amplitudes");
            double in = TerrainGraph.num(p, "lowestFreqInputFactor"), f = TerrainGraph.num(p, "lowestFreqValueFactor");
            row[i * 2] = perm.size() / 256;
            for (int o = 0; o < levels.length; o++, in *= 2, f /= 2) if (levels[o] != null) {
                Collections.addAll(tab, in, ((Number) amps.get(o)).doubleValue(), f, TerrainGraph.num(levels[o], "xo"), TerrainGraph.num(levels[o], "yo"), TerrainGraph.num(levels[o], "zo"));
                perm.write((byte[]) TerrainGraph.get(levels[o], "p"), 0, 256);
                row[i * 2 + 1]++;
            }
        }
        row[4] = k.size();
        k.add(TerrainGraph.num(noise, "valueFactor"));
        return row;
    }
}
