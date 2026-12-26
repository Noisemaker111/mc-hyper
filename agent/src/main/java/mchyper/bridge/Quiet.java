// A stream over nothing. patch/StreamPatch sends `list.stream()` here where the whole pipeline is built and finished on the spot; an empty list then
// gets the answer the JDK would work out, without the JDK's five or six objects.
package mchyper.bridge;

import java.util.*;
import java.util.function.*;
import java.util.stream.*;

public final class Quiet {
    private Quiet() {}

    public static final String ID = "empty-streams";
    /** What a pipeline may be made of to come here: anything else keeps the JDK's stream. */
    public static final Set<String> STEPS = new HashSet<String>(Arrays.asList("filter", "map", "flatMap", "distinct", "sorted", "peek")),
        ENDS = new HashSet<String>(Arrays.asList("toList", "anyMatch", "allMatch", "noneMatch", "findFirst", "findAny", "count", "forEach", "collect"));

    private static final Class<?> LIST = Collections.unmodifiableList(new ArrayList<Object>()).getClass(), NONE = Collections.emptyList().getClass(), OF = of("java.util.ImmutableCollections$ListN");
    /** What {@code toList()} gives for an empty stream; Java 16 has the call. */
    private static final List<?> EMPTY_LIST = list();

    private static Class<?> of(String n) { try { return Class.forName(n); } catch (ClassNotFoundException old) { return Quiet.class; } }

    private static List<?> list() {
        try { return (List<?>) Stream.class.getMethod("toList").invoke(Stream.empty()); } catch (Exception old) { return null; }
    }

    /** {@code c.stream()}. Only the JDK's own lists are looked at: a mod's could do anything when asked. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    public static Stream stream(Collection c) {
        Class<?> k = c.getClass();
        return (k == ArrayList.class || k == OF || k == NONE || k == LIST) && c.isEmpty() ? NOTHING : c.stream();
    }

    @SuppressWarnings("rawtypes")
    private static final Stream NOTHING = new Nothing();

    @SuppressWarnings({"unchecked", "rawtypes"})
    private static final class Nothing implements Stream {
        private static UnsupportedOperationException no() { return new UnsupportedOperationException("not a step patch/StreamPatch lets through"); }

        @Override public Stream filter(Predicate p) { Objects.requireNonNull(p); return this; }
        @Override public Stream map(Function f) { Objects.requireNonNull(f); return this; }
        @Override public Stream flatMap(Function f) { Objects.requireNonNull(f); return this; }
        @Override public Stream peek(Consumer c) { Objects.requireNonNull(c); return this; }
        @Override public Stream distinct() { return this; }
        @Override public Stream sorted() { return this; }
        @Override public Stream sorted(Comparator c) { return this; }

        public List toList() { return EMPTY_LIST; }
        @Override public boolean anyMatch(Predicate p) { Objects.requireNonNull(p); return false; }
        @Override public boolean allMatch(Predicate p) { Objects.requireNonNull(p); return true; }
        @Override public boolean noneMatch(Predicate p) { Objects.requireNonNull(p); return true; }
        @Override public Optional findFirst() { return Optional.empty(); }
        @Override public Optional findAny() { return Optional.empty(); }
        @Override public long count() { return 0; }
        @Override public void forEach(Consumer c) { Objects.requireNonNull(c); }
        @Override public Object collect(Collector c) {
            Object got = c.supplier().get();
            return c.characteristics().contains(Collector.Characteristics.IDENTITY_FINISH) ? got : c.finisher().apply(got);
        }

        @Override public Object collect(Supplier s, BiConsumer a, BiConsumer b) { throw no(); }
        @Override public IntStream mapToInt(ToIntFunction f) { throw no(); }
        @Override public LongStream mapToLong(ToLongFunction f) { throw no(); }
        @Override public DoubleStream mapToDouble(ToDoubleFunction f) { throw no(); }
        @Override public IntStream flatMapToInt(Function f) { throw no(); }
        @Override public LongStream flatMapToLong(Function f) { throw no(); }
        @Override public DoubleStream flatMapToDouble(Function f) { throw no(); }
        @Override public Stream limit(long n) { throw no(); }
        @Override public Stream skip(long n) { throw no(); }
        @Override public void forEachOrdered(Consumer c) { throw no(); }
        @Override public Object[] toArray() { throw no(); }
        @Override public Object[] toArray(IntFunction f) { throw no(); }
        @Override public Object reduce(Object o, BinaryOperator f) { throw no(); }
        @Override public Optional reduce(BinaryOperator f) { throw no(); }
        @Override public Object reduce(Object o, BiFunction f, BinaryOperator g) { throw no(); }
        @Override public Optional min(Comparator c) { throw no(); }
        @Override public Optional max(Comparator c) { throw no(); }
        @Override public Iterator iterator() { throw no(); }
        @Override public Spliterator spliterator() { throw no(); }
        @Override public boolean isParallel() { throw no(); }
        @Override public Stream sequential() { throw no(); }
        @Override public Stream parallel() { throw no(); }
        @Override public Stream unordered() { throw no(); }
        @Override public Stream onClose(Runnable r) { throw no(); }
        @Override public void close() { throw no(); }
    }
}
