import java.io.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.*;
import java.util.concurrent.locks.*;
import java.util.stream.*;

/** Threads that block in the middle of their stacks and resume there: monitors, parks, waits, sleeps, joins. */
public class Threads {
    static int counter;
    static synchronized void bumpSlowly() {
        int seen = counter;
        try { Thread.sleep(1); } catch (InterruptedException e) { throw new AssertionError(e); }
        counter = seen + 1;
    }
    static final class Slow {
        static final int VALUE;
        static { try { Thread.sleep(20); } catch (InterruptedException e) { throw new AssertionError(e); } VALUE = 42; }
    }
    static final class Box {
        private final ArrayDeque<Integer> items = new ArrayDeque<>();
        synchronized void put(int v) throws InterruptedException { while (items.size() == 2) wait(); items.add(v); notifyAll(); }
        synchronized int take() throws InterruptedException { while (items.isEmpty()) wait(); notifyAll(); return items.remove(); }
    }
    static long deep(int n, BlockingQueue<Integer> q) throws InterruptedException {
        String kept = "level " + n;
        if (n == 0) return q.take();
        return deep(n - 1, q) * 3 + kept.length();
    }

    static final class Spin {
        volatile boolean done;
        boolean isDone() { return done; }
        static String run() {
            Spin field = new Spin();
            new Thread(() -> field.done = true).start();
            while (!field.done) {}
            Spin call = new Spin();
            new Thread(() -> call.done = true).start();
            while (!call.isDone()) {}
            Spin local = new Spin();
            new Thread(() -> local.done = true).start();
            long turns = 0;
            while (!local.done) { for (int k = 0; k < 1000; k++) turns += k & 1; }
            return turns >= 0 ? "spun" : "";
        }
    }

    public static void main(String[] args) throws Exception {
        StringBuilder out = new StringBuilder("R:");
        // a thread that only spins still lets the thread it waits for run
        out.append(Spin.run()).append(' ');
        // a monitor held across a sleep excludes the other threads
        Thread[] bumpers = new Thread[4];
        for (int i = 0; i < bumpers.length; i++) { bumpers[i] = new Thread(() -> { for (int j = 0; j < 5; j++) bumpSlowly(); }); bumpers[i].start(); }
        for (Thread t : bumpers) t.join();
        out.append(counter).append(' ');
        // wait/notify producer and consumer
        Box box = new Box();
        Thread producer = new Thread(() -> { try { for (int i = 1; i <= 50; i++) box.put(i); box.put(-1); } catch (InterruptedException e) { throw new AssertionError(e); } });
        producer.start();
        long sum = 0;
        for (int v = box.take(); v >= 0; v = box.take()) sum = sum * 3 + v;
        out.append(sum).append(' ');
        // blocking deep in a stack, woken from another thread
        LinkedBlockingQueue<Integer> q = new LinkedBlockingQueue<>();
        long[] got = new long[3];
        Thread[] divers = new Thread[3];
        for (int i = 0; i < 3; i++) { int k = i; divers[i] = new Thread(() -> { try { got[k] = deep(20 + k, q); } catch (InterruptedException e) { throw new AssertionError(e); } }); divers[i].start(); }
        Thread.sleep(5);
        for (int i = 0; i < 3; i++) q.put(7);
        for (Thread t : divers) t.join();
        out.append(got[0]).append(',').append(got[1]).append(',').append(got[2]).append(' ');
        // executor, futures, class initialization raced by pool threads
        ExecutorService pool = Executors.newFixedThreadPool(3);
        List<Future<Integer>> futures = new ArrayList<>();
        for (int i = 0; i < 12; i++) { int k = i; futures.add(pool.submit(() -> Slow.VALUE * 100 + k)); }
        long f = 0;
        for (Future<Integer> fut : futures) f = f * 31 + fut.get();
        out.append(f).append(' ');
        out.append(CompletableFuture.supplyAsync(() -> 6, pool).thenApplyAsync(x -> x * 7, pool).get()).append(' ');
        pool.shutdown();
        out.append(pool.awaitTermination(5, TimeUnit.SECONDS)).append(' ');
        // common pool
        out.append(IntStream.range(0, 500).parallel().mapToLong(i -> i * (long) i).sum()).append(' ');
        // lock, condition, interrupt, timed waits
        ReentrantLock lock = new ReentrantLock();
        Condition never = lock.newCondition();
        String[] seen = new String[2];
        Thread sleeper = new Thread(() -> { try { Thread.sleep(60_000); seen[0] = "slept"; } catch (InterruptedException e) { seen[0] = "interrupted:" + Thread.currentThread().isInterrupted(); } });
        Thread waiter = new Thread(() -> { lock.lock(); try { never.await(); } catch (InterruptedException e) { seen[1] = "woken:" + lock.isHeldByCurrentThread(); } finally { lock.unlock(); } });
        sleeper.start(); waiter.start();
        Thread.sleep(10);
        sleeper.interrupt(); waiter.interrupt();
        sleeper.join(); waiter.join();
        out.append(seen[0]).append(' ').append(seen[1]).append(' ');
        lock.lock();
        out.append(never.await(5, TimeUnit.MILLISECONDS)).append(' ');
        lock.unlock();
        // an uncaught exception ends only its thread; a parked daemon does not hold the VM
        Thread bad = new Thread(() -> { throw new IllegalStateException("thread only"); });
        bad.start(); bad.join();
        Thread daemon = new Thread(LockSupport::park);
        daemon.setDaemon(true); daemon.start();
        out.append(bad.isAlive()).append(' ').append(daemon.isAlive()).append(' ');
        // the group counts and lists the threads that are alive
        Thread[] live = new Thread[64];
        List<Thread> listed = Arrays.asList(live).subList(0, Thread.currentThread().getThreadGroup().enumerate(live));
        out.append(listed.contains(Thread.currentThread())).append(listed.contains(daemon)).append(listed.contains(bad)).append(' ');
        // a console thread waits for standard input while the others run (run.sh types a line after a while)
        BufferedReader console = new BufferedReader(new InputStreamReader(System.in));
        String[] typed = new String[1];
        Thread reader = new Thread(() -> { try { typed[0] = console.readLine(); } catch (IOException e) { throw new UncheckedIOException(e); } });
        reader.setDaemon(true); reader.start();
        for (int i = 0; i < 2000 && reader.isAlive(); i++) Thread.sleep(10);
        out.append(typed[0]);
        throw new RuntimeException(out.toString());
    }
}
