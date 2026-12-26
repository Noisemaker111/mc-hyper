// A creature's brain (Brain.tick): which memories it holds and which of its behaviours run are kept as bits, told of every change, and Blood says which behaviours could start
// (blood-dropin/minds.blood). Every attempt that could succeed is the game's own code, a mod's included, in the game's order; an attempt is only left out when a memory it asks for
// first of all rules it out, which has no other effect.
package net.minecraft.world.entity.ai;

import java.lang.reflect.*;
import java.nio.*;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import mchyper.bridge.*;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.ai.behavior.*;
import net.minecraft.world.entity.ai.memory.*;
import net.minecraft.world.entity.schedule.Activity;

@SuppressWarnings({ "unchecked", "rawtypes" })
public final class HyperMind implements Minds.Watch {
    private static final int ROW = 6, ROWS = 256, HELD = 127, PLANS = 4096;
    private static final String DECLARED = "net.minecraft.world.entity.ai.behavior.declarative.BehaviorBuilder$";
    private static final Behavior.Status STOPPED = Behavior.Status.STOPPED, RUNNING = Behavior.Status.RUNNING;
    private static int ids;

    /** A brain's rows as Blood reads them; brains of a kind share them. */
    private static final class Plan {
        final ByteBuffer rowsB;
        final long at;
        final int length;
        Plan(long[] rows) {
            rowsB = Moves.room(Math.max(8, rows.length * 8));
            rowsB.asLongBuffer().put(rows);
            at = Moves.address(rowsB);
            length = rows.length;
        }
    }

    private static final Map<LongBuffer, Plan> PLANS_OF = new ConcurrentHashMap<>();

    /** Where Blood's answer goes; a brain ticks inside another's behaviour at most by a mod's doing, and then takes the next. */
    private static final class Answer {
        final ByteBuffer b = Moves.room(ROWS / 8);
        final LongBuffer bits = b.asLongBuffer();
        final long at = Moves.address(b);
    }

    private static final ThreadLocal<Answer> ANSWER = ThreadLocal.withInitial(Answer::new);

    private final Brain<?> of;
    private final Thread owner = Thread.currentThread();
    private final Answer answer = ANSWER.get();
    private final MemoryModuleType[] types;
    /** By a memory type's number: its bit here plus one. */
    private byte[] bitOf = new byte[0];
    private final ExpirableValue[] values;
    private long held0, held1, dies0, dies1, active;
    private boolean refused;

    private Plan plan;
    private BehaviorControl[] behaviors;
    private int[] group;
    private Activity[] activities;
    private int shape;
    private final long[] running = new long[ROWS / 64], asked = new long[ROWS / 64];

    private HyperMind(Brain<?> of) {
        this.of = of;
        int n = of.memories.size();
        types = new MemoryModuleType[n];
        values = new ExpirableValue[n];
        if (n > HELD) { refused = true; return; }
        int i = 0;
        for (MemoryModuleType<?> t : of.memories.keySet()) {
            synchronized (HyperMind.class) { if (t.mchyper$id == 0) t.mchyper$id = ++ids; }
            if (bitOf.length <= t.mchyper$id) bitOf = Arrays.copyOf(bitOf, t.mchyper$id + 1);
            bitOf[t.mchyper$id] = (byte) (i + 1);
            types[i++] = t;
        }
        for (Map.Entry<MemoryModuleType<?>, Optional<? extends ExpirableValue<?>>> e : of.memories.entrySet()) put(e.getKey(), e.getValue());
    }

    /** The brain's bits, or null when the game must do it. */
    private static HyperMind of(Brain<?> b) {
        if (b.mchyper$mind == null) {
            if (!Minds.PART.on()) return null;
            b.mchyper$mind = new HyperMind(b);
        }
        HyperMind m = (HyperMind) b.mchyper$mind;
        return m.refused || (b.mchyper$open & 1) != 0 || m.owner != Thread.currentThread() || !Minds.PART.on() ? null : m;
    }

