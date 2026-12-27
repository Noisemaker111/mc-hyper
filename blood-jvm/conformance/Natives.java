import java.nio.ByteBuffer;
import java.nio.file.Path;
import java.util.Arrays;

/** Native methods of a library the program brings (`Natives.c`), which calls back into Java. */
public class Natives {
    static final StringBuilder out = new StringBuilder("R:");
    static void say(Object value) { out.append(value).append(' '); }

    static class Sub extends Natives { String who() { return "sub"; } }
    String who() { return "base"; }
    float real = 1.5f;
    byte tiny = -3;
    String text = "unset";
    static long total = -5;

    static native String many(int a, long b, byte d, short e, char f, boolean g, long h, float i, double j, double k, double l, double m, double n, double o, double p, float q, double r);
    static native byte small(int x);
    static native float half(float x);
    static native int over(int x);
    static native int over(String s);
    static native int a_name();
    static native int registered(int x);
    static native int missing();
    native String calls();
    native String fields();
    native String classes();
    static native int nest(int n);
    static native int arrays(int[] ints, double[] reals, Object[] names, boolean[] flags);
    static native String throwing(int how, String[] names, int[] ints);
    static native String text(String s);
    static native ByteBuffer direct();
    static native int written(ByteBuffer b);
    static native void hold(Object o);
    static native boolean gone();
    static native int unattached();

    double sum(int a, long b, float c, double d, byte e, boolean f, char g, short h, int i, long j, double k, double l, double m, double n, double o, double p, double q, float r) {
        return a + b * 2 + c * 3 + d * 5 + e * 7 + (f ? 11 : 0) + g * 13 + h * 17 + i * 19 + j * 23 + k * 29 + l * 31 + m * 37 + n * 41 + o * 43 + p * 47 + q * 53 + r * 59;
    }
    static float twice(float x) { return x * 2; }
    static int nestBack(int n) {
        byte[] garbage = new byte[100_000];
        try { if (n == 3 && meet.get() != null) meet.get().await(); } catch (Exception e) { throw new IllegalStateException(e); }
        return nest(n) + garbage.length / 100_000;
    }
    static void fails() { throw new IllegalStateException("from Java"); }
    static void holdOne() { hold(new byte[10]); }

    public static void main(String[] args) throws Exception {
        try { registered(1); say("bound"); } catch (UnsatisfiedLinkError e) { say("unbound"); }
        try { System.load("/no/such/library.so"); say("loaded"); } catch (UnsatisfiedLinkError e) { say(e.getMessage()); }
        Path library = java.nio.file.Files.createTempFile("natives", ".so");
        try (var in = Natives.class.getResourceAsStream("/libnatives.so")) { java.nio.file.Files.write(library, in.readAllBytes()); }
        System.load(library.toString());
        java.nio.file.Files.delete(library);

        say(many(-1, 1L << 40, (byte) -2, (short) -3, 'z', true, -4L, 1.5f, 2.5, 3.5, 4.5, 5.5, 6.5, 7.5, 8.5, 9.5f, 10.5));
        say(small(200) + "," + half(5) + "," + over(1) + "," + over("four") + "," + a_name() + "," + registered(5));
        try { missing(); } catch (UnsatisfiedLinkError e) { say("missing"); }
        var sub = new Sub();
        say(sub.calls());
        say(sub.fields() + "," + sub.real + "," + sub.tiny + "," + sub.text + "," + total);
        say(sub.classes());
        say(nest(40));
        int[] ints = {1, 2, 3, 4};
        double[] reals = {1.25, 0};
        String[] names = {"first", null};
        boolean[] flags = new boolean[3];
        say(arrays(ints, reals, names, flags) + Arrays.toString(ints) + Arrays.toString(reals) + Arrays.toString(names) + Arrays.toString(flags));
        for (int how = 1; how <= 6; how++) {
            try { say(throwing(how, names, ints)); } catch (Throwable e) { say(e.getClass().getName() + (how == 4 || how == 5 ? ":" + e.getMessage() : "")); }
        }
        say(text("a\0é漢😀"));
        ByteBuffer direct = direct();
        direct.put(3, (byte) 42);
        say(written(direct) + "," + direct.capacity());
        holdOne();
        for (int i = 0; i < 100 && !gone(); i++) { System.gc(); byte[][] more = new byte[40][1_000_000]; }
        say(gone());
        say(unattached());
        // Threads inside natives at once, each waiting in Java for the other.
        var pair = new java.util.concurrent.CyclicBarrier(2);
        int[] got = new int[2];
        Thread[] two = new Thread[2];
        for (int i = 0; i < 2; i++) {
            int me = i;
            two[i] = new Thread(() -> { meet.set(pair); got[me] = nest(5 + me); });
            two[i].start();
        }
        for (Thread t : two) t.join();
        say(got[0] + "," + got[1]);
        throw new RuntimeException(out.toString());
    }
    static final ThreadLocal<java.util.concurrent.CyclicBarrier> meet = new ThreadLocal<>();
}
