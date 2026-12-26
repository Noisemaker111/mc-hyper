// The features step (ores, plants, geodes, trees) for chunks that cannot touch each other, side by side. The game does it one chunk at a time and it is
// more than half of what new land waits for. A chunk's features write into the eight chunks around it, so two chunks three or more apart never meet; nearer
// ones keep the queue's order, and so do the two later steps that read what a neighbour may still be writing (first light, first creatures).
// What is not the game's own code, or was not read, runs one at a time behind one lock, as in the queue: mods' features, trees, structures, and the
// structure starts beside them. No Blood: the game's code runs, elsewhere.
package mchyper.bridge;

import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.reflect.Method;
import java.util.*;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.Executor;
import java.util.concurrent.locks.ReentrantLock;
import mchyper.agent.Log;

public final class Side {
    private Side() {}

    public static final Shadow SHADOW = Shadow.of("worldgen-chunks.features-beside");

    /** Reads the code around and in the features (patch/Shared). */
    public interface Judge {
        /** null when the code every feature goes through shares nothing between chunks, else what it shares. */
        String around(ClassLoader loader) throws Exception;

        /** null when this placed feature, configured feature or structure start may run beside others, else why not. */
        String alone(Object placed) throws Exception;
    }

    public static volatile Judge judge;
    private static volatile String refused;
    private static volatile Executor workers;
    private static volatile java.lang.reflect.Field POS, POZ;
    /** By step: the game's own code of it. */
    private static final Map<String, MethodHandle> STEPS = new ConcurrentHashMap<String, MethodHandle>();
    /** Worlds whose first features step is over. */
    private static final Map<Object, List<Turn>> WORLDS = Collections.synchronizedMap(new WeakHashMap<Object, List<Turn>>());

    private static final ReentrantLock ONE = new ReentrantLock();
    private static final ThreadLocal<Boolean> BESIDE = new ThreadLocal<Boolean>();

    public static void refuse(String why) { if (refused == null) { refused = why; Log.info(SHADOW.id + " stays stock: " + why); } }

    private static final class Turn {
        final int x, z;
        final CompletableFuture<Object> done;
        Turn(int x, int z, CompletableFuture<Object> done) { this.x = x; this.z = z; this.done = done; }
    }

    /** One of the game's steps, called where the game calls it. */
    @SuppressWarnings("unchecked")
    public static CompletableFuture<Object> step(String name, MethodHandles.Lookup in, final Object context, final Object what, final Object around, final Object chunk) {
        try {
            MethodHandle h = STEPS.get(name);
            if (h == null) STEPS.put(name, h = own(in, "mchyper$side$" + name));
            final MethodHandle run = h;
            List<Turn> turns = refused != null || SHADOW.disabled() ? null : WORLDS.get(TerrainGraph.call(context, "level"));
            if (turns == null) {
                CompletableFuture<Object> done = (CompletableFuture<Object>) (CompletableFuture<?>) (CompletableFuture<?>) run.invokeExact(context, what, around, chunk);
                if (name.equals("generateFeatures") && refused == null) begin(in, TerrainGraph.call(context, "level"));
                return done;
            }
            if (name.equals("generateStructureStarts")) {
                ONE.lock();
                try { return (CompletableFuture<Object>) (CompletableFuture<?>) (CompletableFuture<?>) run.invokeExact(context, what, around, chunk); } finally { ONE.unlock(); }
            }
            boolean features = name.equals("generateFeatures");
            Object pos = TerrainGraph.call(chunk, "getPos");
            int x = POS.getInt(pos), z = POZ.getInt(pos);
            final CompletableFuture<Object> done = new CompletableFuture<Object>();
            List<CompletableFuture<?>> first = new ArrayList<CompletableFuture<?>>();
            synchronized (turns) {
                for (Iterator<Turn> i = turns.iterator(); i.hasNext(); ) {
                    Turn t = i.next();
                    if (t.done.isDone()) i.remove(); else if (Math.abs(t.x - x) <= 2 && Math.abs(t.z - z) <= 2) first.add(t.done);
                }
                if (!features && first.isEmpty()) return (CompletableFuture<Object>) (CompletableFuture<?>) (CompletableFuture<?>) run.invokeExact(context, what, around, chunk);
                turns.add(new Turn(x, z, done));
            }
            if (features) SHADOW.count();
            Runnable go = new Runnable() {
                @Override public void run() {
                    BESIDE.set(Boolean.TRUE);
                    CompletableFuture<Object> f;
                    try { f = (CompletableFuture<Object>) (CompletableFuture<?>) (CompletableFuture<?>) run.invokeExact(context, what, around, chunk); } catch (Throwable t) { done.completeExceptionally(t); return; } finally { BESIDE.remove(); }
                    pass(f, done);
                }
            };
            if (first.isEmpty()) workers.execute(go);
            else CompletableFuture.allOf(first.toArray(new CompletableFuture<?>[0])).whenCompleteAsync((ok, no) -> go.run(), workers);
            return done;
        } catch (RuntimeException e) { throw e; } catch (Error e) { throw e; } catch (Throwable t) { throw new IllegalStateException(t); }
    }