    private int bit(MemoryModuleType<?> t) { return t.mchyper$id < bitOf.length ? bitOf[t.mchyper$id] - 1 : -1; }

    @Override public void put(Object type, Object value) {
        int i = bit((MemoryModuleType<?>) type);
        if (i < 0) { refused = true; return; }
        ExpirableValue<?> v = ((Optional<ExpirableValue<?>>) value).orElse(null);
        values[i] = v;
        long b = 1L << i;
        boolean dies = v != null && v.canExpire();
        if (i < 64) {
            held0 = v != null ? held0 | b : held0 & ~b;
            dies0 = dies ? dies0 | b : dies0 & ~b;
        } else {
            held1 = v != null ? held1 | b : held1 & ~b;
            dies1 = dies ? dies1 | b : dies1 & ~b;
        }
    }

    @Override public void status(int row, Object status) {
        if (status == RUNNING) running[row >> 6] |= 1L << row; else running[row >> 6] &= ~(1L << row);
    }

    // ---- what a behaviour needs before it does anything ----

    private static final class Needs {
        final HyperMind of;
        long has0, has1, not0, not1;
        Needs(HyperMind of) { this.of = of; }

        void add(MemoryModuleType<?> t, MemoryStatus s) {
            int i = of.bit(t);
            if (i < 0) i = HELD; // a memory this brain has no place for: never as asked
            long b = 1L << i;
            boolean not = i != HELD && s == MemoryStatus.VALUE_ABSENT;
            if (i != HELD && s == MemoryStatus.REGISTERED) return;
            if (i < 64) { if (not) not0 |= b; else has0 |= b; } else if (not) not1 |= b; else has1 |= b;
        }

        boolean met() { return (has0 & ~of.held0 | has1 & ~of.held1 | not0 & of.held0 | not1 & of.held1) == 0; }
    }

    private static final Map<Class<?>, Boolean> OWN_RULES = new ConcurrentHashMap<>();
    private static final Map<Class<?>, Field[]> PARTS = new ConcurrentHashMap<>();

    /** Whether a kind of behaviour has its own idea of its status or of the memories it needs. */
    private static boolean ownRules(Class<?> c) {
        return OWN_RULES.computeIfAbsent(c, k -> {
            try {
                for (Class<?> x = k; x != Behavior.class && x != GateBehavior.class && x != OneShot.class; x = x.getSuperclass()) {
                    if (x == null) return true;
                    for (Method m : x.getDeclaredMethods()) if (m.getName().equals("getStatus") || m.getName().equals("hasRequiredMemories")) return true;
                }
                return false;
            } catch (Throwable t) { return true; } // a class of the client's in one of its signatures
        });
    }

    private static boolean fixed(Map<?, ?> m) {
        String n = m.getClass().getName();
        return n.startsWith("com.google.common.collect.") && !n.contains("Hash") || n.startsWith("java.util.ImmutableCollections") || n.startsWith("java.util.Collections$");
    }

    private Needs needs(BehaviorControl<?> b) {
        Needs n = new Needs(this);
        Class<?> c = b.getClass();
        if (b instanceof OneShot) {
            if (!c.getName().equals(DECLARED + "1")) return n;
            try { declared(part(b, 0), n); } catch (ReflectiveOperationException | RuntimeException e) { return new Needs(this); }
            return n;
        }
        if (!(b instanceof Behavior || b instanceof GateBehavior) || ownRules(c)) return n;
        Map<MemoryModuleType<?>, MemoryStatus> m = b instanceof Behavior ? ((Behavior<?>) b).entryCondition : ((GateBehavior<?>) b).entryCondition;
        if (fixed(m)) for (Map.Entry<MemoryModuleType<?>, MemoryStatus> e : m.entrySet()) n.add(e.getKey(), e.getValue());
        return n;
    }

