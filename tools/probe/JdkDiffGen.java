import java.io.*;
import java.lang.reflect.*;
import java.nio.file.*;
import java.util.*;

/**
 * Writes JdkDiff.java: one call of each `owner name desc` line of the list, on a sample receiver with sample
 * arguments, each printing its answer. tools/jdk-diff.ts runs it on HotSpot and on blood-jvm and compares.
 */
public class JdkDiffGen {
    static final Map<Class<?>, List<String>> POOL = new LinkedHashMap<>();

    static void pool(Class<?> type, String... expressions) { POOL.put(type, List.of(expressions)); }

    static {
        pool(boolean.class, "true", "false");
        pool(byte.class, "(byte) 1", "(byte) -2");
        pool(char.class, "'b'", "'\\u00e9'");
        pool(short.class, "(short) 2");
        pool(int.class, "1", "0", "-7");
        pool(long.class, "1L", "-7L");
        pool(float.class, "1.5f", "-0.0f");
        pool(double.class, "1.5", "-0.0");
        pool(String.class, "\"abc\"", "\"\"", "\"a.b/c d\\u00e9\"");
        pool(CharSequence.class, "\"b\"");
        pool(char[].class, "new char[] {'a', 'b'}");
        pool(byte[].class, "new byte[] {1, 2, 3, 4, 5, 6, 7, 8}");
        pool(int[].class, "new int[] {3, 1, 2}");
        pool(long[].class, "new long[] {3, 1, 2}");
        pool(double[].class, "new double[] {3, 1, 2}");
        pool(Object[].class, "new Object[] {\"b\", \"a\"}");
        pool(String[].class, "new String[] {\"b\", \"a\"}");
        pool(Object.class, "\"a\"", "Integer.valueOf(7)");
        pool(Integer.class, "Integer.valueOf(7)");
        pool(Long.class, "Long.valueOf(7)");
        pool(Float.class, "Float.valueOf(1.5f)");
        pool(Double.class, "Double.valueOf(1.5)");
        pool(Boolean.class, "Boolean.TRUE");
        pool(Character.class, "Character.valueOf('c')");
        pool(Byte.class, "Byte.valueOf((byte) 1)");
        pool(Short.class, "Short.valueOf((short) 2)");
        pool(Number.class, "Integer.valueOf(7)", "Double.valueOf(1.5)");
        pool(StringBuilder.class, "new StringBuilder(\"abc\")");
        pool(ArrayList.class, "new ArrayList<>(java.util.List.of(\"b\", \"a\"))", "new ArrayList<>()");
        pool(LinkedList.class, "new LinkedList<>(java.util.List.of(\"b\", \"a\"))");
        pool(List.class, "new ArrayList<>(java.util.List.of(\"b\", \"a\"))", "java.util.List.of(\"a\")");
        pool(LinkedHashSet.class, "new LinkedHashSet<>(java.util.List.of(\"b\", \"a\"))");
        pool(HashSet.class, "new HashSet<>(java.util.List.of(\"b\", \"a\"))");
        pool(TreeSet.class, "new TreeSet<>(java.util.List.of(\"b\", \"a\"))");
        pool(Set.class, "new HashSet<>(java.util.List.of(\"b\", \"a\"))", "java.util.Set.of()");
        pool(Collection.class, "new ArrayList<>(java.util.List.of(\"a\", \"c\"))");
        pool(Iterable.class, "java.util.List.of(\"a\", \"c\")");
        pool(Iterator.class, "java.util.List.of(\"a\", \"c\").iterator()");
        pool(ListIterator.class, "new ArrayList<>(java.util.List.of(\"a\", \"c\")).listIterator()");
        pool(HashMap.class, "new HashMap<>(java.util.Map.of(\"a\", 1, \"b\", 2))");
        pool(LinkedHashMap.class, "linked()");
        pool(TreeMap.class, "new TreeMap<>(java.util.Map.of(\"a\", 1, \"b\", 2))");
        pool(Map.class, "new HashMap<>(java.util.Map.of(\"a\", 1, \"b\", 2))", "new HashMap<>()");
        pool(java.util.concurrent.ConcurrentHashMap.class, "new java.util.concurrent.ConcurrentHashMap<>(java.util.Map.of(\"a\", 1))");
        pool(Map.Entry.class, "linked().entrySet().iterator().next()");
        pool(Optional.class, "java.util.Optional.of(\"o\")", "java.util.Optional.empty()");
        pool(java.util.stream.Stream.class, "java.util.stream.Stream.of(\"b\", \"a\", \"b\")");
        pool(java.util.stream.IntStream.class, "java.util.stream.IntStream.range(0, 4)");
        pool(UUID.class, "new java.util.UUID(1L, 2L)");
        pool(BitSet.class, "java.util.BitSet.valueOf(new long[] {5})");
        pool(java.nio.ByteBuffer.class, "java.nio.ByteBuffer.wrap(new byte[] {1, 2, 3, 4, 5, 6, 7, 8, 9})", "java.nio.ByteBuffer.allocateDirect(16)");
        pool(java.nio.file.Path.class, "java.nio.file.Path.of(\"d/e.txt\")", "java.nio.file.Path.of(\"/x/y\")");
        pool(java.util.concurrent.atomic.AtomicInteger.class, "new java.util.concurrent.atomic.AtomicInteger(3)");
        pool(java.util.concurrent.atomic.AtomicLong.class, "new java.util.concurrent.atomic.AtomicLong(3)");
        pool(java.util.concurrent.atomic.AtomicReference.class, "new java.util.concurrent.atomic.AtomicReference<>(\"r\")");
        pool(Thread.class, "Thread.currentThread()");
        pool(Throwable.class, "new IllegalStateException(\"m\", new RuntimeException(\"c\"))");
        pool(Class.class, "String.class", "Runnable.class", "Nest.class", "Nest.Item.class", "Nest.Color.class",
            "Nest.Pair.class", "int.class", "String[].class", "new Object() {}.getClass()", "Nest.Shape.class", "Nest.Tag.class");
        pool(Method.class, "method(\"text\")", "method(\"many\")");
        pool(Field.class, "field(\"NAMES\")", "field(\"count\")");
        pool(Constructor.class, "Nest.Pair.class.getConstructors()[0]");
        pool(Module.class, "Nest.class.getModule()", "Object.class.getModule()");
        pool(ClassLoader.class, "Nest.class.getClassLoader()");
        pool(Function(), "x -> x");
        pool(java.util.function.BiFunction.class, "(x, y) -> x");
        pool(java.util.function.Predicate.class, "x -> true");
        pool(java.util.function.Consumer.class, "x -> {}");
        pool(java.util.function.BiConsumer.class, "(x, y) -> {}");
        pool(java.util.function.Supplier.class, "() -> \"s\"");
        pool(java.util.function.UnaryOperator.class, "x -> x");
        pool(java.util.function.BinaryOperator.class, "(x, y) -> x");
        pool(java.util.function.IntFunction.class, "x -> new Object[x]");
        pool(java.util.function.ToIntFunction.class, "x -> 1");
        pool(Comparator.class, "java.util.Comparator.<String>reverseOrder()");
        pool(java.util.stream.Collector.class, "java.util.stream.Collectors.toList()");
        pool(Runnable.class, "() -> {}");
        pool(StringBuffer.class, "new StringBuffer(\"abc\")");
        pool(WeakHashMap.class, "new WeakHashMap<>(java.util.Map.of(\"a\", 1))");
        pool(IdentityHashMap.class, "new IdentityHashMap<>(java.util.Map.of(\"a\", 1))");
        pool(EnumMap.class, "new EnumMap<>(java.util.Map.of(Nest.Color.GREEN, 1, Nest.Color.RED, 2))");
        pool(Hashtable.class, "new Hashtable<>(java.util.Map.of(\"a\", 1))");
        pool(Properties.class, "new Properties()");
        pool(Enum.class, "Nest.Color.GREEN");
        pool(Exception.class, "new Exception(\"m\")");
        pool(RuntimeException.class, "new RuntimeException(\"m\")");
        pool(java.io.IOException.class, "new java.io.IOException(\"m\")");
        pool(java.lang.reflect.InvocationTargetException.class, "new java.lang.reflect.InvocationTargetException(new RuntimeException(\"c\"))");
        pool(java.util.concurrent.atomic.AtomicReferenceArray.class, "new java.util.concurrent.atomic.AtomicReferenceArray<>(new Object[] {\"a\", \"b\"})");
        pool(java.nio.charset.Charset.class, "java.nio.charset.StandardCharsets.UTF_8");
        pool(java.nio.file.OpenOption[].class, "new java.nio.file.OpenOption[0]");
        pool(java.nio.file.CopyOption[].class, "new java.nio.file.CopyOption[0]");
        pool(java.nio.file.LinkOption[].class, "new java.nio.file.LinkOption[0]");
        pool(java.nio.file.attribute.FileAttribute[].class, "new java.nio.file.attribute.FileAttribute<?>[0]");
        pool(java.io.InputStream.class, "new java.io.ByteArrayInputStream(new byte[] {1, 2, 3})");
        pool(java.io.OutputStream.class, "new java.io.ByteArrayOutputStream()");
        pool(IllegalArgumentException.class, "new IllegalArgumentException(\"m\")");
        pool(IllegalStateException.class, "new IllegalStateException(\"m\")");
        pool(AssertionError.class, "new AssertionError(\"m\")");
        pool(ClassNotFoundException.class, "new ClassNotFoundException(\"m\")");
        pool(NullPointerException.class, "new NullPointerException(\"m\")");
        pool(Error.class, "new Error(\"m\")");
        pool(UnsupportedOperationException.class, "new UnsupportedOperationException(\"m\")");
        pool(NoSuchMethodException.class, "new NoSuchMethodException(\"m\")");
        pool(NoSuchFieldException.class, "new NoSuchFieldException(\"m\")");
        pool(IllegalAccessException.class, "new IllegalAccessException(\"m\")");
        pool(ClassCastException.class, "new ClassCastException(\"m\")");
        pool(NumberFormatException.class, "new NumberFormatException(\"m\")");
        pool(IndexOutOfBoundsException.class, "new IndexOutOfBoundsException(\"m\")");
        pool(ArithmeticException.class, "new ArithmeticException(\"m\")");
        pool(ArrayIndexOutOfBoundsException.class, "new ArrayIndexOutOfBoundsException(\"m\")");
        pool(java.util.NoSuchElementException.class, "new java.util.NoSuchElementException(\"m\")");
        pool(java.io.FileNotFoundException.class, "new java.io.FileNotFoundException(\"m\")");
        pool(java.nio.file.NoSuchFileException.class, "new java.nio.file.NoSuchFileException(\"m\")");
        pool(boolean[].class, "new boolean[] {true, false}");
        pool(short[].class, "new short[] {2, 1}");
        pool(float[].class, "new float[] {2, 1}");
        pool(Class[].class, "new Class<?>[] {String.class}");
        pool(Parameter.class, "method(\"many\").getParameters()[0]");
        pool(java.lang.reflect.RecordComponent.class, "Nest.Pair.class.getRecordComponents()[0]");
        pool(java.lang.reflect.AnnotatedType.class, "method(\"text\").getAnnotatedReturnType()");
        pool(java.lang.reflect.TypeVariable.class, "method(\"text\").getTypeParameters()[0]");
        pool(Package.class, "String.class.getPackage()");
        pool(java.util.Locale.class, "java.util.Locale.ROOT");
        pool(java.nio.ByteOrder.class, "java.nio.ByteOrder.BIG_ENDIAN");
        pool(java.nio.CharBuffer.class, "java.nio.CharBuffer.wrap(\"abc\")");
        pool(java.util.StringJoiner.class, "new java.util.StringJoiner(\",\")");
        pool(java.util.AbstractMap.SimpleEntry.class, "new java.util.AbstractMap.SimpleEntry<>(\"a\", 1)");
        pool(java.util.concurrent.ConcurrentSkipListMap.class, "new java.util.concurrent.ConcurrentSkipListMap<>(java.util.Map.of(\"b\", 2, \"a\", 1))");
        pool(java.util.concurrent.atomic.AtomicIntegerArray.class, "new java.util.concurrent.atomic.AtomicIntegerArray(new int[] {1, 2})");
        pool(java.util.concurrent.atomic.AtomicLongArray.class, "new java.util.concurrent.atomic.AtomicLongArray(new long[] {1, 2})");
        pool(java.util.jar.Attributes.class, "new java.util.jar.Attributes()");
        pool(java.util.logging.LogRecord.class, "new java.util.logging.LogRecord(java.util.logging.Level.INFO, \"m\")");
    }

