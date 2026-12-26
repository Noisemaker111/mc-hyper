// The recorded session's deterministic core. It is compiled into java.base (--patch-module) for plain Java and for the drop-in alike.
// One thread does all the game's work: the server thread. Background work queues here and runs when that thread would otherwise wait.
// The clock is counted, not read: a fixed slice per background task, and the rest of the tick when nothing is left to do.
package java.util;

import java.io.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicLong;
import java.util.function.*;

public final class SessionCore {
    /** A tick, and the part of it one background task takes: a tick with much queued work ends on time, as it does in play. */
    private static final long TICK = 50_000_000L, TASK = 50_000L, EPOCH = 1_750_000_000_000L;
    private static final ConcurrentLinkedQueue<Runnable> QUEUE = new ConcurrentLinkedQueue<>();
    private static volatile Thread main;
    private static volatile long clock = 1_000_000_000_000L;
    private static boolean endOfTick, still;
    private static int depth;
    private static final AtomicLong mainSeeds = new AtomicLong(), otherSeeds = new AtomicLong(1L << 40), uuids = new AtomicLong();

    // ---- randomness -------------------------------------------------------------------------------------------------------------
    /** Seeds of unseeded generators. Before the session every one is the same number, so start-up order cannot matter. */
    public static long seed() {
        Thread m = main;
        if (m == null) return 0x5DEECE66DL;
        long n = (Thread.currentThread() == m ? mainSeeds : otherSeeds).incrementAndGet();
        if (TRACE > 0 && Thread.currentThread() == m && link != null && tick < TRACE) line("seed " + n);
        n = (n ^ (n >>> 30)) * 0xbf58476d1ce4e5b9L;
        n = (n ^ (n >>> 27)) * 0x94d049bb133111ebL;
        return n ^ (n >>> 31);
    }

    private static final jdk.internal.misc.Unsafe U = jdk.internal.misc.Unsafe.getUnsafe();
    private static final long LOCAL = U.objectFieldOffset(Thread.class, "threadLocalRandomSeed");
    private static long locals;

    /** ThreadLocalRandom.current() for the game and its mods. Libraries draw from the same generator as buffers and locks happen to need it, so each asking starts from a seed of the session's own. */
    public static ThreadLocalRandom local() {
        ThreadLocalRandom r = ThreadLocalRandom.current();
        if (main != null && Thread.currentThread() == main) U.putLong(main, LOCAL, ++locals * 0x9e3779b97f4a7c15L ^ 0x1234_5678_9ABCL);
        return r;
    }

    /** ObserverLib saves every 30 seconds of real time, so at whatever tick the machine has got to; it saves everything as the server stops too, and only that is left. */
    public static void never(Timer timer, TimerTask task, long delay, long period) {}

    /** A random UUID during the session, or null for the JDK's own. */
    public static UUID uuid() {
        if (main == null) return null;
        long n = uuids.incrementAndGet();
        return new UUID(0x5e55_1000_0000_4000L, 0x8000_0000_0000_0000L | n);
    }

    // ---- the order of a class's methods -------------------------------------------------------------------------------------------
    /** Only on the large pack: the recordings of the small one were made before it. Set by the agent, once Java itself is up. */
    public static boolean byName;

    public static java.lang.reflect.Method[] ordered(java.lang.reflect.Method[] all) {
        if (byName && all.length > 1) Arrays.sort(all, ByName.IT);
        return all;
    }

    private static final class ByName implements Comparator<java.lang.reflect.Method> {
        static final ByName IT = new ByName();
        @Override public int compare(java.lang.reflect.Method a, java.lang.reflect.Method b) {
            int c = a.getName().compareTo(b.getName());
            return c != 0 ? c : (Arrays.toString(a.getParameterTypes()) + a.getReturnType()).compareTo(Arrays.toString(b.getParameterTypes()) + b.getReturnType());
        }
    }

    // ---- clock ------------------------------------------------------------------------------------------------------------------
    public static boolean on() { return main != null; }
    public static long nanos() { return clock; }
    public static long millis() { return clock / 1_000_000L; }
    public static long wallNanos() { return main == null ? System.nanoTime() : clock; }
    public static long wallMillis() { return main == null ? System.currentTimeMillis() : epoch(); }
    public static long epoch() { return EPOCH + clock / 1_000_000L; }

