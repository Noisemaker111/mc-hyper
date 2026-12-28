// Entity movement: what the class beside the game's entities (src/game/.../HyperMove) needs from the drop-in.
package mchyper.bridge;

import java.nio.*;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import mchyper.agent.Log;

public final class Moves {
    private Moves() {}

    public static final String ID = "entity-tick.movement";
    private static final Shadow SHADOW = Shadow.of(ID);
    private static final Set<String> PROVED = Collections.newSetFromMap(new ConcurrentHashMap<String, Boolean>());
    private static final java.util.concurrent.atomic.AtomicInteger proved = new java.util.concurrent.atomic.AtomicInteger();
    private static volatile String refused;
    private static volatile boolean ready;
    public static volatile int needed = Integer.MAX_VALUE;

    /** A mod answers for block shapes too: the game is asked again, for this mover, about every cube Blood used and one block it took for empty. */
    public static volatile boolean asks;
    /** Every hook that answers for block shapes was read: none looks at where a block is, only at the mover, the block, what is above it and its height. */
    public static volatile boolean once;
    /** A mod's hook lets players through blocks: their steps are the game's. */
    public static volatile boolean players;

    /** Told of every entity a level's sections take or give up. */
    public interface Solids {
        void added(Object entity);
        void removed(Object entity);
        int free(Object level, Object entity, Object box);
    }

    public static volatile Solids solids;

    public static void proved(String name, boolean must) { if (PROVED.add(name) && must) proved.incrementAndGet(); }

    /** Whether this class was found to be the game's own by patch/MovePatch. */
    public static boolean own(String name) { return PROVED.contains(name); }

    public static void refuse(String why) {
        if (refused != null) return;
        refused = why;
        ready = false;
        Log.info("movement stays stock: " + why);
    }

    private static final String[] LIQUID = { "net.minecraft.world.level.block.LiquidBlock", "net.minecraft.world.entity.LivingEntity", "net.minecraft.world.phys.shapes.CollisionContext", "net.minecraft.world.phys.shapes.EntityCollisionContext" };

    /** Whether a liquid stops only an entity whose {@code canStandOnFluid} says so; with a mod's hand in that, liquids are left to the game. */
    static boolean liquids(Class<?> near) {
        for (String n : LIQUID) {
            try { Class.forName(n, false, near.getClassLoader()); } catch (ClassNotFoundException e) { return false; }
            if (!PROVED.contains(n.replace('.', '/'))) { Log.info("movement in liquids stays stock: " + n + " is not the game's own"); return false; }
        }
        return true;
    }

    /** Run by the patched Entity's class initialiser, before any entity exists. */
    public static boolean define(java.lang.invoke.MethodHandles.Lookup in) {
        String why = GameClasses.all(in, "HyperMove");
        if (why != null) refuse(why);
        return why == null;
    }

    /** Whether this step can go through Blood on this thread. {@code c} is the game's BlockCollisions. */
    public static boolean on(Class<?> c) {
        if (!ready && !start(c)) return false;
        return !SHADOW.disabled() && Collide.mine();
    }

    private static synchronized boolean start(Class<?> c) {
        if (refused != null || proved.get() < needed) return false;
        if (!Collide.start(c)) { refuse("the block maps are off"); return false; }
        Log.info("movement: an entity's step against whole blocks is one Blood call");
        return ready = true;
    }

    /** After a section took an entity. */
    public static void added(Object entity) { Solids s = solids; if (s != null) s.added(entity); }

    /** After a section was asked to give one up. */
    public static boolean removed(boolean was, Object entity) { Solids s = solids; if (was && s != null) s.removed(entity); return was; }

    /** Whether nothing is in a box: the parts of {@code CollisionGetter.noCollision}. */
    public static final Around.Part SPACE = new Around.Part("entity-tick.free-space");

    /** Stands in front of {@code level.noCollision(entity, box)}: 1 yes, 0 no, -1 when the game must look. */
    public static int free(Object level, Object entity, Object box) { Solids s = solids; return s == null ? -1 : s.free(level, entity, box); }

    public static long maps() { return Collide.maps(); }

    public static long mapWords() { return (long) Collide.SLOTS * Collide.WORDS; }

    /** By map slot: goes up whenever a block of it became or stopped being air, a fluid, or one that acts on a body inside it. */
    public static final int[] changed = Collide.CHANGED;

    public static int build(Object states) { return Collide.build(states); }

    public static boolean sample() { return SHADOW.sample(); }

    public static void verified() { SHADOW.verified(); }

    public static void mismatch(String why) { SHADOW.mismatch(why); }

    public static void fallback() { SHADOW.fallback(); }

    public static ByteBuffer room(int bytes) { return ByteBuffer.allocateDirect(bytes).order(ByteOrder.nativeOrder()); }

    public static long address(ByteBuffer b) { return Native.address(b); }
}