    static Class<?> Function() { return java.util.function.Function.class; }

    /** Calls that block, end the process, or answer differently on every run. */
    static final Set<String> SKIP = Set.of("exit", "halt", "wait", "notify", "notifyAll", "sleep", "park", "join", "lock",
        "await", "acquire", "nanoTime", "currentTimeMillis", "random", "randomUUID", "identityHashCode", "nextInt",
        "freeMemory", "totalMemory", "maxMemory", "getStackTrace", "printStackTrace", "take", "put0", "stop", "interrupt",
        "availableProcessors", "gc", "load", "loadLibrary", "getenv", "getProperties", "getAllStackTraces");

    static Class<?> parse(String desc, int[] at) throws ClassNotFoundException {
        char c = desc.charAt(at[0]++);
        switch (c) {
            case 'Z': return boolean.class; case 'B': return byte.class; case 'C': return char.class;
            case 'S': return short.class; case 'I': return int.class; case 'J': return long.class;
            case 'F': return float.class; case 'D': return double.class; case 'V': return void.class;
            case '[': return parse(desc, at).arrayType();
            default:
                int end = desc.indexOf(';', at[0]);
                String name = desc.substring(at[0], end).replace('/', '.');
                at[0] = end + 1;
                return Class.forName(name, false, null);
        }
    }