    // ---- background work ----------------------------------------------------------------------------------------------------------
    /** Before the session: the game's own pool. In it: the queue the server thread empties. */
    public static ExecutorService wrap(ExecutorService real) { return new Pool(real); }

    /** NeoForge's mod loader: one thread, so never a mod inside another's loading. */
    public static Executor wrapAsync(Executor real) { return new Common(real); }

    /** In the session, what a thread of its own sends on (a download that failed, say) comes at a random moment: it stays off the game's queue. */
    private static boolean foreign() { return link != null && Thread.currentThread() != main; }

    private static final class Common implements Executor {
        final Executor real;
        Common(Executor real) { this.real = real; }
        @Override public void execute(Runnable r) { if (main == null || foreign()) real.execute(r); else { outside(r); QUEUE.add(new Loading(Objects.requireNonNull(r))); } }
    }

    private static boolean loading;

    private record Loading(Runnable of) implements Runnable {
        @Override public void run() { loading = true; try { of.run(); } finally { loading = false; } }
    }

    /** The next queued work; while a mod loads and waits for something, the next that is not another mod's loading. */
    private static Runnable next() {
        if (!loading) return QUEUE.poll();
        for (Iterator<Runnable> i = QUEUE.iterator(); i.hasNext(); ) { Runnable r = i.next(); if (!(r instanceof Loading)) { i.remove(); return r; } }
        return null;
    }

    private static final class Pool extends AbstractExecutorService {
        final ExecutorService real;
        Pool(ExecutorService real) { this.real = real; }
        @Override public void execute(Runnable r) { if (main == null || foreign()) real.execute(r); else { outside(r); QUEUE.add(Objects.requireNonNull(r)); } }
        @Override public void shutdown() { drain(); real.shutdown(); }
        @Override public List<Runnable> shutdownNow() { drain(); return real.shutdownNow(); }
        @Override public boolean isShutdown() { return real.isShutdown(); }
        @Override public boolean isTerminated() { return real.isTerminated(); }
        @Override public boolean awaitTermination(long t, TimeUnit u) throws InterruptedException { drain(); return real.awaitTermination(t, u); }
    }

    private static void drain() { for (Runnable r; (r = QUEUE.poll()) != null; ) run(r); }

    private static void run(Runnable r) {
        depth++;
        if (TRACE > 0) task(r);
        try { r.run(); } catch (Throwable t) { note("background task failed: " + t); t.printStackTrace(); } finally { depth--; }
    }

    /**
     * LockSupport's parks ask first: the server thread runs queued work, or ends the tick, instead of sleeping. Only the game's own
     * idle wait spends the clock, and a contended lock is a real wait: neither side's locks may move the session.
     */
    public static boolean parked(Object blocker) {
        if (main == null || Thread.currentThread() != main || still) return false;
        boolean idle = blocker instanceof String && endOfTick && depth == 0;
        if (!idle && !(blocker instanceof String) && !awaits(blocker)) return false;
        Runnable r = next();
        long left = TICK - clock % TICK;
        if (r != null) {
            run(r);
            if (idle) clock += Math.min(left, TASK);
            return true;
        }
        if (!idle) return false;
        clock += left;
        return true;
    }

    private static final Set<String> WAITS = new HashSet<>();

    /** Waiting for a result, not for a lock. */
    private static boolean awaits(Object blocker) {
        // A fork-join task computes on a pool of its mod's own (FastSuite's recipe searches) and needs nothing from the queue: how much of the queue ran meanwhile would be up to the machine.
        if (blocker == null && java.util.concurrent.locks.LockSupport.getBlocker(main) instanceof ForkJoinTask<?> t) blocker = t;
        String c = blocker == null ? "nothing" : blocker.getClass().getName();
        boolean result = !(blocker instanceof ForkJoinTask && !(blocker instanceof ForkJoinPool.ManagedBlocker)) && !c.contains("ReentrantLock") && !c.contains("ReentrantReadWriteLock") && !c.contains("StampedLock");
        if (WAITS.add(c)) note("the server thread waits on " + c + (result ? " (runs queued work)" : " (a real wait)"));
        return result;
    }

