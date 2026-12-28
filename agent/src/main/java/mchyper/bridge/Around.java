// What creatures ask about their surroundings: the parts of patch/AroundPatch, each on only when all the game's code it stands in for is the game's own.
package mchyper.bridge;

import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import mchyper.agent.Log;

public final class Around {
    private Around() {}

    public static final class Part {
        final Shadow shadow;
        private final Set<String> proved = Collections.newSetFromMap(new ConcurrentHashMap<String, Boolean>());
        public int needed;
        private volatile String refused;
        private volatile boolean ready;
        /** Our class in the game that does the work, and the last one it was found waiting for. */
        private volatile String helper, waits;

        Part(String id) { shadow = Shadow.of(id); }

        public String id() { return shadow.id; }

        public void proved(String cls) { proved.add(cls); }

        void helper(String name) { helper = name; }

        public void refuse(String why) {
            if (refused != null) return;
            refused = why;
            ready = false;
            Log.info(shadow.id + " stays stock: " + why);
        }

        public boolean on() {
            if (!ready) {
                if (refused != null || proved.size() < needed) return false;
                String not = helper == null ? null : GameClasses.missing(helper);
                if (not != null) {
                    if (!not.equals(waits)) { waits = not; Log.info(shadow.id + " is the game's while " + not + ", which it calls, is not in place"); }
                    return false;
                }
                ready = true;
                Log.info(shadow.id + ": answered by the drop-in");
            }
            return !shadow.disabled();
        }

        /** Whether it was found wrong while running: what is under way goes back to the game too. */
        public boolean off() { return shadow.disabled(); }

        public boolean sample() { return shadow.sample(); }
        public void count() { shadow.count(); }
        public void count(int n) { shadow.count(n); }
        public void verified() { shadow.verified(); }
        public void fallback() { shadow.fallback(); }
        public void mismatch(String why) { shadow.mismatch(why); }
    }

    public static final Part FLUID = new Part("entity-tick.fluid-check"), FIRE = new Part("entity-tick.fire-check"), INSIDE = new Part("entity-tick.inside-blocks"), WALL = new Part("entity-tick.wall-check"), PATH = new Part("entity-tick.path-hazards"),
        OVERLAP = new Part("entity-tick.shape-overlap"), POI = new Part("entity-tick.poi-search"), SEARCH = new Part("entity-tick.path-search");

    /** Facts of a block state only the game's own code can give (src/game/.../HyperAround); without it both are "ask the game". */
    public interface Looks {
        boolean fluid(Object state);
        boolean hazard(Object state);
        /** Whether it does anything to a body inside it, burning and wetting included. */
        boolean acts(Object state);
        /** What a path search knows the block by, 255 when only the game can judge it. */
        int kind(Object state);
        void forget();
    }

    public static volatile Looks looks;

    /** Run by a patched class's initialiser: defines the class beside it; where that fails its parts stay stock. */
    public static void define(java.lang.invoke.MethodHandles.Lookup in, String names) {
        String[] n = names.split(" ");
        Part[] by = parts(n[n.length - 1]);
        for (Part p : by) p.helper(n[n.length - 1]);
        String why = GameClasses.all(in, n);
        if (why != null) for (Part p : by) p.refuse(why);
    }

    /** What a class of ours does the work of. */
    private static Part[] parts(String helper) {
        switch (helper) {
            case "HyperShapes": return new Part[] { OVERLAP };
            case "HyperPoi": return new Part[] { POI };
            case "HyperPath": return new Part[] { SEARCH };
            case "HyperNear": return new Part[] { Nears.PART };
            case "HyperCull": return new Part[] { Culls.PART };
            case "HyperMesh": return new Part[] { Meshes.PART };
            case "HyperFlee": return new Part[] { Nears.FLEE };
            case "HyperRay": return new Part[] { Goals.SIGHT };
            case "HyperPlaces": return new Part[] { Goals.JUMP };
            case "HyperBlocks": return new Part[] { Goals.BLOCKS };
            case "HyperTargets": return new Part[] { Goals.TARGET };
            case "HyperMind": return new Part[] { Minds.PART };
            case "HyperRecipes": return new Part[] { Recipes.PART };
            case "HyperPack": return new Part[] { Packs.PART };
            case "HyperSpread": return new Part[] { Spreads.PART, Spreads.NEXT, Spreads.STILL };
            case "HyperLongs": return new Part[] { Longs.PART };
            case "HyperSave": return new Part[] { Saves.PART };
            case "HyperHeld": return new Part[] { Held.PART };
            case "HyperSight": return new Part[] { Sights.PART };
            case "HyperTags": return new Part[] { Tags.PART };
            case "HyperQueue": return new Part[] { Queues.PART };
            case "HyperLeaves": return new Part[] { Leaves.PART };
            case "HyperUpdates": return new Part[] { Leaves.TOLD };
            case "HyperStacks": return new Part[] { Stacks.PART };
            case "HyperTick": return new Part[] { Ticks.PART };
            default: return new Part[] { FLUID, FIRE, INSIDE, WALL, PATH };
        }
    }

    /** The game bound its tags again: what they say of a block may have changed. */
    public static void tagsChanged() { Looks l = looks; if (l != null) l.forget(); Collide.again(); Ticks.again(); Recipes.tags++; }
}
