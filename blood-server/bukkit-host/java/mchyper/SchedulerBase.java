package mchyper;

import java.util.ArrayList;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.bukkit.plugin.Plugin;
import org.bukkit.scheduler.BukkitScheduler;
import org.bukkit.scheduler.BukkitTask;

/** Bukkit's tick scheduler: due tasks run on the server tick, async ones on a pool beside it. */
public abstract class SchedulerBase implements BukkitScheduler {
    private static final class Task implements BukkitTask {
        final int id;
        final Plugin owner;
        final Runnable body;
        final boolean async;
        final long period;
        long due;
        boolean cancelled;
        boolean running;

        Task(int id, Plugin owner, Runnable body, boolean async, long due, long period) {
            this.id = id;
            this.owner = owner;
            this.body = body;
            this.async = async;
            this.due = due;
            this.period = period;
        }

        public int getTaskId() { return id; }
        public Plugin getOwner() { return owner; }
        public boolean isSync() { return !async; }
        public boolean isCancelled() { return cancelled; }
        public void cancel() { cancelled = true; }
    }

    private final ArrayList<Task> tasks = new ArrayList<>();
    private int workers;
    private final ExecutorService async = Executors.newCachedThreadPool(run -> {
        Thread thread = new Thread(run, "Craft Scheduler Thread - " + workers++);
        thread.setDaemon(true);
        return thread;
    });
    private long now;
    private int nextId = 1;

    private Task add(Plugin plugin, Runnable body, boolean async, long delay, long period) {
        if (!plugin.isEnabled()) throw new org.bukkit.plugin.IllegalPluginAccessException("Plugin attempted to register task while disabled");
        Task task = new Task(nextId++, plugin, body, async, now + Math.max(delay, 0), period < 0 ? -1 : Math.max(period, 1));
        tasks.add(task);
        return task;
    }

    int ticks() { return (int) now; }

    void tick() {
        now++;
        for (Task task : new ArrayList<>(tasks)) {
            if (task.cancelled || task.due > now) continue;
            if (task.period < 0) tasks.remove(task);
            else task.due = now + task.period;
            Runnable run = () -> {
                task.running = true;
                try {
                    task.body.run();
                } catch (Throwable t) {
                    task.owner.getLogger().log(java.util.logging.Level.WARNING, "Task #" + task.id + " for " + task.owner.getName() + " generated an exception", t);
                } finally {
                    task.running = false;
                }
            };
            if (task.async) {
                async.execute(run);
            } else {
                run.run();
            }
        }
        tasks.removeIf(t -> t.cancelled);
    }

    public BukkitTask runTask(Plugin p, Runnable r) { return add(p, r, false, 0, -1); }
    public BukkitTask runTaskAsynchronously(Plugin p, Runnable r) { return add(p, r, true, 0, -1); }
    public BukkitTask runTaskLater(Plugin p, Runnable r, long delay) { return add(p, r, false, delay, -1); }
    public BukkitTask runTaskLaterAsynchronously(Plugin p, Runnable r, long delay) { return add(p, r, true, delay, -1); }
    public BukkitTask runTaskTimer(Plugin p, Runnable r, long delay, long period) { return add(p, r, false, delay, period); }
    public BukkitTask runTaskTimerAsynchronously(Plugin p, Runnable r, long delay, long period) { return add(p, r, true, delay, period); }
    public int scheduleSyncDelayedTask(Plugin p, Runnable r) { return add(p, r, false, 0, -1).id; }
    public int scheduleSyncDelayedTask(Plugin p, Runnable r, long delay) { return add(p, r, false, delay, -1).id; }
    public int scheduleSyncRepeatingTask(Plugin p, Runnable r, long delay, long period) { return add(p, r, false, delay, period).id; }
    /** The `Consumer` forms hand the task its own handle, to cancel itself with. */
    private void add(Plugin p, java.util.function.Consumer<? super BukkitTask> body, boolean async, long delay, long period) {
        BukkitTask[] self = new BukkitTask[1];
        self[0] = add(p, () -> body.accept(self[0]), async, delay, period);
    }

    public void runTask(Plugin p, java.util.function.Consumer<? super BukkitTask> r) { add(p, r, false, 0, -1); }
    public void runTaskAsynchronously(Plugin p, java.util.function.Consumer<? super BukkitTask> r) { add(p, r, true, 0, -1); }
    public void runTaskLater(Plugin p, java.util.function.Consumer<? super BukkitTask> r, long delay) { add(p, r, false, delay, -1); }
    public void runTaskLaterAsynchronously(Plugin p, java.util.function.Consumer<? super BukkitTask> r, long delay) { add(p, r, true, delay, -1); }
    public void runTaskTimer(Plugin p, java.util.function.Consumer<? super BukkitTask> r, long delay, long period) { add(p, r, false, delay, period); }
    public void runTaskTimerAsynchronously(Plugin p, java.util.function.Consumer<? super BukkitTask> r, long delay, long period) { add(p, r, true, delay, period); }
    public int scheduleAsyncDelayedTask(Plugin p, Runnable r) { return add(p, r, true, 0, -1).id; }
    public int scheduleAsyncDelayedTask(Plugin p, Runnable r, long delay) { return add(p, r, true, delay, -1).id; }
    public int scheduleAsyncRepeatingTask(Plugin p, Runnable r, long delay, long period) { return add(p, r, true, delay, period).id; }

    /** A call for the server thread from another one; its future completes on a later tick. */
    public <T> java.util.concurrent.Future<T> callSyncMethod(Plugin p, java.util.concurrent.Callable<T> call) {
        java.util.concurrent.FutureTask<T> future = new java.util.concurrent.FutureTask<>(call);
        add(p, future, false, 0, -1);
        return future;
    }

    public boolean isCurrentlyRunning(int id) {
        for (Task t : tasks) if (t.id == id) return t.running;
        return false;
    }

    public boolean isQueued(int id) {
        for (Task t : tasks) if (t.id == id) return !t.cancelled;
        return false;
    }

    public java.util.List<BukkitTask> getPendingTasks() {
        java.util.ArrayList<BukkitTask> pending = new java.util.ArrayList<>(tasks);
        pending.removeIf(BukkitTask::isCancelled);
        return pending;
    }

    public java.util.concurrent.Executor getMainThreadExecutor(Plugin p) { return r -> runTask(p, r); }

    public void cancelTask(int id) { for (Task t : tasks) if (t.id == id) t.cancelled = true; }
    public void cancelTasks(Plugin plugin) { for (Task t : tasks) if (t.owner == plugin) t.cancelled = true; }
}