    /** The captured values of one of the builder's nameless classes, in the order it uses them. */
    private static Object part(Object o, int k) throws ReflectiveOperationException {
        Field[] f = PARTS.get(o.getClass());
        if (f == null) {
            List<Field> all = new ArrayList<>();
            for (Field x : o.getClass().getDeclaredFields()) if (x.getName().startsWith("val$")) { x.setAccessible(true); all.add(x); }
            PARTS.put(o.getClass(), f = all.toArray(new Field[0]));
        }
        return f[k].get(o);
    }

    /** Adds the memories a declared behaviour asks for before anything of its own runs; false once something could have run. */
    private static boolean declared(Object t, Needs n) throws ReflectiveOperationException {
        String c = t.getClass().getName();
        if (!c.startsWith(DECLARED)) return false;
        switch (c.substring(DECLARED.length())) {
            case "PureMemory$1": {
                Object when = part(t, 0);
                Method m = when.getClass().getMethod("memory");
                m.setAccessible(true);
                String k = when.getClass().getSimpleName();
                n.add((MemoryModuleType<?>) m.invoke(when), k.equals("Present") ? MemoryStatus.VALUE_PRESENT : k.equals("Absent") ? MemoryStatus.VALUE_ABSENT : MemoryStatus.REGISTERED);
                return true;
            }
            case "Constant$1": return true;
            case "Instance$2": declared(part(t, 0), n); return false; // then its function runs
            case "Instance$1": case "Instance$3": case "Instance$4": case "Instance$5": {
                int last = c.charAt(c.length() - 1) - '0', parts = last == 1 ? 2 : last;
                for (int k = 0; k < parts; k++) if (!declared(part(t, k), n)) return false;
                return false; // then its function runs
            }
            default: return false;
        }
    }

    // ---- the rows ----

    /** How many behaviours the brain has, where a mod holds the map itself. */
    private int count() {
        int n = 0;
        for (Map<?, ? extends Set<?>> m : of.availableBehaviorsByPriority.values()) for (Set<?> s : m.values()) n = n * 31 + s.size() + 1;
        return n;
    }

    private boolean lay() {
        if (behaviors != null) for (int i = 0; i < behaviors.length; i++) mark(behaviors[i], null, 0, this);
        behaviors = null;
        plan = null;
        Arrays.fill(running, 0);
        Arrays.fill(asked, 0);
        List<BehaviorControl> all = new ArrayList<>();
        List<Activity> kinds = new ArrayList<>();
        int[] groups = new int[ROWS];
        long[] rows = new long[ROWS * ROW];
        int g = 0;
        for (Map<Activity, ? extends Set> m : ((Map<Integer, Map<Activity, Set>>) (Map) of.availableBehaviorsByPriority).values()) for (Map.Entry<Activity, ? extends Set> e : m.entrySet()) {
            int a = kinds.indexOf(e.getKey());
            if (a < 0) { a = kinds.size(); kinds.add(e.getKey()); }
            for (BehaviorControl b : (Set<BehaviorControl>) e.getValue()) {
                int i = all.size();
                if (i == ROWS || a >= 64) { refused = true; return false; }
                Needs n = needs(b);
                rows[i * ROW] = n.has0;
                rows[i * ROW + 1] = n.has1;
                rows[i * ROW + 2] = n.not0;
                rows[i * ROW + 3] = n.not1;
                rows[i * ROW + 4] = 1L << a;
                rows[i * ROW + 5] = g;
                groups[i] = g;
                all.add(b);
            }
            g++;
        }
        int n = all.size();
        LongBuffer key = LongBuffer.wrap(Arrays.copyOf(rows, n * ROW));
        Plan p = PLANS_OF.get(key);
        if (p == null) {
            if (PLANS_OF.size() >= PLANS) { refused = true; return false; }
            PLANS_OF.put(key, p = new Plan(key.array()));
        }
        behaviors = all.toArray(new BehaviorControl[0]);
        group = groups;
        activities = kinds.toArray(new Activity[0]);
        for (int i = 0; i < n; i++) {
            BehaviorControl b = behaviors[i];
            if (!mark(b, this, i, null)) asked[i >> 6] |= 1L << i;
            else if (b.getStatus() == RUNNING) running[i >> 6] |= 1L << i;
        }
        plan = p;
        of.mchyper$built = true;
        of.mchyper$turned = true;
        shape = (of.mchyper$open & 2) != 0 ? count() : 0;
        return true;
    }

