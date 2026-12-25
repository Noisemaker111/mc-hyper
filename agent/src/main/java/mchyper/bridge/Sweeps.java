// Tracking sweeps: what the class beside the game's chunk map (src/game/.../HyperSweep) needs from the drop-in.
package mchyper.bridge;

import java.nio.*;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import mchyper.agent.Log;

public final class Sweeps {
    private Sweeps() {}

    public static final String ID = "entity-tick.who-sees-whom";
    static final String TRACKER = "net/minecraft/server/level/ChunkMap$TrackedEntity";
    private static final Shadow SHADOW = Shadow.of(ID);
    private static final Set<String> PROVED = Collections.newSetFromMap(new ConcurrentHashMap<String, Boolean>());
    private static volatile String refused;
    private static volatile boolean ready;
    /** Set by the agent: why another class's write would go unseen, or null once every field is watched (patch/SweepPatch). */
    public static volatile java.util.concurrent.Callable<String> watch;
    public static volatile int needed = Integer.MAX_VALUE;

    /** Fewer entities than this are left to the game. */
    public static final int FEWEST = 64;

    public static void proved(String name) { PROVED.add(name); }

    public static void refuse(String why) {
        if (refused != null) return;
        refused = why;
        ready = false;
        Log.info("who sees whom stays stock: " + why);
    }

    public static boolean on() {
        if (ready) return !SHADOW.disabled();
        return refused == null && PROVED.size() >= needed && start();
    }

    private static synchronized boolean start() {
        if (ready || refused != null) return ready;
        try {
            String why = watch.call();
            if (why != null) { refuse(why); return false; }
        } catch (Exception e) { refuse(String.valueOf(e)); return false; }
        Log.info("who sees whom: every sweep over the tracked entities goes through Blood");
        return ready = true;
    }

    /** Run by the patched chunk map's class initialiser. */
    public static boolean define(java.lang.invoke.MethodHandles.Lookup in) {
        String why = GameClasses.define(in, "HyperSweep$1", "HyperSweep$Watcher", "HyperSweep$Walk", "HyperSweep");
        if (why != null) refuse(why);
        return why == null;
    }

    /** Called by the patched Entity right after each write of its position, chunk or riders; {@code at} is the level's sweep it has a row in, or null. */
    public static void touched(Object entity, Object at) { if (at != null) ((Watch) at).touched(entity); }

    /** Counts changes nothing says the place of: a coordinate written in place, or a write from another thread. Everything is read again after one. */
    public static volatile int unknown;

    public static synchronized void changedSomewhere() { unknown++; }

    public static boolean sample() { return SHADOW.sample(); }

    public static void verified() { SHADOW.verified(); }

    public static void mismatch(String why) { SHADOW.mismatch(why); }

    public static void fallback() { SHADOW.fallback(); }

    public static ByteBuffer room(int bytes) { return ByteBuffer.allocateDirect(bytes).order(ByteOrder.nativeOrder()); }

    public static long address(ByteBuffer b) { return Native.address(b); }

    /** Told of every change of the watcher sets and entities it has rows for. */
    public interface Watch {
        void changed(SeenSet<?> set, Object key, boolean added);
        void cleared(SeenSet<?> set);
        void touched(Object entity);
    }
}
