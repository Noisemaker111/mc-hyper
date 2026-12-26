// The surface and cave steps of world generation, done by the worker that just filled the chunk with terrain. The game runs every step but the fill one
// chunk at a time; these two need what the fill needed and write only their own chunk (caves also have the chunks around remember which caves their biome
// has, the same answer whoever asks). The chunk then says "surface" or "carvers" as it would after the step, and the queue passes over it as it does over
// a chunk saved at that point. Not where a mod's code in the step shares something (patch/Shared).
// No Blood: the step's own code runs, elsewhere.
package mchyper.bridge;

import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.reflect.*;
import java.util.*;
import java.util.concurrent.CompletableFuture;
import mchyper.agent.Log;

public final class Lanes {
    private Lanes() {}

    public static final Shadow SHADOW = Shadow.of("worldgen-chunks.surface-lane"), CAVES = Shadow.of("worldgen-chunks.carver-lane");

    /** Reads the code the step runs in one world (patch/Shared). */
    public interface Judge {
        /** null when no two chunks can meet in it, else what they would share. Adds to `lock` the fields of the surface system that need a lock. */
        String shared(ClassLoader loader, Object generator, Object rules, Set<String> lock) throws Exception;

        /** The same for the cave step, of a world whose surface step may move. */
        String carvers(ClassLoader loader, Object generator, Object rules) throws Exception;
    }

    public static volatile Judge judge;
    private static volatile String refused;
    /** The game's own surface and cave steps, `chunk.isUpgrading()`, `chunk.setPersistedStatus(status)`. */
    private static volatile MethodHandle step, carve, upgrading, mark;
    private static volatile Class<?> proto;

    /** Per level: the status the surface step leaves, or "" where the step stays in the queue. */
    private static final Map<Object, Object> WORLDS = Collections.synchronizedMap(new WeakHashMap<Object, Object>());
    /** The same for the cave step, decided at a world's first one. */
    private static final Map<Object, Object> CARVED = Collections.synchronizedMap(new WeakHashMap<Object, Object>());

    public static void refuse(String why) { if (refused == null) { refused = why; Log.info(SHADOW.id + " stays stock: " + why); } }

    /**
     * The terrain step's answer: with the surface done on the thread that finishes it, where this world allows. The surface sees the chunks around as the
     * terrain step does (`what`): the same ones, and its own chunk before the terrain step has reported it done.
     */
    public static CompletableFuture<Object> filled(CompletableFuture<Object> fill, final Object context, final Object what, final Object around) {
        if (refused != null || SHADOW.disabled()) return fill;
        Object level = TerrainGraph.call(context, "level");
        final Object status = WORLDS.get(level), caves = CARVED.get(level);
        if (status == null || status instanceof String) return fill;
        final Object filled = TerrainGraph.call(what, "targetStatus");
        return fill.thenApply(new java.util.function.Function<Object, Object>() {
            @Override public Object apply(Object chunk) {
                try {
                    if (chunk.getClass() != proto || (boolean) upgrading.invokeExact(chunk)) { SHADOW.fallback(); return chunk; }
                    mark.invokeExact(chunk, filled); // as the surface step finds it: mods ask
                    Object done = ((CompletableFuture<?>) step.invokeExact(context, what, around, chunk)).join();
                    mark.invokeExact(chunk, status);
                    SHADOW.count();
                    if (caves == null || caves instanceof String) return done;
                    AHEAD.set(Boolean.TRUE);
                    try { done = ((CompletableFuture<?>) carve.invokeExact(context, what, around, done)).join(); } finally { AHEAD.remove(); }
                    OWES.add(chunk);
                    mark.invokeExact(chunk, caves);
                    CAVES.count();
                    return done;
                } catch (RuntimeException e) { throw e; } catch (Error e) { throw e; } catch (Throwable t) { throw new IllegalStateException(t); }
            }
        });
    }

    /** The surface step in the queue. A world's first one also decides about the rest; it is over by then, so what mods fill in once is there for them. */
    public static CompletableFuture<Object> surface(MethodHandles.Lookup in, Object context, Object what, Object around, Object chunk, CompletableFuture<Object> done) {
        if (refused != null) return done;
        Object level = TerrainGraph.call(context, "level");
        if (WORLDS.containsKey(level)) return done;
        try {
            WORLDS.put(level, decide(in, context, what, chunk));
        } catch (Throwable t) { refuse(String.valueOf(t)); }
        return done;
    }

    private static final ThreadLocal<Boolean> AHEAD = new ThreadLocal<Boolean>();
    /** Chunks whose caves are made and whose turn in the queue is still to come. */
    private static final Set<Object> OWES = Collections.newSetFromMap(Collections.synchronizedMap(new WeakHashMap<Object, Boolean>()));

