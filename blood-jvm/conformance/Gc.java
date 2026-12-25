import java.lang.invoke.*;
import java.util.*;
import java.util.function.*;
import java.util.stream.*;

/** Keeps objects alive through every kind of root while allocating garbage; run with --gc-stress. */
public class Gc {
  static final class Node {
    final int id; Node next; final String label; final int[] data;
    Node(int id, Node next) { this.id = id; this.next = next; this.label = "n" + id; this.data = new int[] {id, id * 7}; }
  }
  static final List<String> STATICS = new ArrayList<>();
  static final Object[] SLOTS = new Object[16];
  static class Lazy {
    static final String VALUE;
    static { for (int i = 0; i < 200; i++) garbage(i); VALUE = "lazy" + 1; }
    static String held;
  }
  static class Constant { final String name = "constant-field"; }
  static boolean small(String s) { for (int i = 0; i < 20; i++) garbage(i); return s.length() < 3; }
  static String left(String prefix, String s) { garbage(2); return prefix + "<" + s; }
  static String right(String s) { garbage(3); return s + ">"; }
  static class Boom extends RuntimeException { Boom(String m, Throwable c) { super(m, c); } }

  static void garbage(int seed) {
    Object[] junk = new Object[4];
    junk[0] = new int[seed % 37 + 1];
    junk[1] = "junk" + seed;
    junk[2] = new Node(seed, null);
    List<Integer> l = new ArrayList<>(); l.add(seed); junk[3] = l;
  }

  static final class Cell { int a; long b; Object c; double d; boolean e; }
  /** Fresh objects from one allocation site, through collections: each starts zeroed and keeps what it was given. */
  static String cells() {
    Cell prev = null;
    long sum = 0;
    for (int i = 0; i < 3000; i++) {
      Cell c = new Cell();
      if (c.a != 0 || c.b != 0L || c.c != null || c.d != 0.0 || c.e) return "dirty at " + i;
      c.a = i; c.b = i * 3L; c.c = prev; c.d = i / 2.0; c.e = (i & 1) == 0;
      if ((i & 255) == 0) garbage(i);
      prev = c;
    }
    int depth = 0;
    for (Cell c = prev; c != null; c = (Cell) c.c) { depth++; sum += c.a + c.b + (long) c.d + (c.e ? 1 : 0); }
    return depth + ":" + sum;
  }
  /** Arrays of every kind from one site each, of a steady length and of changing ones, through collections: each
   *  starts zeroed, is its own, and keeps what it was given. */
  static String arrays() {
    ArrayList<Object[]> kept = new ArrayList<>();
    long sum = 0;
    for (int i = 0; i < 3000; i++) {
      int n = i % 500 < 400 ? 3 : i % 7;
      boolean[] z = new boolean[n]; byte[] b = new byte[n]; char[] c = new char[n]; short[] h = new short[n];
      int[] a = new int[n]; long[] l = new long[n]; float[] f = new float[n]; double[] d = new double[n];
      String[] o = new String[n]; int[][] deep = new int[n][];
      for (int k = 0; k < n; k++) {
        if (z[k] || b[k] != 0 || c[k] != 0 || h[k] != 0 || a[k] != 0 || l[k] != 0 || f[k] != 0 || d[k] != 0 || o[k] != null || deep[k] != null) return "dirty at " + i;
        z[k] = true; b[k] = (byte) i; c[k] = (char) i; h[k] = (short) i; a[k] = i; l[k] = i; f[k] = i; d[k] = i; o[k] = "s"; deep[k] = a;
      }
      if (i % 10 == 0) kept.add(new Object[] {a, l, o, deep, b.length + c.length + h.length + z.length + f.length + d.length});
      if ((i & 255) == 0) garbage(i);
    }
    for (Object[] row : kept) {
      int[] a = (int[]) row[0];
      for (int k = 0; k < a.length; k++) sum = sum * 31 + a[k] + ((long[]) row[1])[k] + (((int[][]) row[3])[k] == a ? 1 : 0);
      sum += (Integer) row[4] + Arrays.toString((String[]) row[2]).length();
    }
    String thrown = "";
    for (int i = 0; i < 100; i++) {
      try { int[] a = new int[i == 90 ? -1 : 2]; sum += a.length; } catch (NegativeArraySizeException e) { thrown += e.getMessage(); }
      try { String[] o = new String[i > 97 ? -i : 2]; sum += o.length; } catch (NegativeArraySizeException e) { thrown += e.getMessage(); }
    }
    return new int[0].getClass().getName() + new String[0].getClass().getName() + sum + thrown;
  }
  static int chain(Node n) {
    int sum = 0;
    for (; n != null; n = n.next) sum = sum * 31 + n.id + n.data[1] + n.label.length();
    return sum;
  }

  static String deep(int depth, String keep) {
    if (depth == 0) { garbage(depth); return keep; }
    StringBuilder mine = new StringBuilder("d").append(depth);
    String r = deep(depth - 1, keep + ".");
    return r.length() > 40 ? r : mine + r;
  }