    /** Has the behaviour tell this brain of its status; false when its status must be asked for. With {@code only} it is let go, if it is that one's. */
    private static boolean mark(BehaviorControl b, HyperMind to, int row, HyperMind only) {
        if (!(b instanceof OneShot || b instanceof Behavior || b instanceof GateBehavior)) return false;
        Object was = b instanceof OneShot ? ((OneShot) b).mchyper$mind : b instanceof Behavior ? ((Behavior) b).mchyper$mind : ((GateBehavior) b).mchyper$mind;
        Object now = to;
        if (only != null) { if (was != only) return false; }
        else if (was != null) {
            if (was != Minds.SHARED) {
                int r = b instanceof OneShot ? ((OneShot) b).mchyper$row : b instanceof Behavior ? ((Behavior) b).mchyper$row : ((GateBehavior) b).mchyper$row;
                ((HyperMind) was).asked[r >> 6] |= 1L << r;
            }
            now = Minds.SHARED;
        } else if (!(b instanceof OneShot) && ownRules(b.getClass())) return false;
        if (b instanceof OneShot) { ((OneShot) b).mchyper$mind = now; ((OneShot) b).mchyper$row = row; }
        else if (b instanceof Behavior) { ((Behavior) b).mchyper$mind = now; ((Behavior) b).mchyper$row = row; }
        else { ((GateBehavior) b).mchyper$mind = now; ((GateBehavior) b).mchyper$row = row; }
        return now == to;
    }

    private boolean laid() {
        if (plan == null || !of.mchyper$built || (of.mchyper$open & 2) != 0 && shape != count()) return lay();
        return true;
    }

    private void turn() {
        long a = 0;
        for (int i = 0; i < activities.length; i++) if (of.activeActivities.contains(activities[i])) a |= 1L << i;
        active = a;
        of.mchyper$turned = false;
    }

    private boolean is(long[] bits, int i) { return (bits[i >> 6] >>> i & 1) != 0; }

    // ---- in place of the game's loops; false when the game must run its own ----

    /** Brain.forgetOutdatedMemories: only a memory that is held and can run out has anything to do. */
    public static boolean forget(Brain<?> b) {
        HyperMind m = of(b);
        if (m == null) return false;
        for (int w = 0; w < 2; w++) for (long d = w == 0 ? m.dies0 : m.dies1; d != 0; d &= d - 1) {
            int i = w * 64 + Long.numberOfTrailingZeros(d);
            ExpirableValue<?> v = m.values[i];
            if (v == null) continue;
            if (v.hasExpired()) b.eraseMemory(m.types[i]);
            v.tick();
        }
        return true;
    }

    /** Brain.startEachNonRunningBehavior. */
    public static boolean start(Brain<?> b, ServerLevel level, LivingEntity e) {
        HyperMind m = of(b);
        if (m == null || e.getBrain() != b || !m.laid()) return false;
        if (b.mchyper$turned) m.turn();
        if (Minds.PART.sample() && !m.verify(e)) return false;
        m.go(level, e);
        return true;
    }

