import java.util.*;
import java.util.regex.*;
import java.util.stream.*;
import java.util.function.*;
import java.security.MessageDigest;

public class Conf {
  enum Color { RED, GREEN, BLUE }
  static class Bad { static int v; static { if(true) throw new UnsupportedOperationException("layout"); } static void touch(){} }
  static class Worse { static int v; static { if(true) throw new IllegalStateException("x"); } }
  static class Base { private String b="name"; int n=1; String name(){ return b; } }
  static class Sub extends Base { private boolean b=true; int n=2; String both(){ return name()+b+n+((Base)this).n; } }
  public static class Made { int n = 7; public Made() {} }
  static class Key {
    final String value;
    Key(String value) { this.value = value; }
    public boolean equals(Object o) { return o instanceof Key k && value.equals(k.value); }
    public int hashCode() { return 19; }
    public String toString() { return value; }
  }
  static class Composite {
    final Key key;
    Composite(Key key) { this.key = key; }
    public boolean equals(Object o) { return o instanceof Composite c && Objects.equals(key, c.key); }
    public int hashCode() { return Objects.hash(key); }
  }
  static String hex(byte[] b){ StringBuilder s=new StringBuilder(); for(byte x:b){ s.append(Character.forDigit((x>>4)&15,16)); s.append(Character.forDigit(x&15,16)); } return s.toString(); }
  static String digest(String alg) throws Exception {
    MessageDigest md=MessageDigest.getInstance(alg);
    byte[] data=new byte[1000]; for(int i=0;i<data.length;i++) data[i]=(byte)(i*31+7);
    md.update(data,0,129); md.update(data,129,871);
    return hex(md.digest()).substring(0,24);
  }
  static class Typed { List<String> names; public List<String> items() { return names; } void put(Map<String, Long> m) {} }
  static class Boom extends RuntimeException { Boom() { super("boom"); } }
  static StackTraceElement[] traced() { try { throwing(); return null; } catch (Boom b) { return b.getStackTrace(); } }
  static void throwing() { throw new Boom(); }
  // Bit counts compiled code runs itself, edges included, at a warm site.
  static long bits() {
    int[] ints = { 0, 1, -1, Integer.MIN_VALUE, Integer.MAX_VALUE, 0x00f0_0000, 12345678 };
    long[] longs = { 0L, 1L, -1L, Long.MIN_VALUE, Long.MAX_VALUE, 1L << 40, 0x0123_4567_89ab_cdefL };
    long t = 0;
    for (int round = 0; round < 200; round++) {
      for (int v : ints) t = t * 31 + Integer.numberOfTrailingZeros(v ^ round) + 7 * Integer.numberOfLeadingZeros(v + round) + 13 * Integer.bitCount(v - round);
      for (long v : longs) t = t * 31 + Long.numberOfTrailingZeros(v ^ round) + 7 * Long.numberOfLeadingZeros(v + round) + 13 * Long.bitCount(v - round);
    }
    return t;
  }
  // Calls the interpreter answers itself, which compiled code calls or runs in place, at warm sites.
  enum Shade { DARK, LIGHT }
  static final class HashKey { final int k; HashKey(int k) { this.k = k; } public int hashCode() { return k * 7; } public boolean equals(Object o) { return o instanceof HashKey other && other.k == k; } }
  static int hashOf(Object o) { return o.hashCode(); }
  static int intOf(Number n) { return n.intValue(); }
  /** Boxes and strings at warm sites: values, hash codes, casts and tests, several box classes through one site. */
  static String boxCalls() {
    StringBuilder b = new StringBuilder();
    Object[] mixed = {Integer.valueOf(-7), Short.valueOf((short) -300), Byte.valueOf((byte) -5), Character.valueOf('\uffee'),
        Boolean.TRUE, Boolean.FALSE, Long.valueOf(-(1L << 40) - 3), Integer.valueOf(1 << 30), "str", Double.valueOf(2.5), Float.valueOf(-0.75f), Double.valueOf(Double.NaN), new Object[0]};
    for (int round = 0; round < 4; round++) {
      long sum = 0;
      for (Object o : mixed) {
        if (!(o instanceof Object[])) sum = sum * 31 + hashOf(o);
        if (o instanceof Integer) sum += ((Integer) o).intValue() + ((Integer) o).hashCode();
        if (o instanceof Number) sum += intOf((Number) o);
        if (o instanceof Comparable) sum += 3;
        if (o instanceof String) sum += ((String) o).length();
        if (o instanceof Short) sum += ((Short) o).shortValue();
        if (o instanceof Byte) sum += ((Byte) o).byteValue();
        if (o instanceof Character) sum += ((Character) o).charValue();
        if (o instanceof Boolean) sum += ((Boolean) o).booleanValue() ? 11 : 13;
        if (o instanceof Long) sum += ((Long) o).longValue() + ((Long) o).hashCode();
        if (o instanceof Double) sum += (long) (((Double) o).doubleValue() * 4) + (long) ((Number) o).floatValue();
      }
      b.append(sum).append(',');
    }
    java.util.HashMap<Integer, String> m = new java.util.HashMap<>();
    for (int i = -200; i < 200; i += 3) m.put(i, "v" + i);
    int hits = 0;
    for (int i = -200; i < 200; i++) if (m.get(i) != null) hits++;
    b.append(hits).append(',').append(m.get(-200)).append(',').append(m.get(199));
    try { Object o = "x"; b.append(((Integer) o).intValue()); } catch (ClassCastException e) { b.append(",cce"); }
    return b.toString();
  }
  static String leafCalls() {
    double[] ds = { 0.5, -0.5, 2.5, -2.5, 0.49999999999999994, -0.49999999999999994, Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY, 1e19, -1e19, 9.223372036854775807E18, -9.223372036854775808E18, 4503599627370497.0, -4503599627370497.0, -0.0, 1.5, -1.5, 123456.75 };
    long rounds = 0; int same = 0, equal = 0, nulls = 0, mixed = 0;
    Object plain = new Object(); Object[] slots = new Object[8]; String[] names = new String[8];
    for (int round = 0; round < 300; round++) {
      for (double d : ds) rounds = rounds * 31 + Math.round(d + round * 0.25);
      if (System.identityHashCode(plain) == plain.hashCode() && Objects.hashCode(plain) == plain.hashCode() && Shade.DARK.hashCode() == System.identityHashCode(Shade.DARK)) same++;
      Object a = round % 3 == 0 ? new HashKey(round % 5) : round % 3 == 1 ? Shade.values()[round % 2] : plain;
      if (Objects.equals(a, new HashKey(round % 5)) || a.equals(plain) || Objects.equals(null, null)) equal++;
      if (new HashKey(round).hashCode() == round * 7 && Objects.hashCode(null) == 0) equal++;
      try { Objects.requireNonNull(round % 50 == 0 ? null : a); } catch (NullPointerException e) { nulls++; }
      mixed = mixed * 31 + Integer.rotateLeft(round * 0x9e3779b1, round) + Byte.toUnsignedInt((byte) round) + Math.floorMod(-round, 7);
      slots[round & 7] = round % 2 == 0 ? a : "s"; names[round & 7] = "lit" + (round & 1);
      if ("abc" == "abc" && slots[round & 7] != null) same++;
    }
    return rounds + "," + same + "," + equal + "," + nulls + "," + mixed + "," + names[3] + slots[2].getClass().getSimpleName();
  }
  public static void main(String[] args) throws Exception {
    StringBuilder r=new StringBuilder("R:");
    r.append(leafCalls()).append('|');
    r.append(boxCalls()).append('|');
    var ref = new java.util.concurrent.atomic.AtomicReference<String>();
    ref.setPlain("a"); ref.setRelease(ref.getPlain() + "b"); ref.setOpaque(ref.getAcquire() + "c");
    r.append(ref.getOpaque()).append(ref.compareAndExchange("x", "y")).append(ref.weakCompareAndSetVolatile(ref.get(), "z")).append(ref.get()).append('|');
    try { new Bad(); r.append("made"); } catch(Throwable t) { r.append(t.getClass().getSimpleName()).append(t.getCause().getClass().getSimpleName()); }
    try { Bad.touch(); r.append("ran"); } catch(Throwable t) { r.append(t.getClass().getSimpleName()); }
    try { r.append(Worse.v); } catch(ExceptionInInitializerError t) { r.append(t.getCause().getMessage()); }
    r.append('|');
    new Throwable("trace").printStackTrace(System.err);
    r.append(Pattern.compile("a+(\\d+)").matcher("xaaa42y").find()).append('|');
    Matcher m=Pattern.compile("(\\w+)=(\\w+)").matcher("k=v;x=y"); while(m.find()) r.append(m.group(2)); r.append('|');
    r.append("a,b,c".split(",").length).append('|');
    r.append("Hello".compareToIgnoreCase("hello")).append('|');
    r.append("héllo".codePoints().sum()).append('|');
    CharSequence cs="abcdef"; r.append(cs.length()).append(cs.charAt(2)).append('|');
    r.append(Color.valueOf("GREEN").ordinal()).append(Color.class.getEnumConstants().length).append('|');
    EnumMap<Color,Integer> em=new EnumMap<>(Color.class); em.put(Color.BLUE,3); r.append(em.get(Color.BLUE)).append(em.size()).append('|');
    r.append(Stream.of(1,2,3).mapMulti((x,sink)->{sink.accept(x);sink.accept(x);}).map(String::valueOf).collect(Collectors.joining())).append('|');
    r.append(Stream.of("ab","cd").flatMap(s->s.chars().mapToObj(c->""+(char)c)).collect(Collectors.joining("-"))).append('|');
    ArrayList<Integer> al=new ArrayList<>(); al.add(5); al.add(6); al.add(5); al.trimToSize(); r.append(al.lastIndexOf(5)).append('|');
    Function<String,Integer> len=String::length; r.append(len.apply("four")).append('|');
    Object boxed=Integer.valueOf(77); r.append(boxed.hashCode()).append('|');
    { int small=Integer.parseInt("100"), big=Integer.parseInt("1000"); r.append((Object)Integer.valueOf(small)==(Object)Integer.valueOf(small)).append((Object)Integer.valueOf(big)==(Object)Integer.valueOf(big)).append((Object)Long.valueOf(small)==(Object)Long.valueOf(small)).append((Object)Boolean.valueOf(small>0)==Boolean.TRUE).append((Object)Character.valueOf((char)small)==(Object)Character.valueOf((char)small)).append(new Integer(small)==Integer.valueOf(small)).append(Integer.valueOf(small).intValue()).append('|'); }
    r.append(((Object[])Class.class.getMethod("getRecordComponents").invoke(Rec.class)).length).append(Class.class.getMethod("isRecord").invoke(Rec.class)).append(String.class.getMethod("length").invoke("four")).append('|');
    { int[] a=new int[9], b=new int[9]; for(int i=0;i<9;i++) a[i]=b[i]=i*77-3; b[8]++; r.append(Arrays.mismatch(a,b)); long[] wa=new long[4], wb=new long[4]; wb[3]=1L<<40; r.append(',').append(Arrays.mismatch(wa,wb)); r.append(new java.math.BigInteger("123456789012345678901234567890").compareTo(new java.math.BigInteger("123456789012345678901234567891"))).append('|'); }
    r.append(digest("SHA-1")).append(',').append(digest("SHA-256")).append(',').append(digest("MD5")).append(',').append(digest("SHA-512")).append(',').append(digest("SHA-384")).append('|');
    r.append(Arrays.equals(new byte[]{1,2,3},new byte[]{1,2,3})).append(Arrays.mismatch(new byte[]{1,2,3},new byte[]{1,9,3})).append('|');
    byte[] u="café".getBytes("UTF-8"); r.append(u.length).append(new String(u,"UTF-8").length()).append('|');
    Boolean bt=true; r.append(bt.toString()).append(String.valueOf(bt)).append(bt.hashCode()).append(bt.booleanValue()).append(bt.compareTo(false)).append(bt.equals(true)).append('|');
    Integer iv=300; r.append(iv.toString()).append(iv.intValue()).append(iv.compareTo(5)).append(iv.equals(300)).append('|');
    Long lv=5L; Double dv=2.5; Character ch='q'; Float fv=1.5f;
    r.append(lv.toString()).append(dv.toString()).append(ch.toString()).append(fv.toString()).append(dv.intValue()).append(lv.hashCode()).append(dv.hashCode()).append('|');
    Comparable<Boolean> cb=bt; r.append(cb.toString()).append(cb.compareTo(false)).append('|');
    r.append(Boolean.toString(false)).append(Integer.toString(42,2)).append(Boolean.parseBoolean("TRUE")).append('|');
    r.append(new Sub().both()).append('|');
    String sec="a\u00a7b\u00e9c"; r.append(sec.length()).append((int)sec.charAt(1)).append(sec.substring(1,3).length()).append(sec.indexOf('b')).append(sec.lastIndexOf('c')).append(sec.indexOf("\u00e9")).append(sec.codePointCount(0,sec.length())).append(sec.codePointAt(3)).append(sec.toCharArray().length).append(sec.substring(3)).append('|');
    r.append(Pattern.compile("(?i)\u00a7[0-9A-FK-OR]").matcher("x\u00a7ay").replaceAll("")).append('|');
    r.append(sec.hashCode()).append(sec.startsWith("b",2)).append(sec.regionMatches(1,"\u00a7b",0,2)).append(sec.toUpperCase().length()).append(sec.replace('b','d')).append('|');
    List<Integer> nums=new ArrayList<>(List.of(1,2,3,4,5,6)); for(Iterator<Integer> it=nums.iterator(); it.hasNext();) if(it.next()%2==0) it.remove();
    for(Integer x:nums) r.append(x); r.append('|');
    List<String> seen=new ArrayList<>(); Consumer<Consumer<String>> each=new ArrayList<>(List.of("p","q"))::forEach; each.accept(seen::add); r.append(seen).append('|');
    System.setProperty("conf.key","v"); r.append(System.getProperties().stringPropertyNames().contains("conf.key")).append('|');
    Map<Composite,Integer> composite = new HashMap<>();
    Key key = new Key("key");
    composite.put(new Composite(key), 42);
    r.append(composite.get(new Composite(new Key("key")))).append(Objects.hashCode(key)).append(Objects.toString(key)).append((Object)key).append('|');
    Object missing = args.length == 0 ? null : args[0];
    try { missing.toString(); } catch (NullPointerException ex) { r.append("caught-null|"); }
    StringBuilder utf16 = new StringBuilder("a\ud83d\ude00z");
    char[] dest = new char[4];
    utf16.getChars(1, 3, dest, 1);
    r.append((int)dest[1]).append(',').append((int)dest[2]).append('|');
    try { utf16.getChars(-1, 3, dest, 0); } catch (StringIndexOutOfBoundsException ex) { r.append("source-range|"); }
    try { utf16.getChars(1, 3, dest, 3); } catch (IndexOutOfBoundsException ex) { r.append(ex.getClass().getSimpleName()).append('|'); }
    ClassLoader isolated = new ClassLoader(null) {};
    r.append(isolated.loadClass("java.lang.String") == String.class).append('|');
    try { isolated.loadClass("Conf"); } catch (ClassNotFoundException ex) { r.append("not-bootstrap|"); }
    r.append(Stream.of(1,2,3,4).reduce(Integer::sum).get()).append(Stream.<Integer>empty().reduce(Integer::max).isPresent()).append(Stream.of(1).isParallel()).append('|');
    r.append(Stream.concat(al.stream(), new HashSet<>(List.of("z")).stream()).map(String::valueOf).collect(Collectors.joining(","))).append('|');
    r.append(Stream.iterate(1,x->x*2).skip(2).limit(4).toList()).append(Arrays.stream(new String[]{"b","a","b"}).distinct().sorted().toList()).append(Optional.of("o").stream().count()).append('|');
    try (Stream<String> closing = List.of("c").stream().onClose(()->r.append("closed"))) { r.append(closing.findFirst().get()); }
    r.append(IntStream.range(0,5).boxed().collect(Collectors.groupingBy(x->x%2))).append('|');
    r.append(Made.class.newInstance().n).append(Conf.class.getProtectionDomain().getCodeSource().getLocation().getPath().endsWith("server.jar")).append(String.class.getProtectionDomain().getCodeSource()).append('|');
    r.append(java.nio.file.Files.deleteIfExists(java.nio.file.Path.of("conf-no-such-file"))).append('|');
    try { Object[] none = new Object[1]; none[0].toString(); } catch (NullPointerException ex) { ex.printStackTrace(System.err); r.append(ex.getClass().getSimpleName()).append(ex.getCause() == null).append(ex.getSuppressed().length).append('|'); }
    try { int[] two = new int[2]; two[5] = 1; } catch (ArrayIndexOutOfBoundsException ex) { StackTraceElement[] st = ex.getStackTrace(); r.append(st != null).append('|'); }
    r.append(Stream.of(new ArrayList<>(List.of("m","n")), new HashSet<>(List.of("o"))).flatMap(Collection::stream).collect(Collectors.joining())).append(Stream.of(Optional.of("q"),Optional.empty()).flatMap(Optional::stream).count()).append('|');
    Thread worker = new Thread(() -> r.append("ran-").append(Thread.currentThread().getName()), "w1"); worker.start(); worker.join(); r.append(worker.isAlive()).append(Thread.currentThread().getName()).append('|');
    java.util.concurrent.CompletableFuture<String> later = new java.util.concurrent.CompletableFuture<>(); new Thread(() -> later.complete("done")).start(); r.append(later.get(5, java.util.concurrent.TimeUnit.SECONDS)).append('|');
    Object plain = new Made(); r.append(plain.toString().startsWith("Conf$Made@")).append(String.valueOf(new Object[]{plain}.length)).append(("" + plain).startsWith("Conf$Made@")).append(plain.equals(plain)).append(plain.getClass().getSimpleName()).append(java.util.function.Function.<Object>identity().andThen(Object::toString).apply(plain).startsWith("Conf$Made@")).append('|');
    r.append(List.of(Boolean.TRUE,Boolean.FALSE).size()).append(Set.of(1,2,3).size()).append(Map.of("a",1,"b",2).size()).append(Arrays.asList(Color.values()).size()).append(Collections.unmodifiableList(new ArrayList<>(List.of(1,2))).size());
    r.append(Arrays.stream(Color.class.getEnumConstants()).filter(x->true).collect(Collectors.toList()).size()).append(EnumSet.allOf(Color.class).size()).append(List.copyOf(EnumSet.allOf(Color.class)).size()).append(new ArrayList<>(List.of(1,2,3)).stream().toList().size()).append(new HashSet<>(List.of(4,5)).stream().collect(Collectors.toSet()).size()).append(Stream.of(1,2).toArray().length).append(new ArrayList<>(Set.of(1,2)).toArray(new Integer[0]).length).append(new HashSet<>(List.of(4,5)).spliterator().estimateSize()).append('|');
    ArrayList<Color> filled = new ArrayList<>(3); Collections.addAll(filled, Color.values()); r.append(filled.size()).append(filled.toArray().length).append('|');
    java.io.PrintStream original = System.err; java.io.ByteArrayOutputStream captured = new java.io.ByteArrayOutputStream(); System.setErr(new java.io.PrintStream(captured)); System.err.print("redirected"); System.setErr(original); r.append(captured).append('|');
    java.nio.file.Path locked = java.nio.file.Files.createTempFile("conf", "lock"); try (var channel = java.nio.channels.FileChannel.open(locked, java.nio.file.StandardOpenOption.WRITE); var lock = channel.lock()) { r.append(lock.isValid()).append('|'); }
    files(r);
    records(r);
    methodRefs(r);
    deep(r);
    modules(r);
    lambdaReceivers(r);
    lambdaTypes(r);
    generics(r);
    loaders(r);
    twins(r);
    r.append(System.in != null).append(new javax.script.SimpleScriptContext().getReader() != null).append(Conf.class.getModule().getClassLoader() == Conf.class.getClassLoader()).append(ClassLoader.getSystemClassLoader().getResource("Conf.class") != null).append('|');
    services(r);
    signers(r);
    var unsafeField = sun.misc.Unsafe.class.getDeclaredField("theUnsafe"); unsafeField.setAccessible(true); var unsafe = (sun.misc.Unsafe) unsafeField.get(null);
    long textValue = unsafe.objectFieldOffset(String.class.getDeclaredField("value")), textCoder = unsafe.objectFieldOffset(String.class.getDeclaredField("coder"));
    for (String text : new String[] {"h\u00e9llo", "a\u20acb"}) r.append(unsafe.getByte(text, textCoder)).append(Arrays.toString((byte[]) unsafe.getObject(text, textValue))).append('|');
    Properties system = System.getProperties(); system.setProperty("conf.key", "set");
    r.append(system.stringPropertyNames().contains("java.home")).append(system.getProperty("conf.key")).append(system.containsKey("line.separator")).append(new TreeMap<>(system).firstKey() != null).append(system instanceof Hashtable).append('|');
    try { String.class.getField("TYPE"); } catch (NoSuchFieldException ex) { r.append("NoSuchField|"); }
    r.append(Integer.class.getField("TYPE").get(null)).append(java.io.ObjectOutputStream.class.getField("STREAM_MAGIC").getName()).append('|');
    for (var e : traced()) r.append(e.getClassName()).append('.').append(e.getMethodName()).append(';');
    var here = Thread.currentThread().getStackTrace(); r.append(here[0].getMethodName()).append(here[1].getMethodName()).append(new IllegalStateException().getStackTrace()[0].getMethodName()).append('|');
    r.append(Typed.class.getMethod("items").getGenericReturnType()).append(Typed.class.getDeclaredMethod("put", Map.class).getGenericParameterTypes()[0]).append(Typed.class.getDeclaredField("names").getGenericType()).append('|');
    zipNames(r);
    r.append(bits()).append('|');
    System.out.println(r);
    throw new RuntimeException(r.toString());
  }