    public static void waiting(boolean on) { endOfTick = on; }

    // ---- time per family: CPU time of the thread that does the work, a nested family's time taken out of its parent --------------------
    private static volatile LongSupplier cpu;
    private static String[] names = new String[0];
    private static final Map<Thread, Meter> METERS = new ConcurrentHashMap<>();
    private static final ThreadLocal<Meter> METER = new ThreadLocal<>();

    private static final class Meter {
        final int[] stack = new int[256];
        int top;
        long last;
        final long[] nanos = new long[names.length], calls = new long[names.length];
    }

    public static void meters(String[] ids, LongSupplier threadCpu) { names = ids; cpu = threadCpu; SessionHash.up = true; }

    /** Entries into the drop-in's native library during the session, counted by the harness's own wrappers. */
    private static final ConcurrentHashMap<String, java.util.concurrent.atomic.LongAdder> ENTERED = new ConcurrentHashMap<>();
    public static void entered(String method) { if (timing) ENTERED.computeIfAbsent(method, k -> new java.util.concurrent.atomic.LongAdder()).increment(); }

    private static Supplier<String> missing;

    /** Hooks that found no method: checked when the session ends, so a renamed method cannot pass as a family without work. */
    public static void missing(Supplier<String> names) { missing = names; }

    public static void enter(int f) {
        if (!timing) return;
        Meter m = METER.get();
        if (m == null) { METER.set(m = new Meter()); METERS.put(Thread.currentThread(), m); }
        long now = cpu.getAsLong();
        if (m.top > 0) m.nanos[m.stack[m.top - 1]] += now - m.last;
        m.stack[m.top++] = f;
        m.calls[f]++;
        m.last = now;
    }

    public static void exit(int f) {
        if (!timing) return;
        Meter m = METER.get();
        if (m == null || m.top == 0) return;
        long now = cpu.getAsLong();
        m.nanos[m.stack[m.top - 1]] += now - m.last;
        while (m.top > 0 && m.stack[--m.top] != f) { }
        m.last = now;
    }

    // ---- lockstep with the driver ---------------------------------------------------------------------------------------------------
    private static volatile boolean timing;
    private static final AtomicLong framesOut = new AtomicLong(), framesIn = new AtomicLong();
    private static Socket link;
    private static BufferedReader in;
    private static OutputStream out;
    private static long tick, startCpu, startWall, released;
    private static final Map<Thread, Long> OTHERS = new HashMap<>();
    private static LongUnaryOperator cpuOf;
    private static LongSupplier processCpu;
    private static long startProcess;

    public static void cpuOf(LongUnaryOperator thread, LongSupplier process) { cpuOf = thread; processCpu = process; }
    public static void sent() { if (main != null) framesOut.incrementAndGet(); }
    public static void received() { if (main != null) framesIn.incrementAndGet(); }

    /** The game's own main method starts: mods load and data packs are read on this one thread, as the session is later. */
    public static void load() {
        try { alone(); } catch (ReflectiveOperationException e) { throw new IllegalStateException("session: cannot start", e); }
    }

    private static void alone() throws ReflectiveOperationException {
        java.lang.reflect.Field f = Thread.class.getDeclaredField("threadLocalRandomSeed");
        ThreadLocalRandom.current();
        jdk.internal.misc.Unsafe u = jdk.internal.misc.Unsafe.getUnsafe();
        u.putLong(Thread.currentThread(), u.objectFieldOffset(f), 0x1234_5678_9ABCL);
        Class<?> h = Class.forName("java.lang.Math$RandomNumberGeneratorHolder");
        java.lang.reflect.Field g = h.getDeclaredField("randomNumberGenerator");
        g.setAccessible(true);
        ((Random) g.get(null)).setSeed(77L);
        main = Thread.currentThread();
    }