    private void go(ServerLevel level, LivingEntity e) {
        long time = level.getGameTime();
        int n = behaviors.length, from = 0, inside = -1;
        BehaviorControl[] all = behaviors;
        again:
        while (from < n) {
            long h0 = held0, h1 = held1, a = active;
            if (MindNative.ready(plan.at, plan.length, h0, h1, a, inside, from, answer.at, ROWS / 64) == 0) { Minds.PART.refuse("a trap in Blood"); rest(level, e, time, from, inside); return; }
            // read whole: a behaviour could tick another brain
            long w0 = answer.bits.get(0), w1 = answer.bits.get(1), w2 = answer.bits.get(2), w3 = answer.bits.get(3);
            for (int w = 0; w < 4; w++) for (long c = w == 0 ? w0 : w == 1 ? w1 : w == 2 ? w2 : w3; c != 0; c &= c - 1) {
                int i = w * 64 + Long.numberOfTrailingZeros(c);
                if (is(asked, i) ? all[i].getStatus() != STOPPED : is(running, i)) continue;
                all[i].tryStart(level, e, time);
                if (e.getBrain() != of || behaviors != all || refused || !of.mchyper$built) { rest(level, e, time, i + 1, group[i]); return; }
                if (of.mchyper$turned) turn();
                if (held0 != h0 || held1 != h1 || active != a) { from = i + 1; inside = group[i]; continue again; }
            }
            return;
        }
    }

    /** The rows from one on, each tried as the game does: the creature got another brain, or this one other behaviours. */
    private void rest(ServerLevel level, LivingEntity e, long time, int from, int inside) {
        BehaviorControl[] all = behaviors;
        int[] in = group;
        boolean on = true;
        for (int i = from; i < all.length; i++) {
            if (in[i] != inside) {
                inside = in[i];
                on = false;
                for (Map<Activity, ? extends Set> m : ((Map<Integer, Map<Activity, Set>>) (Map) of.availableBehaviorsByPriority).values()) for (Map.Entry<Activity, ? extends Set> x : m.entrySet())
                    if (x.getValue().contains(all[i]) && of.activeActivities.contains(x.getKey())) on = true;
            }
            if (on && all[i].getStatus() == STOPPED) all[i].tryStart(level, e, time);
        }
    }

    /** Brain.tickEachRunningBehavior. */
    public static boolean tick(Brain<?> b, ServerLevel level, LivingEntity e) {
        HyperMind m = of(b);
        if (m == null || !m.laid()) return false;
        long time = level.getGameTime();
        BehaviorControl[] all = m.behaviors;
        long r0 = m.now(0), r1 = m.now(1), r2 = m.now(2), r3 = m.now(3);
        for (int w = 0; w < 4; w++) for (long c = w == 0 ? r0 : w == 1 ? r1 : w == 2 ? r2 : r3; c != 0; c &= c - 1) all[w * 64 + Long.numberOfTrailingZeros(c)].tickOrStop(level, e, time);
        return true;
    }

    /** The rows of a word that run. */
    private long now(int w) {
        long r = running[w];
        for (long q = asked[w]; q != 0; q &= q - 1) {
            long b = q & -q;
            if (behaviors[w * 64 + Long.numberOfTrailingZeros(q)].getStatus() == RUNNING) r |= b; else r &= ~b;
        }
        return r;
    }

    // ---- behaviours made of others ----

    private Needs needsOf(ShufflingList.WeightedEntry e) {
        Needs n = (Needs) e.mchyper$needs;
        if (n == null || n.of != this) e.mchyper$needs = n = needs((BehaviorControl<?>) e.data);
        return n;
    }

    /** GateBehavior.tryStart past its memories, which are as it needs them, and past the shuffle: the streams of its policies as plain loops. False when the game must do it. */
    public static boolean pick(GateBehavior g, ServerLevel level, LivingEntity e, long time) {
        Brain<?> b = e.getBrain();
        HyperMind m = of(b);
        if (m == null) return false;
        boolean one = g.runningPolicy == GateBehavior.RunningPolicy.RUN_ONE;
        List<ShufflingList.WeightedEntry> l = g.behaviors.entries;
        for (int i = 0, n = l.size(); i < n; i++) {
            ShufflingList.WeightedEntry x = l.get(i);
            BehaviorControl k = (BehaviorControl) x.data;
            if (k.getStatus() != STOPPED) continue;
            if (e.getBrain() == b && !m.needsOf(x).met()) continue;
            if (k.tryStart(level, e, time) && one) return true;
        }
        return true;
    }