  static class RefNamed { @Override public String toString(){ return "named"; } @Override public int hashCode(){ return 41; } }
  static final class RefSub extends RefNamed {}
  static String apply(Function<Object,String> f, Object o){ return f.apply(o); }

  // Method references to Object methods reach the object's own override.
  static void methodRefs(StringBuilder r) {
    Object o = new RefSub(); ToIntFunction<Object> hash = Object::hashCode;
    r.append(apply(Object::toString, o)).append(apply(Objects::toString, o)).append(apply(String::valueOf, o)).append(apply(String::valueOf, 7)).append(hash.applyAsInt(o)).append('|');
  }

  // The boot layer is the JDK's own, built by ModuleBootstrap.
  static void modules(StringBuilder r) {
    ModuleLayer boot = ModuleLayer.boot();
    Module base = boot.findModule("java.base").get();
    r.append(base.getName()).append(boot.findModule("java.logging").isPresent()).append(boot.findModule("no.such").isPresent())
      .append(boot.configuration().findModule("java.base").isPresent()).append(Object.class.getModule().getName())
      .append(Object.class.getModule() == base).append(base.getLayer() == boot).append(Conf.class.getModule().isNamed()).append('|');
  }

  interface Keyed { String key(); default String keyOr(String s){ String k = key(); return k == null ? s : k; } }
  interface SubKeyed extends Keyed {}

