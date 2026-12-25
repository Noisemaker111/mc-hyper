import java.lang.invoke.*;
import java.lang.reflect.*;
import java.util.*;
import java.util.function.*;

/** java.lang.invoke as the JDK runs it: method and var handles, hidden classes, linkToStatic and Optional with lambdas. */
public class Handles {
    static int counter;
    static long total;
    static String label = "a";
    static byte small; static char letter; static double ratio;
    int x; long y; String name = "n"; volatile int hits;
    static final class Box { final int v; Box(int v) { this.v = v; } int plus(int o) { return v + o; } static int twice(int o) { return o * 2; } }
    static final class Eight {
        String a() { return "a"; } String b() { return "b"; } String c() { return "c"; } String d() { return "d"; }
        String e() { return "e"; } String f() { return "f"; } String g() { return "g"; } String h() { return "h"; }
    }
    interface Greeter { String greet(String who); default String shout(String who) { return greet(who).toUpperCase(); } }
    public static final class Hidden implements Supplier<String> { public String get() { return "hidden"; } }

    public static void main(String[] args) throws Throwable {
        StringBuilder out = new StringBuilder("R:");
        MethodHandles.Lookup l = MethodHandles.lookup();
        MethodHandle plus = l.findVirtual(Box.class, "plus", MethodType.methodType(int.class, int.class));
        MethodHandle twice = l.findStatic(Box.class, "twice", MethodType.methodType(int.class, int.class));
        MethodHandle make = l.findConstructor(Box.class, MethodType.methodType(void.class, int.class));
        long sum = 0;
        for (int i = 0; i < 300; i++) {
            Box b = (Box) make.invokeExact(i);
            sum = sum * 31 + (int) plus.invokeExact(b, (int) twice.invokeExact(i));
        }
        out.append(sum).append(' ');
        // the shapes coremods and event buses use: asType, bindTo, rebind through insert/drop/filter/fold, spreaders, invoke with boxing
        MethodHandle bound = plus.bindTo(new Box(100));
        out.append((int) bound.invoke(5)).append(' ').append((Object) plus.invoke(new Box(1), Integer.valueOf(2))).append(' ');
        MethodHandle shaped = MethodHandles.dropArguments(MethodHandles.insertArguments(plus, 1, 7), 1, String.class);
        out.append((int) shaped.invokeExact(new Box(3), "ignored")).append(' ');
        out.append((int) MethodHandles.filterReturnValue(bound, twice).invoke(1)).append(' ');
        out.append(plus.asType(MethodType.methodType(Object.class, Object.class, Object.class)).invokeWithArguments(new Box(8), 9)).append(' ');
        out.append((int) plus.asSpreader(Object[].class, 2).invoke(new Object[] { new Box(2), 40 })).append(' ');
        MethodHandle join = l.findStatic(String.class, "join", MethodType.methodType(String.class, CharSequence.class, CharSequence[].class));
        out.append((String) join.invoke("-", "p", "q", "r")).append(' ');
        MethodHandle pick = MethodHandles.guardWithTest(
                l.findStatic(Handles.class, "even", MethodType.methodType(boolean.class, int.class)),
                twice, MethodHandles.identity(int.class));
        int picked = 0;
        for (int i = 0; i < 100; i++) picked += (int) pick.invokeExact(i);
        out.append(picked).append(' ');
        MethodHandle thrower = MethodHandles.catchException(l.findStatic(Handles.class, "fail", MethodType.methodType(int.class)),
                IllegalStateException.class, MethodHandles.dropArguments(MethodHandles.constant(int.class, 77), 0, IllegalStateException.class));
        out.append((int) thrower.invokeExact()).append(' ');
        try { out.append((int) plus.invokeExact((Box) null, 1)); } catch (NullPointerException e) { out.append("npe "); }
        try { String s = (String) plus.invokeExact(new Box(1), 1); out.append(s); } catch (WrongMethodTypeException e) { out.append("wmt "); }
        // reflection over the same members
        Method m = Box.class.getDeclaredMethod("plus", int.class);
        out.append(m.invoke(new Box(10), 3)).append(' ');
        out.append((int) l.unreflect(m).invoke(new Box(20), 4)).append(' ');
        // var handles: instance, static of several widths, array
        Handles h = new Handles();
        VarHandle vx = l.findVarHandle(Handles.class, "x", int.class);
        VarHandle vy = l.findVarHandle(Handles.class, "y", long.class);
        VarHandle vn = l.findVarHandle(Handles.class, "name", String.class);
        VarHandle vh = l.findVarHandle(Handles.class, "hits", int.class);
        VarHandle vc = l.findStaticVarHandle(Handles.class, "counter", int.class);
        VarHandle vt = l.findStaticVarHandle(Handles.class, "total", long.class);
        VarHandle vl = l.findStaticVarHandle(Handles.class, "label", String.class);
        VarHandle vs = l.findStaticVarHandle(Handles.class, "small", byte.class);
        VarHandle ve = l.findStaticVarHandle(Handles.class, "letter", char.class);
        VarHandle vr = l.findStaticVarHandle(Handles.class, "ratio", double.class);
        for (int i = 0; i < 50; i++) {
            vx.getAndAdd(h, i); vy.compareAndSet(h, h.y, h.y + i); vh.getAndAdd(h, 1);
            vc.getAndAdd(2); vt.getAndAdd(3L);
        }
        vn.set(h, "renamed"); vl.compareAndSet("a", "b"); vs.set((byte) -5); ve.set('z'); vr.set(2.5);
        out.append(h.x).append(' ').append(h.y).append(' ').append((String) vn.get(h)).append(' ').append(h.hits).append(' ');
        out.append(counter).append(' ').append(total).append(' ').append(label).append(' ').append(small).append(letter).append(ratio).append(' ');
        int[] ints = new int[4]; char[] chars = new char[4]; double[] doubles = new double[2]; short[] shorts = new short[2]; float[] floats = new float[2];
        VarHandle ai = MethodHandles.arrayElementVarHandle(int[].class);
        ai.set(ints, 2, 9); ai.getAndAdd(ints, 2, 4);
        MethodHandles.arrayElementVarHandle(char[].class).set(chars, 1, 'q');
        MethodHandles.arrayElementVarHandle(double[].class).set(doubles, 1, 1.5);
        MethodHandles.arrayElementVarHandle(short[].class).set(shorts, 1, (short) -3);
        MethodHandles.arrayElementVarHandle(float[].class).set(floats, 1, 0.5f);
        out.append(ints[2]).append(chars[1]).append(doubles[1]).append(' ').append(shorts[1]).append(' ').append(floats[1]).append(' ');
        out.append((char) MethodHandles.arrayElementVarHandle(char[].class).get(chars, 1)).append(' ');
        // LambdaMetafactory used by hand, a serializable-free hidden class and a proxy over an interface
        CallSite site = LambdaMetafactory.metafactory(l, "apply", MethodType.methodType(IntBinaryOperator.class),
                MethodType.methodType(int.class, int.class, int.class), l.findStatic(Math.class, "max", MethodType.methodType(int.class, int.class, int.class)),
                MethodType.methodType(int.class, int.class, int.class));
        Greeter g = who -> "hi " + who;
        out.append(g.shout("you")).append(' ');
        out.append(g.getClass().isHidden()).append(' ').append(g.getClass().getSimpleName().startsWith("Handles$$Lambda")).append(' ');
        try (var in = Handles.class.getResourceAsStream("Handles$Hidden.class")) {
            Class<?> c = l.defineHiddenClass(in.readAllBytes(), true, MethodHandles.Lookup.ClassOption.NESTMATE).lookupClass();
            Supplier<?> s = (Supplier<?>) c.getDeclaredConstructor().newInstance();
            out.append(s.get()).append(' ').append(c.isHidden()).append(' ').append(c.getNestHost() == Handles.class).append(' ');
        }
        out.append(Handles.class.isNestmateOf(Box.class)).append(' ');
        // Optional carrying lambdas
        Optional<String> o = Optional.of("value");
        out.append(o.map(v -> v + "!").filter(v -> v.length() > 2).orElse("none")).append(' ');
        out.append(Optional.<String>empty().map(String::length).orElseGet(() -> -1));
        // handles to many methods of one shape, resolved first and then called: each must keep its own target
        MethodHandle[] eight = new MethodHandle[8];
        for (int i = 0; i < 8; i++) eight[i] = l.findVirtual(Eight.class, "abcdefgh".substring(i, i + 1), MethodType.methodType(String.class));
        out.append(' ');
        for (int i = 0; i < 16; i++) out.append((String) eight[i % 8].invoke(new Eight()));
        // reflected members are equal, and hash, by what they name: `HashSet` over getMethods and getDeclaredMethods
        Set<Object> members = new HashSet<>(List.of(Box.class.getDeclaredMethods()));
        members.addAll(List.of(Box.class.getDeclaredMethods()));
        members.add(Box.class.getDeclaredField("v")); members.add(Box.class.getDeclaredField("v"));
        members.add(Box.class.getDeclaredConstructor(int.class)); members.add(Box.class.getDeclaredConstructor(int.class));
        out.append(' ').append(members.size());
        java.lang.reflect.Member made = Box.class.getDeclaredConstructor(int.class);
        out.append(' ').append(made.getName());
        out.append(' ').append(warm()).append(warm());
        throw new RuntimeException(out.toString());
    }