    /** The first half of GateBehavior.tickOrStop and whether anything in it still runs: 0 the game must do it, 1 something runs, 2 nothing does. */
    public static int run(GateBehavior g, ServerLevel level, LivingEntity e, long time) {
        if (!Minds.PART.on()) return 0;
        List<ShufflingList.WeightedEntry> l = g.behaviors.entries;
        int n = l.size();
        for (int i = 0; i < n; i++) {
            BehaviorControl k = (BehaviorControl) l.get(i).data;
            if (k.getStatus() == RUNNING) k.tickOrStop(level, e, time);
        }
        for (int i = 0; i < n; i++) if (((BehaviorControl) l.get(i).data).getStatus() == RUNNING) return 1;
        return 2;
    }

    // ---- against the game ----

    /** Everything kept as bits against the brain itself. */
    private boolean verify(LivingEntity e) {
        for (int i = 0; i < types.length; i++) {
            Optional<? extends ExpirableValue<?>> v = of.memories.get(types[i]);
            boolean has = ((i < 64 ? held0 : held1) >>> i & 1) != 0, dies = ((i < 64 ? dies0 : dies1) >>> i & 1) != 0;
            if (v == null || v.isPresent() != has || has && (values[i] != v.get() || v.get().canExpire() != dies)) return wrong("memory " + types[i]);
        }
        MindNative.ready(plan.at, plan.length, held0, held1, active, -1, 0, answer.at, ROWS / 64);
        int i = 0;
        for (Map<Activity, ? extends Set> m : ((Map<Integer, Map<Activity, Set>>) (Map) of.availableBehaviorsByPriority).values()) for (Map.Entry<Activity, ? extends Set> x : m.entrySet()) {
            boolean on = of.activeActivities.contains(x.getKey());
            for (BehaviorControl b : (Set<BehaviorControl>) x.getValue()) {
                if (i >= behaviors.length || behaviors[i] != b) return wrong("behaviours changed at " + i);
                if (!is(asked, i) && (b.getStatus() == RUNNING) != is(running, i)) return wrong("status of " + b.getClass().getName());
                boolean could = (answer.bits.get(i >> 6) >>> i & 1) != 0;
                if (could && !on || !could && on && !ruledOut(b)) return wrong("whether " + b.getClass().getName() + " could start");
                i++;
            }
        }
        if (i != behaviors.length) return wrong("behaviours went");
        Minds.PART.verified();
        return true;
    }

    /** Whether the game's own look at the memories says no. */
    private boolean ruledOut(BehaviorControl b) {
        if (b instanceof OneShot) {
            Needs n = needs(b);
            for (int i = 0; i < types.length; i++) {
                boolean has = of.checkMemory(types[i], MemoryStatus.VALUE_PRESENT);
                if (((i < 64 ? n.has0 : n.has1) >>> i & 1) != 0 && !has || ((i < 64 ? n.not0 : n.not1) >>> i & 1) != 0 && has) return true;
            }
            return n.has1 < 0;
        }
        Map<MemoryModuleType<?>, MemoryStatus> m = b instanceof Behavior ? ((Behavior<?>) b).entryCondition : ((GateBehavior<?>) b).entryCondition;
        for (Map.Entry<MemoryModuleType<?>, MemoryStatus> e : m.entrySet()) if (!of.checkMemory(e.getKey(), e.getValue())) return true;
        return false;
    }

    private boolean wrong(String why) {
        Minds.PART.mismatch(why);
        refused = true;
        return false;
    }
}