  // Method references whose receiver is itself a lambda.
  static void lambdaReceivers(StringBuilder r) {
    Keyed k = () -> "lam", none = () -> null; SubKeyed sub = () -> "sub";
    Function<Keyed,String> ref = Keyed::key; BiFunction<Keyed,String,String> or = Keyed::keyOr; Supplier<String> bound = k::key;
    r.append(ref.apply(k)).append(Function.<Keyed>identity().andThen(ref).apply(sub)).append(or.apply(none, "nop")).append(bound.get()).append('|');
  }

  interface Filter { boolean test(String a, String b); default Filter not() { return (a, b) -> !test(a, b); } default String test(String a) { return "one-" + a; } }
  interface Named { default String name() { return "named"; } }
  interface Loud extends Named { void shout(StringBuilder r); @Override default String name() { return "loud"; } }
  interface Marker {}
  static boolean use(Filter f) { return f.test("a", "a"); }

  // A lambda's class implements its own interfaces and nothing else, inherits their defaults, and can be the
  // bound receiver of another method reference.
  static void lambdaTypes(StringBuilder r) {
    Filter same = String::equals;
    Filter rebound = same::test;
    Object o = same;
    r.append(use(same)).append(use(rebound)).append(use(same.not())).append(use(same.not()::test)).append(same.test("x"));
    r.append(o instanceof Filter).append(o instanceof Runnable).append(o instanceof Named).append(o instanceof java.io.Serializable).append(o instanceof Object);
    try { ((Runnable) o).run(); } catch (ClassCastException ex) { r.append("cce"); }
    Loud loud = sb -> sb.append("!");
    Object l = loud; Supplier<String> named = loud::name; loud.shout(r); r.append(loud.name()).append(((Named) l).name()).append(named.get()).append(l instanceof Named);
    Object marked = (Runnable & Marker & java.io.Serializable) () -> {};
    r.append(marked instanceof Marker).append(marked instanceof java.io.Serializable).append(marked instanceof Runnable).append('|');
  }

