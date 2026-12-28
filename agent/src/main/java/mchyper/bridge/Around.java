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

        Part(String id) { shadow = Shadow.of(id); }

        public String id() { return shadow.id; }

        public void proved(String cls) { proved.add(cls); }

        public void refuse(String why) {
            if (refused != null) return;
            refused = why;
            ready = false;
            Log.info(shadow.id + " stays stock: " + why);
        }

        public boolean on() {
            if (!ready) {
                if (refused != null || proved.size() < needed) return false;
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
        String why = GameClasses.all(in, n);
        if (why == null) return;
        if (n[n.length - 1].equals("HyperShapes")) OVERLAP.refuse(why);
        else if (n[n.length - 1].equals("HyperPoi")) POI.refuse(why);
        else if (n[n.length - 1].equals("HyperPath")) SEARCH.refuse(why);
        else if (n[n.length - 1].equals("HyperNear")) Nears.PART.refuse(why);
        else if (n[n.length - 1].equals("HyperCull")) Culls.PART.refuse(why);
        else if (n[n.length - 1].equals("HyperMesh")) Meshes.PART.refuse(why);
        else if (n[n.length - 1].equals("HyperFlee")) Nears.FLEE.refuse(why);
        else if (n[n.length - 1].equals("HyperRay")) Goals.SIGHT.refuse(why);
        else if (n[n.length - 1].equals("HyperPlaces")) Goals.JUMP.refuse(why);
        else if (n[n.length - 1].equals("HyperBlocks")) Goals.BLOCKS.refuse(why);
        else if (n[n.length - 1].equals("HyperTargets")) Goals.TARGET.refuse(why);
        else if (n[n.length - 1].equals("HyperMind")) Minds.PART.refuse(why);
        else if (n[n.length - 1].equals("HyperRecipes")) Recipes.PART.refuse(why);
        else if (n[n.length - 1].equals("HyperPack")) Packs.PART.refuse(why);
        else if (n[n.length - 1].equals("HyperSpread")) Spreads.PART.refuse(why);
        else if (n[n.length - 1].equals("HyperLongs")) Longs.PART.refuse(why);
        else if (n[n.length - 1].equals("HyperSave")) Saves.PART.refuse(why);
        else if (n[n.length - 1].equals("HyperHeld")) Held.PART.refuse(why);
        else if (n[n.length - 1].equals("HyperSight")) Sights.PART.refuse(why);
        else if (n[n.length - 1].equals("HyperTags")) Tags.PART.refuse(why);
        else if (n[n.length - 1].equals("HyperQueue")) Queues.PART.refuse(why);
        else if (n[n.length - 1].equals("HyperLeaves")) Leaves.PART.refuse(why);
        else if (n[n.length - 1].equals("HyperUpdates")) Leaves.TOLD.refuse(why);
        else if (n[n.length - 1].equals("HyperStacks")) Stacks.PART.refuse(why);
        else if (n[n.length - 1].equals("HyperTick")) Ticks.PART.refuse(why);
        else for (Part p : new Part[] { FLUID, FIRE, INSIDE, WALL, PATH }) p.refuse(why);
    }

    /** The game bound its tags again: what they say of a block may have changed. */
    public static void tagsChanged() { Looks l = looks; if (l != null) l.forget(); Collide.again(); Ticks.again(); Recipes.tags++; }
}
