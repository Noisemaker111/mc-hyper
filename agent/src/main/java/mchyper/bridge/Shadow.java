// Runtime shadow verification: a sample of patched calls also runs stock and compares; the first mismatch disables that patch for the rest of the run.
package mchyper.bridge;

import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.atomic.AtomicLong;
import mchyper.agent.Json;
import mchyper.agent.Log;

public final class Shadow {
    private static final Map<String, Shadow> ALL = new ConcurrentHashMap<String, Shadow>();
    /** Every call is verified until this many calls, then one in {@link #every}. */
    static volatile long warmup = 16, every = 64;

    private static final class Box {
        int s;
        long c, verified, fallbacks, bytesIn, bytesOut, nanos;
    }

    public final String id;
    private volatile boolean disabled;
    private volatile boolean warmed;
    private volatile String disabledWhy;
    private final AtomicLong calls = new AtomicLong(), mismatches = new AtomicLong();
    private final List<Box> boxes = new CopyOnWriteArrayList<Box>();
    private final ThreadLocal<Box> local = new ThreadLocal<Box>() {
        @Override protected Box initialValue() {
            Box b = new Box();
            boxes.add(b);
            return b;
        }
    };

    private Shadow(String id) { this.id = id; }

    public static Shadow of(String id) {
        Shadow s = ALL.get(id);
        if (s == null) {
            Shadow fresh = new Shadow(id);
            s = ((ConcurrentHashMap<String, Shadow>) ALL).putIfAbsent(id, fresh);
            if (s == null) s = fresh;
        }
        return s;
    }

    public boolean disabled() { return disabled; }

    /** Counts one patched call and says whether it must also run stock and compare. */
    boolean sample() {
        if (warmed) {
            long e = every;
            if (e > 1) {
                Box b = local.get();
                int k = b.s + 1;
                if (k < e) {
                    b.s = k;
                    return false;
                }
                b.s = 0;
                calls.addAndGet(k);
                return true;
            }
        }
        long n = calls.incrementAndGet();
        long w = warmup, e = every;
        if (n <= w) return true;
        if (e > 1) warmed = true;
        return n % e == 0;
    }

    /** Whether the next call would be sampled, without counting it (racy by design: at worst one call more or less is sampled). */
    boolean peekSample() {
        if (warmed) {
            long e = every;
            if (e > 1) return local.get().s + 1 >= e;
        }
        long n = calls.get() + 1;
        return n <= warmup || n % every == 0;
    }

    /** Counts a patched call that was not sampled. */
    void count() {
        if (warmed) local.get().c++;
        else {
            long n = calls.incrementAndGet();
            if (n > warmup && every > 1) warmed = true;
        }
    }

    /** Counts patched calls whose caller samples them itself. */
    void count(int k) {
        if (warmed) local.get().c += k;
        else {
            long n = calls.addAndGet(k);
            if (n > warmup && every > 1) warmed = true;
        }
    }

    private long totalCalls() {
        long n = calls.get();
        for (Box b : boxes) n += b.s + b.c;
        return n;
    }

    void verified() { local.get().verified++; }

    void fallback() { local.get().fallbacks++; }

    void work(long in, long out, long ns) {
        Box b = local.get();
        b.bytesIn += in;
        b.bytesOut += out;
        b.nanos += ns;
    }

    /** Stock and patched disagreed: the patch is off for the rest of this run, and the call that saw it returns the stock result. */
    void mismatch(String detail) {
        mismatches.incrementAndGet();
        if (!disabled) {
            disabledWhy = detail;
            disabled = true;
            Log.say("SHADOW MISMATCH in " + id + ": " + detail + "; patch disabled for the rest of this run, stock code serves every call");
        }
    }

    /** Called when a call sequence leaves the emulated contract: the patch stays correct for this call but is switched off. */
    void unsupported(String detail) {
        if (!disabled) {
            disabledWhy = "unsupported call sequence: " + detail;
            disabled = true;
            Log.say("patch " + id + " disabled: " + disabledWhy);
        }
    }

    /** Test hooks: sampling rate, and a fresh state for one patch id. */
    public static void testSampling(long w, long e) {
        warmup = w;
        every = e;
        for (Shadow s : ALL.values()) s.warmed = false;
    }

    public static void testReset(String id) { ALL.remove(id); }

    public static Shadow get(String id) { return ALL.get(id); }

    public long mismatches() { return mismatches.get(); }

    public static List<Object> report() {
        List<Object> out = new ArrayList<Object>();
        for (Shadow s : new TreeMap<String, Shadow>(ALL).values()) {
            long c = s.calls.get(), v = 0, f = 0, bi = 0, bo = 0, ns = 0;
            for (Box b : s.boxes) { c += b.s + b.c; v += b.verified; f += b.fallbacks; bi += b.bytesIn; bo += b.bytesOut; ns += b.nanos; }
            Map<String, Object> m = Json.map("id", s.id, "state", s.disabled ? "disabled" : "active", "calls", c,
                "verified", v, "mismatches", s.mismatches.get(), "stockFallbacks", f,
                "bytesIn", bi, "bytesOut", bo, "patchedNanos", ns);
            if (s.disabledWhy != null) m.put("disabledBecause", s.disabledWhy);
            out.add(m);
        }
        return out;
    }
}