  static class Token<T> {
    final java.lang.reflect.Type type = ((java.lang.reflect.ParameterizedType) getClass().getGenericSuperclass()).getActualTypeArguments()[0];
  }
  static abstract class Bound<K extends Number> extends AbstractList<K> implements Comparable<Bound<K>> {}

  // Generic signatures, parsed by the JDK's own repositories.
  static void generics(StringBuilder r) {
    r.append(new Token<Map<String, List<? extends Number>>>() {}.type.getTypeName()).append(new Token<int[]>() {}.type.getTypeName());
    var parent = (java.lang.reflect.ParameterizedType) Bound.class.getGenericSuperclass();
    r.append(parent.getRawType() == AbstractList.class).append(parent.getActualTypeArguments()[0]).append(Bound.class.getTypeParameters()[0].getBounds()[0] == Number.class)
      .append(Bound.class.getGenericInterfaces()[0].getTypeName()).append(Map.class.getTypeParameters().length).append(Sub.class.getGenericSuperclass() == Base.class)
      .append(Sub.class.getGenericInterfaces().length).append(Object.class.getGenericSuperclass()).append('|');
  }

  static int depth;
  static int down(int n){ return n == 0 ? 0 : 1 + down(n-1); }
  static void forever(){ depth++; forever(); }