    /** Sample types that would let more methods be generated, printed with `JDKDIFF_LACKS=1`. */
    static final Map<String, Integer> LACKING = new HashMap<>();

    static void lacks(Class<?> type) { lacks(type.getTypeName()); }

    static void lacks(String why) { LACKING.merge(why, 1, Integer::sum); }

    static List<String> samples(Class<?> type) {
        List<String> found = POOL.get(type);
        if (found != null) return found;
        if (type.isPrimitive() || type == Object.class) return null;
        for (var e : POOL.entrySet())
            if (!e.getKey().isPrimitive() && e.getKey() != Object.class && type.isAssignableFrom(e.getKey())) return e.getValue();
        return null;
    }

    static String cast(Class<?> type, String expression) {
        return "((" + type.getCanonicalName() + ") " + expression + ")";
    }

    public static void main(String[] args) throws Exception {
        List<String> calls = new ArrayList<>();
        List<String> names = new ArrayList<>();
        int skipped = 0;
        for (String line : Files.readAllLines(Path.of(args[0]))) {
            String[] part = line.split(" ");
            try {
                Class<?> owner = Class.forName(part[0].replace('/', '.'), false, null);
                String name = part[1], desc = part[2];
                // HotSpot orders the immutable sets and maps differently on every run.
                if (name.matches("of|copyOf|ofEntries") && (owner == Set.class || owner == Map.class)) { skipped++; continue; }
                if (SKIP.contains(name) || !Modifier.isPublic(owner.getModifiers()) || owner.getPackageName().startsWith("jdk.internal")
                        || owner.getPackageName().startsWith("sun.")) { lacks("(skipped by name, or not public API)"); skipped++; continue; }
                int[] at = {1};
                List<Class<?>> params = new ArrayList<>();
                while (desc.charAt(at[0]) != ')') params.add(parse(desc, at));
                at[0]++;
                Class<?> returns = parse(desc, at);
                Class<?>[] types = params.toArray(Class<?>[]::new);
                Executable target = null;
                if (name.equals("<init>")) {
                    target = owner.getConstructor(types);
                    if (Modifier.isAbstract(owner.getModifiers())) { skipped++; continue; }
                } else {
                    for (Method m : owner.getMethods())
                        if (m.getName().equals(name) && Arrays.equals(m.getParameterTypes(), types) && m.getReturnType() == returns) target = m;
                    if (target == null) { lacks("(no public method of that signature)"); skipped++; continue; }
                }
                boolean needsReceiver = target instanceof Method m && !Modifier.isStatic(m.getModifiers());
                List<String> receivers = needsReceiver ? samples(owner) : List.of("");
                if (receivers == null) { lacks(owner); skipped++; continue; }
                List<List<String>> choices = new ArrayList<>();
                for (Class<?> p : params) choices.add(samples(p));
                if (choices.contains(null)) { for (int i = 0; i < types.length; i++) if (choices.get(i) == null) lacks(types[i]); skipped++; continue; }
                int variants = receivers.size();
                for (var c : choices) variants = Math.max(variants, c.size());
                for (int v = 0; v < variants; v++) {
                    StringJoiner list = new StringJoiner(", ", "(", ")");
                    for (int i = 0; i < params.size(); i++)
                        list.add(cast(params.get(i), choices.get(i).get(v % choices.get(i).size())));
                    String body;
                    String receiver = needsReceiver ? receivers.get(v % receivers.size()) : "";
                    if (name.equals("<init>")) body = "return show(new " + owner.getCanonicalName() + list + ");";
                    else {
                        String declare = needsReceiver ? owner.getCanonicalName() + " r = " + cast(owner, receiver) + "; " : "";
                        String call = (needsReceiver ? "r" : owner.getCanonicalName()) + "." + name + list;
                        body = declare + (returns == void.class ? call + "; return " + (needsReceiver ? "show(r);" : "\"ran\";")
                            : needsReceiver ? "Object res = " + call + "; return show(res) + (changes(res) ? \" | \" + show(r) : \"\");"
                            : "return show(" + call + ");");
                    }
                    calls.add(body);
                    names.add(line + " #" + v);
                }
            } catch (ReflectiveOperationException | LinkageError e) { lacks("(" + e.getClass().getSimpleName() + ")"); skipped++; }
        }
        // Written cases: `owner name ;; statements`.
        for (String line : Files.readAllLines(Path.of(args[3]))) {
            if (line.isBlank() || line.startsWith("#")) continue;
            String[] part = line.split(" ;; ", 2);
            calls.add(part[1]);
            names.add(part[0] + " #case");
        }
        write(args[1], calls);
        Files.write(Path.of(args[2]), names);
        if (System.getenv("JDKDIFF_LACKS") != null)
            LACKING.entrySet().stream().sorted((a, b) -> b.getValue() - a.getValue()).limit(70).forEach(e -> System.out.println(e.getValue() + " " + e.getKey()));
        System.out.println(calls.size() + " calls, " + skipped + " methods not generated");
    }