    /** The server thread takes over. */
    public static void begin() {
        try {
            link = new Socket("127.0.0.1", Integer.getInteger("session.port"));
            link.setTcpNoDelay(true);
            in = new BufferedReader(new InputStreamReader(link.getInputStream(), StandardCharsets.US_ASCII));
            out = link.getOutputStream();
            // ThreadLocalRandom adds its thread's number at every draw, and how many threads came before this one is up to the launch.
            U.putLong(Thread.currentThread(), U.objectFieldOffset(Thread.class, "tid"), 1L << 20);
            alone();
        } catch (Exception e) { throw new IllegalStateException("session: cannot start", e); }
        note("began on " + main.getName());
    }

    private static void say(String s) throws IOException { out.write((s + "\n").getBytes(StandardCharsets.US_ASCII)); out.flush(); }
    private static void note(String s) { if (out == null) { System.err.println("session: " + s); return; } try { synchronized (SessionCore.class) { say("N " + s.replace('\n', ' ')); } } catch (IOException e) { System.err.println("session: " + s); } }

    /** Before every tick: everything written so far reaches the driver, and everything it answers is decoded, before the tick runs. */
    public static void boundary(Object server) {
        SessionCore.server = server;
        if (tick == 0) locals = 0; // loading mods asks for it a different number of times from launch to launch
        still = true;
        try {
            long spent = timing ? cpu.getAsLong() - released : 0;
            settle(server);
            say("T " + tick + " " + framesOut.get() + " " + spent + " " + QUEUE.size());
            String line = in.readLine();
            // "W <count>": one player's packets are decoded before the next player's are sent, so theirs reach the game in that order.
            for (; line != null && line.startsWith("W "); line = in.readLine()) {
                begun();
                decoded(Long.parseLong(line.substring(2)));
                settle(server);
                say("W");
            }
            if (line == null) throw new IOException("the driver went away");
            String[] p = line.split(" ");
            if (p[0].equals("S")) {
                note("stop asked at tick " + tick);
                server.getClass().getMethod("halt", boolean.class).invoke(server, false);
            } else {
                long want = Long.parseLong(p[1]);
                if (want > 0) begun();
                decoded(want);
                settle(server);
                if (p.length > 2) while (open(server)) java.util.concurrent.locks.LockSupport.parkNanos(20_000L); // the player just left
            }
            tick++;
            if (TRACE > 0) for (PrintWriter w : new PrintWriter[]{draws, tasks}) if (w != null) w.flush();
            if (timing) released = cpu.getAsLong();
        } catch (Exception e) {
            e.printStackTrace();
            Runtime.getRuntime().halt(97);
        } finally { still = false; }
    }

    private static void begun() {
        if (timing) return;
        startCpu = cpu.getAsLong(); startWall = System.nanoTime(); startProcess = processCpu.getAsLong(); others(OTHERS); timing = true;
    }

    private static void decoded(long want) throws IOException {
        for (long t0 = System.nanoTime(); framesIn.get() < want; ) {
            if (System.nanoTime() - t0 > 60_000_000_000L) throw new IOException("got " + framesIn.get() + " of " + want + " packets");
            java.util.concurrent.locks.LockSupport.parkNanos(20_000L);
        }
    }

    private static Object server;

    /**
     * A chunk packet holds the chunk's live height maps, and the game goes on changing them while the network thread writes the
     * packet: what the client gets depends on who is faster. Here the packet is written before the server thread goes on.
     */
    public static void sentChunk() {
        if (server == null) return;
        still = true;
        try { settle(server); } catch (Exception e) { throw new IllegalStateException(e); } finally { still = false; }
    }

    private static Object[] connections(Object server) throws Exception {
        Object listener = server.getClass().getMethod("getConnection").invoke(server);
        return ((List<?>) listener.getClass().getMethod("getConnections").invoke(listener)).toArray();
    }

    private static boolean open(Object server) throws Exception {
        for (Object c : connections(server)) if ((boolean) c.getClass().getMethod("isConnected").invoke(c)) return true;
        return false;
    }

    /** Waits until each connection's own thread has finished what it was given. */
    private static void settle(Object server) throws Exception {
        for (Object c : connections(server)) {
            Object channel = c.getClass().getMethod("channel").invoke(c);
            if (channel == null) continue;
            {
                Object loop = Class.forName("io.netty.channel.Channel", false, channel.getClass().getClassLoader()).getMethod("eventLoop").invoke(channel);
                for (int i = 0; i < 2; i++) ((ExecutorService) loop).submit(() -> { }).get();
            }
        }
    }