  // Recursion as deep as real codecs go, and an overflow Java code can catch and carry on from.
  static void deep(StringBuilder r) {
    r.append(down(3000)); depth = 0;
    try { forever(); } catch (StackOverflowError e) { r.append(e.getClass().getSimpleName()).append(depth > 3000); }
    r.append(down(2000)).append('|');
  }

  // A child-first loader defines its own classes; what they reference resolves through it (JVMS 5.3).
  static final class ChildFirst extends ClassLoader {
    final StringBuilder asked = new StringBuilder();
    ChildFirst() { super(Conf.class.getClassLoader()); }
    @Override protected Class<?> loadClass(String name, boolean resolve) throws ClassNotFoundException {
      if (!name.startsWith("Conf$Plugin")) return super.loadClass(name, resolve);
      asked.append(name).append(',');
      Class<?> loaded = findLoadedClass(name);
      if (loaded != null) return loaded;
      try (var in = Conf.class.getResourceAsStream("/" + name + ".class")) {
        byte[] bytes = in.readAllBytes();
        return defineClass(name, bytes, 0, bytes.length);
      } catch (java.io.IOException ex) { throw new ClassNotFoundException(name, ex); }
    }
  }
  static void loaders(StringBuilder r) throws Exception {
    r.append(new Plugin().capturing());
    ChildFirst loader = new ChildFirst();
    Class<?> type = loader.loadClass("Conf$Plugin");
    @SuppressWarnings("unchecked") Supplier<String> plugin = (Supplier<String>) type.newInstance();
    r.append(plugin.get()).append(type.getClassLoader() == loader).append(Conf.class.getClassLoader() == loader)
      .append(loader.asked.toString().contains("Conf$PluginHelper")).append(type.getName()).append('|');
    // A reflected member's type belongs to the declaring class's loader before that loader has loaded it.
    Class<?> late = type.getDeclaredField("late").getType();
    r.append(late.isInterface()).append(late.getClassLoader() == loader).append('|');
  }