  public static void main(String[] args) throws Throwable {
    StringBuilder r = new StringBuilder("R:");
    Node head = null;
    for (int i = 0; i < 300; i++) { head = new Node(i, head); garbage(i); }
    r.append(chain(head)).append('|');

    for (int i = 0; i < 50; i++) { STATICS.add("s" + i); SLOTS[i % 16] = new Node(i, null); garbage(i); }
    Lazy.held = new String("held").concat("!");
    for (int i = 40; i < 50; i++) r.append(STATICS.get(i)).append(',');
    r.append(((Node) SLOTS[3]).label).append(Lazy.VALUE).append(Lazy.held).append('|');

    Map<String, List<Integer>> map = new HashMap<>();
    for (int i = 0; i < 120; i++) map.computeIfAbsent("k" + (i % 9), k -> new ArrayList<>()).add(i);
    TreeMap<String, Integer> sizes = new TreeMap<>();
    map.forEach((k, v) -> { garbage(v.size()); sizes.put(k, v.stream().mapToInt(Integer::intValue).sum()); });
    r.append(sizes).append('|');

    String prefix = "p" + args.length;
    Function<Integer, String> label = n -> { garbage(n); return prefix + ":" + n; };
    Supplier<List<String>> made = () -> IntStream.range(0, 40).boxed().map(label).filter(s -> { garbage(s.length()); return !s.endsWith("3"); }).collect(Collectors.toList());
    List<String> names = made.get();
    names.sort((a, b) -> { garbage(a.length()); return b.length() - a.length(); });
    int digits = 0;
    for (String n : names) digits = digits * 31 + n.length() + n.charAt(n.length() - 1);
    r.append(names.get(0)).append(names.size()).append(digits).append('|');

    List<Node> drain = new ArrayList<>();
    for (int i = 0; i < 60; i++) drain.add(new Node(i, null));
    drain.removeIf(n -> { garbage(n.id); return n.id % 2 == 0; });
    int total = 0;
    for (Iterator<Node> it = drain.iterator(); it.hasNext(); ) { Node n = it.next(); it.remove(); garbage(n.id); total += n.data[1]; }
    r.append(total).append(drain.size()).append('|');

    r.append(deep(30, "x")).append('|');

    try {
      try { throw new IllegalStateException("inner" + 5); }
      catch (IllegalStateException e) { for (int i = 0; i < 50; i++) garbage(i); throw new Boom("outer" + 6, e); }
    } catch (Boom b) {
      for (int i = 0; i < 50; i++) garbage(i);
      r.append(b.getMessage()).append(b.getCause().getMessage()).append('|');
    }
    try { Object o = null; o.hashCode(); } catch (NullPointerException e) { garbage(1); r.append(e.getClass().getSimpleName()).append('|'); }

    Object lock = new Object[] {"lock"};
    synchronized (lock) { for (int i = 0; i < 40; i++) garbage(i); r.append(((Object[]) lock)[0]).append('|'); }

    List<String> fromThread = Collections.synchronizedList(new ArrayList<>());
    List<Thread> threads = new ArrayList<>();
    for (int t = 0; t < 4; t++) {
      String tag = "t" + t;
      Thread th = new Thread(() -> { for (int i = 0; i < 30; i++) garbage(i); fromThread.add(tag); });
      threads.add(th); th.start();
    }
    for (Thread th : threads) th.join();
    Collections.sort(fromThread);
    r.append(fromThread).append('|');

    Object[] boxes = {Integer.valueOf(1000), Long.valueOf(1L << 40), Double.valueOf(1.5), new BitSet(), Optional.of("o" + 1)};
    for (int i = 0; i < 100; i++) garbage(i);
    ((BitSet) boxes[3]).set(5);
    r.append(Arrays.toString(boxes)).append('|');
    r.append(Stream.of("a", "b", "c").reduce("", (a, b) -> { garbage(a.length()); return a + b; })).append('|');
    MethodHandles.Lookup lookup = MethodHandles.lookup();
    MethodType unary = MethodType.methodType(String.class, String.class);
    MethodHandle guard = MethodHandles.guardWithTest(
        lookup.findStatic(Gc.class, "small", MethodType.methodType(boolean.class, String.class)),
        MethodHandles.insertArguments(lookup.findStatic(Gc.class, "left", MethodType.methodType(String.class, String.class, String.class)), 0, "p" + 7),
        lookup.findStatic(Gc.class, "right", unary));
    r.append((String) guard.invokeExact("ab")).append((String) guard.invokeExact("abcd")).append('|');
    for (int i = 0; i < 30; i++) garbage(i);
    r.append(new Constant().name).append('|');
    r.append(cells()).append(cells()).append('|');
    r.append(arrays()).append(arrays()).append('|');
    r.append(chain(head));
    throw new RuntimeException(r.toString());
  }
}
