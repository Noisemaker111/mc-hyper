import java.lang.reflect.*;
import java.util.*;

/** `synchronized` methods of every shape: the lock is held inside, given back however the method is left, and seen by other threads. */
public class Locks {
    static StringBuilder out = new StringBuilder("R:");
    int n;
    boolean held() { return Thread.holdsLock(this); }

    synchronized void nothing() { n++; }
    synchronized int small(int a) { return held() ? a + n : -1; }
    synchronized long wide(long a, double b) { return held() ? a + (long) b : -1; }
    synchronized float single(float f) { return held() ? f / 2 : -1; }
    synchronized double twice(double d) { return held() ? d * 2 : -1; }
    synchronized String text(Object o) { return held() + ":" + o; }
    static synchronized int still(int a) { return Thread.holdsLock(Locks.class) ? a * 3 : -1; }
    static synchronized String name() { return Locks.class.getName() + Thread.holdsLock(Locks.class); }

    synchronized int table(int k) {
        switch (k) { case 0: return 10; case 1: n += 5; case 2: return n; case 3: break; case 4: throw new IllegalStateException("four"); default: return -k; }
        return held() ? 33 : 0;
    }
    synchronized String lookup(int k) {
        String s = "";
        for (int i = 0; i < 3; i++) switch (k * 1000 + i) { case 1000: s += "a"; continue; case 2001: s += "b"; break; case -999: return s + "c"; case 900000: s += "d"; default: s += i; }
        return s;
    }
    synchronized int loop(int top) { int sum = 0; for (int i = 0; i < top; i++) { if (i % 7 == 3) continue; sum += i ^ n; if (sum > 100000) return sum; } return sum; }
    synchronized int again(int depth) { return depth == 0 ? (held() ? 1 : 0) : again(depth - 1) + 1; }
    synchronized int catches(int k) {
        try { if (k == 1) throw new RuntimeException("in"); return k == 2 ? Integer.parseInt("x") : k; }
        catch (NumberFormatException e) { return -2; }
        catch (RuntimeException e) { n++; return held() ? -1 : 0; }
        finally { n += 2; }
    }
    synchronized void fails(int k) throws Exception { int[] a = new int[2]; a[k] = 1; if (k == 1) throw new Exception("one"); Object o = "s"; if (k == 0) ((Integer) o).intValue(); }
    synchronized int changes(Locks other) { Locks me = this; me = other; return (held() ? 1 : 0) + (me.held() ? 2 : 0); }
    synchronized void overflows() { overflows(); }
    static synchronized void staticFails() { throw new UnsupportedOperationException("static"); }

    record Pair(Object a, List<Object> b) {}

    void round(int i) throws Exception {
        nothing();
        out.append(small(i)).append(wide(i, 2.5)).append(single(i)).append(twice(i)).append(text(i)).append(still(i)).append(name());
        for (int k = -1; k < 6; k++) { try { out.append(table(k)); } catch (IllegalStateException e) { out.append(e.getMessage()); } out.append(held()); }
        for (int k : new int[] {-1, 0, 1, 2, 900}) out.append(lookup(k));
        out.append(loop(40)).append(again(9)).append(held());
        for (int k = 0; k < 4; k++) out.append(catches(k)).append(held());
        for (int k = 0; k < 3; k++) { try { fails(k); } catch (Exception e) { out.append(e.getClass().getSimpleName()).append(held()); } }
        out.append(changes(new Locks())).append(held());
        try { staticFails(); } catch (UnsupportedOperationException e) { out.append(e.getStackTrace()[0].getMethodName()).append(Thread.holdsLock(Locks.class)); }
        StringBuffer b = new StringBuffer();
        for (char c = 'a'; c < 'f'; c++) b.append(c).append((int) c).append("-");
        out.append(b.reverse()).append(b.length()).append(' ');
    }

    static int shared;
    static synchronized void step() { int seen = shared; if (seen % 50 == 0) Thread.yield(); shared = seen + 1; }

    public static void main(String[] args) throws Exception {
        Locks l = new Locks();
        for (int i = 0; i < 80; i++) l.round(i);
        try { l.overflows(); } catch (StackOverflowError e) { out.append("deep ").append(l.held()); }
        Thread[] ts = new Thread[6];
        for (int i = 0; i < ts.length; i++) (ts[i] = new Thread(() -> { for (int k = 0; k < 500; k++) step(); })).start();
        for (Thread t : ts) t.join();
        out.append(shared).append(' ');
        for (Method m : new TreeMap<>(Map.of("a", Locks.class.getDeclaredMethod("nothing"), "b", Locks.class.getDeclaredMethod("name"), "c", Locks.class.getDeclaredMethod("round", int.class))).values()) out.append(m).append(' ').append(Modifier.isSynchronized(m.getModifiers())).append(' ');
        // What `Objects` asks of values of every kind.
        Object[] vs = {null, "text", "hé", 7, 7L, 1.5f, 1.5, 'c', true, (byte) 3, (short) 4, Locks.class.getName(), List.of(1, "b"), new Pair("x", List.of(2)), new Pair("x", List.of(2)), Thread.State.NEW.name(), Optional.of(3)};
        for (int r = 0; r < 80; r++) for (Object a : vs) { out.append(Objects.hashCode(a)).append(' '); if (r == 0) out.append(Objects.hash(a, r, "q")).append(' '); for (Object b : vs) out.append(Objects.equals(a, b) ? 1 : 0); }
        int[] array = {1};
        out.append(Objects.equals(array, array)).append(Objects.equals(array, new int[] {1})).append(Objects.hashCode(array) == System.identityHashCode(array)).append(Objects.hashCode(Locks.class) == Locks.class.hashCode());
        throw new RuntimeException(out.toString());
    }
}
