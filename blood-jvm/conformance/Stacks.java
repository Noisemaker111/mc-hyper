import java.util.*;
import java.util.concurrent.atomic.*;
import java.util.stream.Collectors;

/** `StackWalker` over the JDK's own classes, and the JDK values the VM once replaced with its own objects. */
public class Stacks {
    static final StringBuilder out = new StringBuilder("R:");

    static void note(Object o) { out.append(o).append(' '); }

    static final class Inner {
        static Class<?> caller() {
            return StackWalker.getInstance(StackWalker.Option.RETAIN_CLASS_REFERENCE).getCallerClass();
        }
    }

    static List<String> frames(int limit) {
        return StackWalker.getInstance().walk(s -> s.limit(limit).map(f -> f.getClassName() + "." + f.getMethodName()).collect(Collectors.toList()));
    }

    static long deep(int n) {
        if (n > 0) return deep(n - 1);
        // more frames than one batch holds
        return StackWalker.getInstance().walk(s -> s.filter(f -> f.getMethodName().equals("deep")).count());
    }

    static void walkers() {
        note(Inner.caller().getSimpleName());
        note(frames(2));
        note(deep(100));
        note(StackWalker.getInstance(StackWalker.Option.RETAIN_CLASS_REFERENCE)
            .walk(s -> s.map(f -> f.getDeclaringClass().getSimpleName() + ":" + f.getDescriptor()).findFirst().get()));
    }

    static void values() {
        UUID id = UUID.fromString("550e8400-e29b-41d4-a716-446655440000");
        note(id + "," + id.version() + "," + id.variant() + "," + id.hashCode());
        note(UUID.nameUUIDFromBytes("OfflinePlayer:Notch".getBytes()));
        note(new UUID(1, 2).compareTo(id) + "," + (UUID.randomUUID().version()));
        BitSet bits = new BitSet();
        bits.set(3); bits.set(70);
        BitSet other = BitSet.valueOf(new long[] {0, 1L << 6, 4});
        bits.xor(other);
        note(bits + "," + bits.cardinality() + "," + bits.length() + "," + bits.nextSetBit(4) + "," + bits.hashCode());
        AtomicInteger i = new AtomicInteger(10);
        note(i.addAndGet(5) + "," + i.compareAndSet(15, 99) + "," + i.updateAndGet(x -> x * 2) + "," + i);
        AtomicLong l = new AtomicLong(1L << 40);
        note(l.incrementAndGet() + "," + l.accumulateAndGet(2, Long::sum));
        AtomicReference<String> r = new AtomicReference<>("a");
        note(r.getAndSet("b") + "," + r.getAndUpdate(x -> x + "c") + "," + r.get() + "," + r.compareAndSet("x", "y"));
        AtomicBoolean b = new AtomicBoolean();
        note(b.getAndSet(true) + "," + b.compareAndSet(true, false) + "," + b);
    }

    static void regex() {
        note(Arrays.toString("accessWidener\tv1\tintermediary".split("\\s+")));
        note(Arrays.toString("a1b22c".split("[0-9]+")) + Arrays.toString("a.b.c".split("\\.", 2)) + Arrays.toString("x,y,,".split(",")));
        note("a1b22".replaceAll("[0-9]+", "#") + "a1b22".replaceFirst("([a-z])", "$1$1") + "abc".matches("a.c"));
    }

    public static void main(String[] args) throws Exception {
        walkers();
        values();
        regex();
        long apart = java.time.Instant.now().toEpochMilli() - System.currentTimeMillis();
        note("clocks agree " + (Math.abs(apart) < 5000));
        Thread t = new Thread(() -> note(frames(1)));
        t.start();
        t.join();
        throw new RuntimeException(out.toString());
    }
}