    /**
     * The cave step takes one number from the game's one row of seeds and overwrites it before it is used. Taken ahead of its turn it would give everyone
     * after it another number (a creature born meanwhile), so on the worker it is not taken, and in the queue it is, where it always was.
     */
    public static boolean ahead() { return AHEAD.get() != null; }

    /** Whether this chunk passing over the cave step is one whose number is still to be taken. */
    public static boolean owes(Object what, Object chunk) { return !OWES.isEmpty() && String.valueOf(TerrainGraph.call(what, "targetStatus")).endsWith("carvers") && OWES.remove(chunk); }

    /** The cave step in the queue; the first one of a world whose surface has moved decides whether it follows. */
    public static CompletableFuture<Object> carvers(MethodHandles.Lookup in, Object context, Object what, Object around, Object chunk, CompletableFuture<Object> done) {
        if (refused != null) return done;
        Object level = TerrainGraph.call(context, "level"), surface = WORLDS.get(level);
        if (surface == null || CARVED.containsKey(level)) return done;
        try {
            Object generator = TerrainGraph.call(context, "generator");
            String why = surface instanceof String ? "its surface step does" : judge.carvers(in.lookupClass().getClassLoader(), generator, TerrainGraph.call(TerrainGraph.call(TerrainGraph.call(generator, "generatorSettings"), "value"), "surfaceRule"));
            if (why == null && carve == null) carve = own(in, "mchyper$carvers");
            CARVED.put(level, why == null ? TerrainGraph.call(what, "targetStatus") : "");
            Log.info(CAVES.id + (why == null ? ": chunks of this world get their caves where their terrain is made" : " stays stock for this world: " + why));
        } catch (Throwable t) {
            CARVED.put(level, "");
            Log.info(CAVES.id + " stays stock for this world: " + t);
        }
        return done;
    }

    private static MethodHandle own(MethodHandles.Lookup in, String name) throws Exception {
        for (Method m : in.lookupClass().getDeclaredMethods()) if (m.getName().equals(name)) return in.unreflect(m).asType(MethodType.methodType(CompletableFuture.class, Object.class, Object.class, Object.class, Object.class));
        throw new NoSuchMethodException(name);
    }

    private static Object decide(MethodHandles.Lookup in, Object context, Object what, Object chunk) throws Throwable {
        long t0 = System.nanoTime();
        Class<?> tasks = in.lookupClass();
        ClassLoader l = tasks.getClassLoader();
        Object generator = TerrainGraph.call(context, "generator"), system = TerrainGraph.call(TerrainGraph.call(TerrainGraph.call(TerrainGraph.call(context, "level"), "getChunkSource"), "randomState"), "surfaceSystem");
        Set<String> lock = new TreeSet<String>();
        String why;
        if (!generator.getClass().getName().equals("net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator")) why = "its generator is " + generator.getClass().getName();
        else if (!queued()) why = "the step does not come from the game's one-at-a-time queue: something else schedules generation here";
        else why = judge.shared(l, generator, TerrainGraph.call(TerrainGraph.call(TerrainGraph.call(generator, "generatorSettings"), "value"), "surfaceRule"), lock);
        if (why != null) { Log.info(SHADOW.id + " stays stock for this world: " + why); return ""; }
        Object status = TerrainGraph.call(what, "targetStatus");
        if (step == null) {
            Class<?> p = Class.forName("net.minecraft.world.level.chunk.ProtoChunk", false, l);
            upgrading = in.unreflect(p.getMethod("isUpgrading")).asType(MethodType.methodType(boolean.class, Object.class));
            mark = in.unreflect(p.getMethod("setPersistedStatus", status.getClass())).asType(MethodType.methodType(void.class, Object.class, Object.class));
            step = own(in, "mchyper$surface");
            proto = p;
        }
        for (String f : lock) {
            Field d = system.getClass().getDeclaredField(f);
            d.setAccessible(true);
            @SuppressWarnings("unchecked") Map<Object, Object> m = (Map<Object, Object>) d.get(system);
            d.set(system, Collections.synchronizedMap(m));
        }
        Log.info(SHADOW.id + ": chunks of this world get their surface where their terrain is made" + (lock.isEmpty() ? "" : ", with a lock on " + lock) + " (" + (System.nanoTime() - t0) / 1000000 + " ms)");
        return status;
    }

    /** Whether the game's own queue runs this call; Paper and mods with a scheduler of their own already spread the steps. */
    private static boolean queued() {
        for (StackTraceElement e : Thread.currentThread().getStackTrace()) if (e.getClassName().equals("net.minecraft.util.thread.ProcessorMailbox")) return true;
        return false;
    }
}
