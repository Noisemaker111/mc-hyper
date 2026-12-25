import java.util.*;
import java.util.function.*;

/** Method references and lambdas at warm call sites: each site runs many times, over several receiver kinds. */
public class Lambdas {
    interface Shape { int area(); default String tag() { return "shape" + area(); } }
    interface Side extends Shape { int side(); default int area() { return side() * side(); } }
    static final class Rect implements Shape { final int w; Rect(int w) { this.w = w; } public int area() { return w * 3; } }
    static class Base { int v; Base(int v) { this.v = v; } int get() { return v; } }
    static final class Twice extends Base { Twice(int v) { super(v); } @Override int get() { return v * 2; } }
    record P(long a, long b) {}

    public static void main(String[] args) {
        StringBuilder out = new StringBuilder("R:");
        // one call site, several lambda shapes, a class instance and an inherited default
        long sum = 0;
        for (int i = 0; i < 300; i++) {
            final int k = i;
            Shape s = switch (i % 4) { case 0 -> () -> k; case 1 -> new Rect(k); case 2 -> (Side) () -> k % 7; default -> () -> -k; };
            sum = sum * 31 + s.area() + s.tag().length();
        }
        out.append(sum).append(' ');
        // virtual method reference whose receiver class changes under one plan
        Function<Base, Integer> get = Base::get;
        long g = 0;
        for (int i = 0; i < 300; i++) g = g * 31 + get.apply(i % 3 == 0 ? new Twice(i) : new Base(i));
        out.append(g).append(' ');
        // captured receiver, static reference, constructor reference, boxing both ways
        Base fixed = new Twice(21);
        Supplier<Integer> sup = fixed::get;
        IntBinaryOperator max = Math::max;
        BinaryOperator<Integer> add = Integer::sum;
        IntFunction<Base> make = Base::new;
        ToIntFunction<Integer> unbox = Integer::intValue;
        Function<String, Integer> len = String::length;
        long m = 0;
        for (int i = 0; i < 200; i++) m = m * 31 + sup.get() + max.applyAsInt(i, 100) + add.apply(i, 1000) + make.apply(i).v + unbox.applyAsInt(i) + len.apply("x" + i);
        out.append(m).append(' ');
        // exceptions out of a warm site, caught by the caller
        Function<Integer, Integer> div = i -> 100 / (i % 5);
        Function<Base, Integer> npe = Base::get;
        int caught = 0;
        for (int i = 0; i < 100; i++) {
            try { caught += div.apply(i); } catch (ArithmeticException e) { caught += 1000; }
            try { caught += npe.apply(i % 9 == 0 ? null : new Base(1)); } catch (NullPointerException e) { caught += 100000; }
        }
        out.append(caught).append(' ');
        // comparator chains through the JDK's own sort: stable, and every comparison a lambda call
        List<P> base = new ArrayList<>();
        for (int i = 0; i < 3000; i++) base.add(new P((i * 7919L) % 101, i % 13));
        base.sort(Comparator.comparingLong((P p) -> p.a()).thenComparingLong(p -> -p.b()).thenComparing(P::b));
        P[] arr = base.toArray(new P[0]);
        Arrays.sort(arr, Comparator.comparingLong(P::b));
        long h = 0;
        for (P p : arr) h = h * 31 + p.a() * 13 + p.b();
        out.append(h).append(' ');
        // captured values of every kind at one warm site, and the one object a lambda without captures makes
        long cap = 0;
        Object first = null;
        int same = 0;
        for (int i = 0; i < 300; i++) {
            long lv = i * 1_000_000_007L; double dv = i / 3.0; float fv = i * 0.5f; char cv = (char) ('a' + i % 26);
            boolean bv = (i & 1) == 0; String sv = "s" + (i % 5); byte yv = (byte) i; short hv = (short) (i * 300);
            LongSupplier all = () -> lv + (long) dv + (long) fv + cv + (bv ? 1 : 0) + sv.length() + yv + hv;
            cap = cap * 31 + all.getAsLong();
            Runnable none = () -> {};
            if (first == null) first = none; else if (first == none) same++;
        }
        out.append(cap).append(' ').append(same);
        throw new RuntimeException(out.toString());
    }
}