    // Warm `VarHandle` sites of many handles, coordinates and value types through one method each, and `Class.cast`
    // of many mirrors over every kind of object, passing and failing.
    static final class Slot { volatile Object ref; volatile Object other; int n; static volatile Object shared; }
    static Object swap(VarHandle h, Slot on, Object to) { Object was = (Object) h.getVolatile(on); h.compareAndSet(on, was, to); return was; }
    static void put(VarHandle h, Slot on, Object to) { h.set(on, to); }
    static Object at(VarHandle h, Object[] in, int i) { return (Object) h.getVolatile(in, i); }
    static <T> String cast(Class<T> c, Object o) {
        try { T t = c.cast(o); return t == null ? "0" : "+"; } catch (ClassCastException e) { return "-"; }
    }
    static String warm() throws Throwable {
        MethodHandles.Lookup l = MethodHandles.lookup();
        VarHandle[] fields = { l.findVarHandle(Slot.class, "ref", Object.class), l.findVarHandle(Slot.class, "other", Object.class) };
        VarHandle shared = l.findStaticVarHandle(Slot.class, "shared", Object.class);
        VarHandle strings = MethodHandles.arrayElementVarHandle(String[].class);
        VarHandle objects = MethodHandles.arrayElementVarHandle(Object[].class);
        Slot slot = new Slot();
        Object[] values = { "s", 1, 2L, new Box(3), null, new int[1], new String[0], Thread.State.NEW, Handles.class };
        Class<?>[] types = { Object.class, String.class, Integer.class, Comparable.class, Number.class, Box.class, CharSequence.class, int[].class, Object[].class, Enum.class, Class.class };
        String[] some = { "x", "y", null };
        StringBuilder casts = new StringBuilder();
        long sum = 0;
        for (int i = 0; i < 600; i++) {
            Object v = values[i % values.length];
            Object was = swap(fields[i % 2], slot, v);
            put(fields[(i + 1) % 2], slot, was);
            shared.set(v);
            sum = sum * 31 + String.valueOf(was == null || was.getClass().isArray() ? was == null : was).hashCode();
            sum = sum * 31 + String.valueOf(at(strings, some, i % 3)).length() + (at(objects, values, i % 4) == values[i % 4] ? 1 : 0);
            sum += (Object) shared.get() == v ? 1 : 0;
            if (i % 5 == 0) casts.append(cast(types[i / 5 % types.length], values[i / 7 % values.length]));
            if (i % 100 == 0) System.gc();
        }
        try { swap(fields[0], null, "n"); } catch (NullPointerException e) { casts.append("npe"); }
        try { put(null, slot, "n"); } catch (NullPointerException e) { casts.append("npe"); }
        try { at(strings, some, 5); } catch (IndexOutOfBoundsException e) { casts.append("oob"); }
        return sum + casts.toString();
    }

    static boolean even(int v) { return v % 2 == 0; }
    static int fail() { throw new IllegalStateException("x"); }
}