    private static void pass(CompletableFuture<Object> from, final CompletableFuture<Object> to) {
        from.whenComplete((ok, no) -> { if (no == null) to.complete(ok); else to.completeExceptionally(no); });
    }

    private static MethodHandle own(MethodHandles.Lookup in, String name) throws Exception {
        for (Method m : in.lookupClass().getDeclaredMethods()) if (m.getName().equals(name)) return in.unreflect(m).asType(MethodType.methodType(CompletableFuture.class, Object.class, Object.class, Object.class, Object.class));
        throw new NoSuchMethodException(name);
    }

    /** After a world's first features step, so what the game and mods fill in once is there. */
    private static void begin(MethodHandles.Lookup in, Object level) {
        try {
            if (Runtime.getRuntime().availableProcessors() < 3) { refuse("too few processors"); return; }
            if (Thread.currentThread() == TerrainGraph.call(TerrainGraph.call(level, "getServer"), "getRunningThread")) { refuse("this server makes land on its own thread"); return; }
            if (!Lanes.queued()) { refuse("the step does not come from the game's one-at-a-time queue: something else schedules generation here"); return; }
            if (workers == null) {
                ClassLoader l = in.lookupClass().getClassLoader();
                String why = judge.around(l);
                if (why != null) { refuse(why); return; }
                workers = (Executor) Class.forName("net.minecraft.Util", true, l).getMethod("backgroundExecutor").invoke(null);
                Log.info(SHADOW.id + ": chunks three or more apart get their features at the same time");
            }
            Class<?> pos = Class.forName("net.minecraft.world.level.ChunkPos", true, in.lookupClass().getClassLoader());
            POS = pos.getField("x");
            POZ = pos.getField("z");
            WORLDS.put(level, new ArrayList<Turn>());
        } catch (Throwable t) { refuse(String.valueOf(t)); }
    }

    /** Whether this thread makes features beside others. */
    public static boolean beside() { return BESIDE.get() != null; }

    /** 1: this placed or configured feature may run beside others; 2: it takes turns. Kept in the thing itself (patch/SidePatch). */
    public static int judge(Object placed) {
        String why;
        try { why = judge.alone(placed); } catch (Throwable t) { why = String.valueOf(t); }
        if (why != null && LOGGED.add(why)) Log.info(SHADOW.id + ": takes turns: " + why);
        return why == null ? 1 : 2;
    }

    private static final Set<String> LOGGED = Collections.newSetFromMap(new ConcurrentHashMap<String, Boolean>());

    public static void take() { ONE.lock(); }

    public static void give() { ONE.unlock(); }
}