  // One name, two loaders: two classes (JVMS 5.3), and a signature that ties them is a LinkageError (5.3.4).
  public static class Seen { public static String mine = "seen"; public Seen() {} public static String hi() { return "hi"; } }
  // Reflection on another loader's class must not ask this class's loader for the name.
  public static class Looker {
    public static String look(Class<?> c) throws Exception {
      return c.getDeclaredMethod("hi").invoke(null) + "" + c.getDeclaredField("mine").get(null) + c.getDeclaredConstructor().newInstance().getClass().getName() + c.getSuperclass().getSimpleName();
    }
  }
  static final class Sees extends ClassLoader {
    final String own;
    Sees(String own) { super(Conf.class.getClassLoader()); this.own = own; }
    @Override protected Class<?> loadClass(String name, boolean resolve) throws ClassNotFoundException {
      if (name.equals("Conf$Seen") && !own.equals(name)) throw new ClassNotFoundException(name);
      if (!name.equals(own)) return super.loadClass(name, resolve);
      Class<?> loaded = findLoadedClass(name);
      if (loaded != null) return loaded;
      try (var in = Conf.class.getResourceAsStream("/" + name + ".class")) {
        byte[] bytes = in.readAllBytes();
        return defineClass(name, bytes, 0, bytes.length);
      } catch (java.io.IOException ex) { throw new ClassNotFoundException(name, ex); }
    }
  }
  public static class Twin {
    public static int count;
    public static Object self() { return new Twin(); }
    public static boolean isTwin(Object o) { return o instanceof Twin; }
    public static void cast(Object o) { Twin unused = (Twin) o; }
  }
  public static class TieToken {}
  public static class TieCallee { public static String take(TieToken t) { return "taken"; } }
  public static class TieCaller { public static String call() { return TieCallee.take(new TieToken()); } }
  static final class Own extends ClassLoader {
    Own() { super(Conf.class.getClassLoader()); }
    @Override protected Class<?> loadClass(String name, boolean resolve) throws ClassNotFoundException {
      if (!(name.equals("Conf$Twin") || name.equals("Conf$TieToken") || name.equals("Conf$TieCaller"))) return super.loadClass(name, resolve);
      Class<?> loaded = findLoadedClass(name);
      if (loaded != null) return loaded;
      try (var in = Conf.class.getResourceAsStream("/" + name + ".class")) {
        byte[] bytes = in.readAllBytes();
        return defineClass(name, bytes, 0, bytes.length);
      } catch (java.io.IOException ex) { throw new ClassNotFoundException(name, ex); }
    }
  }
  static void twins(StringBuilder r) throws Exception {
    Class<?> a = new Own().loadClass("Conf$Twin"), b = new Own().loadClass("Conf$Twin");
    r.append(a != b).append(a != Twin.class).append(a.getName()).append(b.getName()).append(a.getName().equals(b.getName()));
    a.getField("count").setInt(null, 5);
    r.append(a.getField("count").getInt(null)).append(b.getField("count").getInt(null)).append(Twin.count);
    Object x = a.getMethod("self").invoke(null);
    r.append(x.getClass() == a).append(a.isInstance(x)).append(b.isInstance(x)).append(x instanceof Twin)
      .append(a.getMethod("isTwin", Object.class).invoke(null, x)).append(b.getMethod("isTwin", Object.class).invoke(null, x));
    try { b.getMethod("cast", Object.class).invoke(null, x); r.append("cast"); }
    catch (java.lang.reflect.InvocationTargetException e) { r.append(e.getCause().getClass().getSimpleName()); }
    r.append(new Twin().getClass() == Twin.class).append(new TieToken().getClass() == TieToken.class);
    Class<?> seen = new Sees("Conf$Seen").loadClass("Conf$Seen"), looker = new Sees("Conf$Looker").loadClass("Conf$Looker");
    r.append(looker.getMethod("look", Class.class).invoke(null, seen));
    Class<?> caller = new Own().loadClass("Conf$TieCaller");
    try { r.append(caller.getMethod("call").invoke(null)); }
    catch (java.lang.reflect.InvocationTargetException e) { r.append(e.getCause().getClass().getSimpleName()); }
    r.append(TieCaller.call()).append('|');
  }

