// GoalSelector.tick over a list and bits: which goals run, which flags each needs, which flags are held and by whom. The game goes through a linked hash set
// three times a tick and asks sets and maps of flags for every goal. Every goal is asked, started, ticked and stopped by its own code, a mod's included, in the
// game's order; only a goal whose flags are off or held is passed by, as the game does. The game's own set, map and marks stay true throughout, so it can go
// on from any tick. A set changed by a goal while it is gone through is gone on with as the game does, by the set's own iterator.
package net.minecraft.world.entity.ai.goal;

import java.util.*;
import mchyper.bridge.Goals;
import net.minecraft.util.profiling.*;

final class HyperGoals extends Goals.Watch {
    private static final Goal.Flag[] FLAGS = Goal.Flag.values();
    /** Whether a kind of goal keeps its flags the game's way. */
    private static final ClassValue<Boolean> PLAIN = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) { return Goals.plain(c, Goal.class, "getFlags") && Goals.plain(c, Goal.class, "setFlags", EnumSet.class); }
    };

    static { Goals.sets = fresh -> fresh.isEmpty() ? new HyperGoalSet() : fresh; }

    private final GoalSelector of;
    private final HyperGoalSet set;
    private final WrappedGoal[] holds = new WrappedGoal[FLAGS.length];
    private WrappedGoal[] goals = {};
    private Goal[] does = {};
    private int[] flags = {};
    private long live;
    private boolean stale = true, stock, relock = true, busy;
    private WrappedGoal at;
    private Iterator<WrappedGoal> rest;

    private HyperGoals(GoalSelector of, HyperGoalSet set) { this.of = of; this.set = set; set.walk = this; }

    static boolean tick(GoalSelector s) {
        HyperGoals h = ready(s);
        if (h == null) return false;
        ProfilerFiller p = s.profiler.get();
        boolean told = p != InactiveProfiler.INSTANCE;
        if (told) p.push("goalCleanup");
        h.busy = true;
        try {
            h.clean();
            h.unlock();
            if (told) { p.pop(); p.push("goalUpdate"); }
            h.begin();
        } finally { h.done(); }
        if (told) p.pop();
        s.tickRunningGoals(true);
        return true;
    }

    static boolean run(GoalSelector s, boolean all) {
        HyperGoals h = ready(s);
        if (h == null) return false;
        ProfilerFiller p = s.profiler.get();
        boolean told = p != InactiveProfiler.INSTANCE;
        if (told) p.push("goalTick");
        h.busy = true;
        try { h.run(all); } finally { h.done(); }
        if (told) p.pop();
        return true;
    }

    /** What is known of a selector's goals, or null when the game goes through them itself. */
    private static HyperGoals ready(GoalSelector s) {
        if (!Goals.WALK.on()) return null;
        HyperGoals h = (HyperGoals) s.mchyper$walk;
        if (h == null) {
            if (!(s.availableGoals instanceof HyperGoalSet)) { Goals.WALK.fallback(); return null; }
            s.mchyper$walk = h = new HyperGoals(s, (HyperGoalSet) s.availableGoals);
        }
        if (h.busy) { h.relock = true; Goals.WALK.fallback(); return null; } // a goal ticks the selector it is in
        if (h.stale) h.read();
        if (h.stock) { h.relock = true; Goals.WALK.fallback(); return null; }
        if (Goals.WALK.sample() && !h.checked()) return null;
        return h;
    }

    private void done() { busy = false; at = null; rest = null; }

    /** Before the set changes: where the game's iterator would stand now is kept, for what is left of the loop. */
    void changing() {
        if (busy && rest == null && at != null) rest = set.after(at);
        stale = true;
    }

    private void read() {
        for (WrappedGoal g : goals) if (g.mchyper$walk == this) g.mchyper$walk = null;
        for (Goal g : does) if (g.mchyper$in == this) g.mchyper$in = null;
        stale = false;
        reflag = relock = true;
        running = 0;
        int n = set.size();
        goals = new WrappedGoal[n];
        does = new Goal[n];
        flags = new int[n];
        stock = n > 64;
        n = 0;
        for (WrappedGoal g : set) { goals[n] = g; does[n++] = g.getGoal(); }
        for (int i = 0; i < n && !stock; i++) stock = goals[i].getClass() != WrappedGoal.class || goals[i].mchyper$walk != null || goals[i].getPriority() == Integer.MAX_VALUE || does[i].mchyper$in != null || !PLAIN.get(does[i].getClass());
        if (stock) { goals = new WrappedGoal[0]; does = new Goal[0]; return; } // one kept elsewhere too, or that keeps its flags its own way
        for (int i = 0; i < n; i++) {
            goals[i].mchyper$walk = this;
            goals[i].mchyper$bit = i;
            does[i].mchyper$in = this;
            if (goals[i].isRunning()) running |= 1L << i;
        }
    }

    private static int bits(EnumSet<Goal.Flag> s) {
        int b = 0;
        for (Goal.Flag f : FLAGS) if (s.contains(f)) b |= 1 << f.ordinal();
        return b;
    }

    private int flags(int i) {
        if (reflag) {
            reflag = false;
            live = 0;
            for (int k = 0; k < does.length; k++) {
                flags[k] = bits(does[k].flags);
                if (does[k].mchyper$live) live |= 1L << k; // its set was handed out: it may be changed without a word
            }
        }
        return (live >>> i & 1) == 0 ? flags[i] : bits(does[i].flags);
    }

    private WrappedGoal holder(int f) {
        if (relock) {
            relock = false;
            for (int k = 0; k < holds.length; k++) holds[k] = of.lockedFlags.get(FLAGS[k]);
        }
        return holds[f];
    }

    /** What is kept here against what the game keeps; found wrong, the game's is right and goes on. */
    private boolean checked() {
        String why = null;
        int i = 0;
        for (WrappedGoal g : set) {
            if (i >= goals.length || goals[i] != g) { why = "another goal at " + i; break; }
            if (g.isRunning() != ((running >>> i & 1) != 0)) why = "whether a " + does[i].getClass().getName() + " runs";
            if (flags(i) != bits(does[i].flags)) why = "the flags of a " + does[i].getClass().getName();
            i++;
        }
        if (why == null && i != goals.length) why = i + " goals, not " + goals.length;
        for (int f = 0; f < holds.length; f++) if (holder(f) != of.lockedFlags.get(FLAGS[f])) why = "who holds " + FLAGS[f];
        if (of.mchyper$off != bits(of.disabledFlags)) why = "the flags that are off";
        if (why != null) Goals.WALK.mismatch(why); else Goals.WALK.verified();
        return why == null;
    }

    /** Each goal still to come in the game's own way, once the set has changed under the loop; null while it has not. */
    private Iterator<WrappedGoal> left() {
        if (stale) read();
        Iterator<WrappedGoal> r = stock ? set.iterator() : null;
        at = null;
        rest = null;
        return r;
    }

    private void clean() {
        Iterator<WrappedGoal> r = left();
        for (int i = 0; r == null && i < goals.length; i++) {
            long on = running & -1L << i;
            if (on == 0) break;
            WrappedGoal g = at = goals[i = Long.numberOfTrailingZeros(on)];
            if ((flags(i) & of.mchyper$off) != 0 || !does[i].canContinueToUse()) g.stop();
            r = rest;
        }
        while (r != null && r.hasNext()) {
            WrappedGoal g = r.next();
            if (g.isRunning() && ((bits(g.getFlags()) & of.mchyper$off) != 0 || !g.canContinueToUse())) g.stop();
        }
    }

    private void unlock() {
        for (int f = 0; f < holds.length; f++) {
            WrappedGoal g = holder(f);
            if (g == null || g.isRunning()) continue;
            holds[f] = null;
            of.lockedFlags.remove(FLAGS[f]);
        }
    }

    private void begin() {
        Iterator<WrappedGoal> r = left();
        for (int i = 0; r == null && i < goals.length; i++) {
            if ((running >>> i & 1) != 0) continue;
            int f = flags(i);
            if ((f & of.mchyper$off) != 0) continue;
            WrappedGoal g = at = goals[i];
            if (free(g, f) && does[i].canUse()) take(g, flags(i));
            r = rest;
        }
        while (r != null && r.hasNext()) {
            WrappedGoal g = r.next();
            if (g.isRunning()) continue;
            // asked for its flags as often as the game asks: a goal may answer that itself
            if ((bits(g.getFlags()) & of.mchyper$off) == 0 && free(g, bits(g.getFlags())) && g.canUse()) take(g, bits(g.getFlags()));
        }
    }

    private boolean free(WrappedGoal g, int f) {
        for (; f != 0; f &= f - 1) {
            WrappedGoal by = holder(Integer.numberOfTrailingZeros(f));
            if (by == null ? g.getPriority() == Integer.MAX_VALUE : !by.canBeReplacedBy(g)) return false;
        }
        return true;
    }

    private void take(WrappedGoal g, int f) {
        for (; f != 0; f &= f - 1) {
            int k = Integer.numberOfTrailingZeros(f);
            WrappedGoal by = holder(k);
            if (by != null) by.stop();
            of.lockedFlags.put(FLAGS[k], g);
            holds[k] = g;
        }
        g.start();
    }

    private void run(boolean all) {
        Iterator<WrappedGoal> r = left();
        for (int i = 0; r == null && i < goals.length; i++) {
            long on = running & -1L << i;
            if (on == 0) break;
            at = goals[i = Long.numberOfTrailingZeros(on)];
            if (all || does[i].requiresUpdateEveryTick()) does[i].tick();
            r = rest;
        }
        while (r != null && r.hasNext()) {
            WrappedGoal g = r.next();
            if (g.isRunning() && (all || g.requiresUpdateEveryTick())) g.tick();
        }
    }
}