    private static void others(Map<Thread, Long> into) {
        for (Thread t : Thread.getAllStackTraces().keySet())
            if (t != main && t.getName().toLowerCase(Locale.ROOT).contains("netty")) into.put(t, cpuOf.applyAsLong(t.threadId()));
    }

    // ---- where two plain runs part (session.ts part) ------------------------------------------------------------------------------
    private static final int TRACE = Integer.getInteger("session.trace", 0);
    private static PrintWriter draws;

    private static void line(String s) {
        try { if (draws == null) draws = new PrintWriter(new BufferedWriter(new FileWriter("draws.log"), 1 << 20)); } catch (IOException e) { throw new UncheckedIOException(e); }
        draws.println(tick + " " + s + StackWalker.getInstance().walk(f -> f.map(x -> x.getClassName() + "." + x.getMethodName()).filter(x -> !x.startsWith("java.util.Session") && !x.contains("RandomSource")).limit(7).reduce("", (a, b) -> a + " < " + b)));
    }

    private static PrintWriter outs, tasks;

    /** What a thread of its own gives the game to do, in outside.log: the usual reason why two runs part. */
    static synchronized void outside(Runnable r) {
        if (TRACE == 0 || Thread.currentThread() == main) return;
        try { if (outs == null) outs = new PrintWriter(new FileWriter("outside.log"), true); } catch (IOException e) { throw new UncheckedIOException(e); }
        outs.println(tick + " " + Thread.currentThread().getName() + " | " + r.getClass().getName() + StackWalker.getInstance().walk(f -> f.map(x -> x.getClassName() + "." + x.getMethodName()).filter(x -> !x.startsWith("java.")).limit(6).reduce("", (x, y) -> x + " < " + y)));
    }
    public static void told(Object r) { if (main != null) outside((Runnable) r); }

    /** Every piece of background work, in the order it ran, in tasks.log. */
    private static void task(Runnable r) {
        try { if (tasks == null) tasks = new PrintWriter(new BufferedWriter(new FileWriter("tasks.log"), 1 << 16)); } catch (IOException e) { throw new UncheckedIOException(e); }
        String n = r.getClass().getName();
        int lambda = n.indexOf("Lambda");
        tasks.println(tick + " " + (endOfTick ? "idle " : "busy ") + depth + " " + clock / 1000 + " " + (lambda >= 0 ? n.substring(0, lambda) : n.startsWith("java.") ? n : n + " " + r.toString().replaceAll("@[0-9a-f]+", "")));
    }

    /** What the running game draws. Making land, a background task, draws millions of times from seeds of its own and repeats. */
    public static void drawn(Object generator) {
        if (tick > 0 && tick < TRACE && depth == 0 && Thread.currentThread() == main) line("draw " + SessionHash.of(generator));
    }

    /** The world is saved and closed. */
    public static void end() {
        if (main == null) return;
        drain();
        if (!missing.get().isEmpty()) throw new IllegalStateException("session: no such methods: " + missing.get());
        try {
            long cpuNs = cpu.getAsLong() - startCpu, wall = System.nanoTime() - startWall, process = processCpu.getAsLong() - startProcess, net = 0;
            timing = false;
            Map<Thread, Long> now = new HashMap<>();
            others(now);
            for (Map.Entry<Thread, Long> e : now.entrySet()) net += e.getValue() - OTHERS.getOrDefault(e.getKey(), 0L);
            for (int i = 0; i < names.length; i++) {
                long ns = 0, calls = 0;
                for (Meter m : METERS.values()) { ns += m.nanos[i]; calls += m.calls[i]; }
                say("F " + names[i] + " " + calls + " " + ns);
            }
            for (Map.Entry<String, java.util.concurrent.atomic.LongAdder> e : new TreeMap<>(ENTERED).entrySet()) say("B " + e.getKey() + " " + e.getValue().sum());
            say("E " + cpuNs + " " + net + " " + wall + " " + process);
            in.readLine();
        } catch (IOException e) { throw new UncheckedIOException(e); }
    }
}