  // A loader's setSigners is what getSigners reports.
  static void signers(StringBuilder r) {
    class Signing extends ClassLoader { void sign(Class<?> c) { setSigners(c, new Object[]{"me"}); } Class<?> define() throws Exception {
      try (var in = Conf.class.getResourceAsStream("/Conf$Signed.class")) { byte[] b = in.readAllBytes(); return defineClass("Conf$Signed", b, 0, b.length); } } }
    try { Signing s = new Signing(); Class<?> c = s.define(); r.append(c.getSigners()); s.sign(c); r.append(c.getSigners()[0]).append('|'); }
    catch (Exception e) { r.append(e); }
  }
  static final class Signed {}

  public interface Greeter { String greet(); }
  public static class Hello implements Greeter { public Hello() {} public String greet() { return "hello-" + getClass().getClassLoader().getClass().getSimpleName(); } }

  // A custom loader's ServiceLoader asks that loader for the service file and the provider class; a
  // SecurityManager sees the calling classes.
  static void services(StringBuilder r) throws Exception {
    var file = java.nio.file.Files.createTempFile("conf", "svc"); java.nio.file.Files.writeString(file, "Conf$Hello\n");
    var url = file.toUri().toURL();
    ClassLoader only = new ClassLoader(Conf.class.getClassLoader()) {
      @Override public Enumeration<java.net.URL> getResources(String name) throws java.io.IOException {
        return name.equals("META-INF/services/Conf$Greeter") ? Collections.enumeration(List.of(url)) : super.getResources(name);
      }
      @Override protected Class<?> loadClass(String name, boolean resolve) throws ClassNotFoundException {
        if (name.equals("Conf$Hello")) r.append("asked-");
        return super.loadClass(name, resolve);
      }
    };
    ModuleLayer boot = ModuleLayer.boot();
    r.append(ServiceLoader.load(boot, java.nio.file.spi.FileSystemProvider.class).stream().anyMatch(p -> p.type().getSimpleName().equals("ZipFileSystemProvider")));
    r.append(ServiceLoader.load(boot, java.util.spi.ToolProvider.class).findFirst().isPresent());
    for (Greeter g : ServiceLoader.load(Greeter.class, only)) r.append(g.greet());
    r.append(ServiceLoader.load(Greeter.class, only).stream().count()).append(Class.forName("Conf$Hello", false, only) == Hello.class);
    new Object() { void run() { new SecurityManager() { void look() { Class<?>[] c = getClassContext(); r.append(c[0].getSuperclass().getSimpleName()).append(c[c.length - 1].getSimpleName()); } }.look(); } }.run();
    r.append('|');
  }

  public static class PluginBase { public String base() { return "base-"; } }
  public static class PluginHelper { static int count = 41; public PluginHelper() {} public String name() { return "helper" + (++count) + getClass().getClassLoader().getClass().getSimpleName(); } }
  public static class PluginLate {}
  public static class Plugin extends PluginBase implements Supplier<String> {
    PluginLate late;
    public Plugin() {}
    public String get() { return base() + new PluginHelper().name() + capturing(); }
    // A lambda over `this` is built through a method handle, which adds no loading constraint of its own.
    boolean capturing() { return java.util.stream.Stream.of(1).anyMatch(i -> getClass() != null); }
  }

  record Rec(String name, int n, boolean flag, long big, double d, Object any) {}
  static final class Id { final String path; Id(String p){path=p;}
    @Override public boolean equals(Object o){ return o instanceof Id i && path.equals(i.path); }
    @Override public int hashCode(){ return path.hashCode(); }
    @Override public String toString(){ return "id:"+path; } }

  // Record methods, and collections that compare by the element's own equals and hashCode.
  static void records(StringBuilder r) {
    Rec a = new Rec("x", -3, true, 1L << 40, -0.0, new Id("q"));
    Rec b = new Rec("x", -3, true, 1L << 40, -0.0, new Id("q"));
    Rec c = new Rec("x", -3, true, 1L << 40, 0.0, null);
    r.append(a).append(c).append(a.equals(b)).append(a.equals(c)).append(a.equals(null)).append(a.hashCode()).append(c.hashCode()).append('|');
    var keyed = new HashMap<Rec,Integer>(); keyed.put(a, 7); r.append(keyed.get(b));
    r.append(Arrays.asList(new Id("a")).contains(new Id("a"))).append(Set.of(new Id("a")).contains(new Id("a"))).append(List.of(new Id("a")).indexOf(new Id("a"))).append(Map.of(new Id("a"), 2).get(new Id("a"))).append(Map.copyOf(Map.of(new Id("b"), 3)).get(new Id("b")));
    var keys = java.util.concurrent.ConcurrentHashMap.<Id>newKeySet(); keys.add(new Id("k")); r.append(keys.contains(new Id("k"))).append('|');
  }