    static void write(String path, List<String> calls) throws IOException {
        try (PrintWriter out = new PrintWriter(path)) {
            out.println("import java.lang.invoke.*;\nimport java.lang.reflect.*;\nimport java.util.*;\n@SuppressWarnings({\"all\"})\npublic class JdkDiff {");
            out.println("""
                public static class Nest {
                    public interface Item { String B = "b"; }
                    public enum Color { RED, GREEN }
                    public record Pair(int a, String b) {}
                    public sealed interface Shape permits Box {}
                    public static final class Box implements Shape {}
                    public @interface Tag { int value() default 3; }
                    public static final List<String> NAMES = List.of("n");
                    public int count = 2;
                    @Deprecated public static <T> T text(T in) throws java.io.IOException { return in; }
                    public synchronized String many(int a, String... rest) { return a + " " + rest.length; }
                }
                public static class H {
                    public int n = 5; public long l; public volatile int v; public volatile Object vo; public boolean z; public Object o = "o";
                    public static int s = 9; private String secret = "s";
                    public H() {}
                }
                static sun.misc.Unsafe U() throws Exception { var f = sun.misc.Unsafe.class.getDeclaredField("theUnsafe"); f.setAccessible(true); return (sun.misc.Unsafe) f.get(null); }
                public interface Greet { String greet(String a); default String twice(String a) { return a + a; } }
                public static abstract class Base<T> {}
                public static class Typed<K extends Number> extends Base<List<String>> implements Comparable<Typed<K>> {
                    public int compareTo(Typed<K> o) { return 0; }
                    public <V> Map<K, V> all(Map<? extends V, int[]> in) { return null; }
                }
                @Nest.Tag(7) public static class Marked {}
                static Method method(String name) { for (Method m : Nest.class.getDeclaredMethods()) if (m.getName().equals(name)) return m; return null; }
                static Field field(String name) { try { return Nest.class.getDeclaredField(name); } catch (Exception e) { return null; } }
                static LinkedHashMap<String, Integer> linked() { var m = new LinkedHashMap<String, Integer>(); m.put("b", 2); m.put("a", 1); return m; }
                static boolean changes(Object x) { return x == null || x instanceof Boolean; }
                static String show(Object o) {
                    if (o == null) return "null";
                    // HotSpot lists members in no promised order.
                    if (o instanceof Member[] m) return Arrays.stream(m).map(String::valueOf).sorted().toList().toString();
                    if (o instanceof Object[] a) return Arrays.deepToString(a);
                    if (o instanceof int[] a) return Arrays.toString(a);
                    if (o instanceof byte[] a) return Arrays.toString(a);
                    if (o instanceof char[] a) return Arrays.toString(a);
                    if (o instanceof long[] a) return Arrays.toString(a);
                    if (o instanceof double[] a) return Arrays.toString(a);
                    if (o instanceof java.util.stream.Stream s) return "stream " + s.toList();
                    if (o instanceof java.util.stream.IntStream s) return "stream " + Arrays.toString(s.toArray());
                    if (o instanceof Iterator i) { var l = new ArrayList<>(); while (i.hasNext()) l.add(i.next()); return "iterator " + l; }
                    return String.valueOf(o);
                }
                """);
            for (int i = 0; i < calls.size(); i++)
                out.println("static String c" + i + "() throws Throwable { " + calls.get(i) + " }");
            // A table of 1000-case switches keeps each method under the class file's size limit.
            for (int block = 0; block * 500 < calls.size(); block++) {
                out.println("static String b" + block + "(int i) throws Throwable { switch (i) {");
                for (int i = block * 500; i < Math.min(calls.size(), block * 500 + 500); i++) out.println("case " + i + ": return c" + i + "();");
                out.println("default: return null; } }");
            }
            out.println("static String call(int i) throws Throwable { switch (i / 500) {");
            for (int block = 0; block * 500 < calls.size(); block++) out.println("case " + block + ": return b" + block + "(i);");
            out.println("default: return null; } }");
            out.println("""
                public static void main(String[] args) throws Exception {
                    int from = Integer.parseInt(java.nio.file.Files.readString(java.nio.file.Path.of("from.txt")).trim());
                    for (int i = from; i < COUNT; i++) {
                        System.out.println("@" + i);
                        String said;
                        try { said = call(i); } catch (Throwable t) { said = "throws " + t.getClass().getName(); }
                        System.out.println("=" + i + " " + said.replace("\\n", "\\\\n").replaceAll("@[0-9a-f]{3,}", "@").replaceAll("Lambda/?[0-9a-fx]+", "Lambda"));
                    }
                    System.out.println("@end");
                }
                }
                """.replace("COUNT", Integer.toString(calls.size())));
        }
    }
}