  // The same calls on a real disk: java.io, java.nio.file, channels, zip and directory streams.
  static void files(StringBuilder r) throws Exception {
    java.io.StringWriter sw = new java.io.StringWriter(); sw.write("a\u00e9"); sw.write("\ud83d\ude00"); r.append(sw.toString()).append(new StringBuffer("x\u00fc").toString()).append('|');
    java.net.URL self = Conf.class.getResource("Conf.class");
    try (var in = self.openStream()) { r.append(self.getProtocol()).append(in.read()).append(Conf.class.getResource("/no/such")).append(String.valueOf("abcd".toCharArray(), 1, 2)).append(new StringBuilder("a\ud83d\ude00").substring(1)).append('|'); }
    java.nio.file.Path dir = java.nio.file.Files.createTempDirectory("conf");
    java.io.File f = new java.io.File(dir.toFile(), "a.txt");
    try (var out = new java.io.FileOutputStream(f)) { out.write("hello".getBytes("UTF-8")); out.write('!'); }
    try (var out = new java.io.FileOutputStream(f, true)) { out.write(" more".getBytes("UTF-8")); }
    r.append(f.length()).append(f.exists()).append(f.isFile()).append(f.canRead()).append(f.lastModified() > 1_600_000_000_000L).append('|');
    try (var in = new java.io.FileInputStream(f)) { r.append((char) in.read()).append(in.available()).append(in.skip(2)).append(new String(in.readAllBytes(), "UTF-8")).append(in.read()).append('|'); }
    try (var raf = new java.io.RandomAccessFile(f, "rw")) { raf.seek(6); raf.write("MORE".getBytes("UTF-8")); raf.setLength(9); raf.seek(0); byte[] all = new byte[(int) raf.length()]; raf.readFully(all); r.append(new String(all, "UTF-8")).append(raf.getFilePointer()).append('|'); }
    var p = dir.resolve("sub/deeper"); java.nio.file.Files.createDirectories(p);
    var q = p.resolve("b.bin"); java.nio.file.Files.write(q, new byte[] {1, 2, 3, 4, 5});
    r.append(java.nio.file.Files.size(q)).append(java.nio.file.Files.isDirectory(p)).append(java.nio.file.Files.readAllBytes(q)[4]).append('|');
    var moved = dir.resolve("c.bin"); java.nio.file.Files.move(q, moved); java.nio.file.Files.copy(moved, q);
    r.append(java.nio.file.Files.exists(q)).append(java.nio.file.Files.mismatch(q, moved)).append('|');
    try (var ch = java.nio.channels.FileChannel.open(moved, java.nio.file.StandardOpenOption.READ, java.nio.file.StandardOpenOption.WRITE)) {
      var buf = java.nio.ByteBuffer.allocate(3); ch.position(1); ch.read(buf); r.append(buf.get(0)).append(buf.get(2)).append(ch.position()).append(ch.size());
      var map = ch.map(java.nio.channels.FileChannel.MapMode.READ_WRITE, 0, 5); map.put(0, (byte) 9); map.force(); ch.truncate(2); r.append(ch.size());
    }
    r.append(java.nio.file.Files.readAllBytes(moved)[0]).append('|');
    try (var names = java.nio.file.Files.list(dir)) { r.append(names.map(x -> x.getFileName().toString()).sorted().collect(Collectors.joining(","))).append('|'); }
    var lines = dir.resolve("l.txt"); java.nio.file.Files.writeString(lines, "x\ny\n"); r.append(java.nio.file.Files.readAllLines(lines)).append('|');
    var zip = dir.resolve("z.zip");
    try (var z = new java.util.zip.ZipOutputStream(java.nio.file.Files.newOutputStream(zip))) { z.putNextEntry(new java.util.zip.ZipEntry("in/side.txt")); z.write("zipped".getBytes("UTF-8")); }
    try (var z = new java.util.zip.ZipFile(zip.toFile())) { r.append(new String(z.getInputStream(z.getEntry("in/side.txt")).readAllBytes(), "UTF-8")).append(z.size()).append('|'); }
    try { java.nio.file.Files.readAllBytes(dir.resolve("none")); } catch (java.nio.file.NoSuchFileException ex) { r.append("NoSuchFile|"); }
    try { new java.io.FileInputStream(dir.toFile()); } catch (java.io.FileNotFoundException ex) { r.append(ex.getMessage().endsWith("(Is a directory)")).append('|'); }
    r.append(new java.io.File(dir.toFile(), "sub").delete()).append(java.nio.file.Files.deleteIfExists(lines)).append(new java.io.File(dir.toFile(), "sub").list().length).append('|');
    try (var walk = java.nio.file.Files.walk(dir)) { walk.sorted(Comparator.reverseOrder()).forEach(x -> x.toFile().delete()); }
    r.append(java.nio.file.Files.exists(dir)).append('|');
  }
  // The `jdk.zipfs` name loops and `BigInteger.implMulAdd`, which the VM runs as intrinsics.
  static void zipNames(StringBuilder r) throws Exception {
    var jar = java.nio.file.Files.createTempFile("conf", ".zip");
    try (var out = new java.util.zip.ZipOutputStream(java.nio.file.Files.newOutputStream(jar))) {
      for (String name : new String[] {"a/b.txt", "d/", "i/.j", "k/..l", "m/\u00e9/n", "o./p"}) {
        out.putNextEntry(new java.util.zip.ZipEntry(name));
        out.closeEntry();
      }
    }
    try (var fs = java.nio.file.FileSystems.newFileSystem(jar)) {
      java.nio.file.Files.walk(fs.getPath("/")).map(String::valueOf).sorted().forEach(p -> r.append(p).append(','));
      r.append(java.nio.file.Files.exists(fs.getPath("/a/b.txt"))).append(java.nio.file.Files.exists(fs.getPath("/m/\u00e9/n")));
    }
    java.nio.file.Files.delete(jar);
    var big = new java.math.BigInteger("123456789012345678901234567890123456789012345678901234567890").pow(9);
    r.append(big.multiply(big).mod(java.math.BigInteger.valueOf(1000000007))).append(big.modPow(java.math.BigInteger.valueOf(65537), big.add(java.math.BigInteger.ONE)).bitLength());
  }
}
