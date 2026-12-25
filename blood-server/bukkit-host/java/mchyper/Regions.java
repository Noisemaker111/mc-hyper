package mchyper;

import io.papermc.paper.threadedregions.scheduler.AsyncScheduler;
import io.papermc.paper.threadedregions.scheduler.GlobalRegionScheduler;
import io.papermc.paper.threadedregions.scheduler.ScheduledTask;
import java.util.ArrayList;
import java.util.concurrent.TimeUnit;
import java.util.function.Consumer;
import org.bukkit.plugin.Plugin;
import org.bukkit.scheduler.BukkitTask;

/** Paper's async and global-region schedulers, over the same tick queue as Bukkit's. */
final class Regions {
    private static final class Scheduled implements ScheduledTask {
        private final Plugin owner;
        private final boolean repeating;
        private final Consumer<ScheduledTask> body;
        BukkitTask task;
        private boolean running;
        private boolean ran;

        Scheduled(Plugin owner, boolean repeating, Consumer<ScheduledTask> body) {
            this.owner = owner;
            this.repeating = repeating;
            this.body = body;
        }

        void run() {
            running = true;
            try {
                body.accept(this);
            } finally {
                running = false;
                ran = true;
            }
        }

        public Plugin getOwningPlugin() { return owner; }
        public boolean isRepeatingTask() { return repeating; }

        public CancelledState cancel() {
            if (task.isCancelled()) return repeating ? CancelledState.NEXT_RUNS_CANCELLED_ALREADY : CancelledState.CANCELLED_ALREADY;
            if (!repeating && running) return CancelledState.RUNNING;
            if (!repeating && ran) return CancelledState.ALREADY_EXECUTED;
            task.cancel();
            return running ? CancelledState.NEXT_RUNS_CANCELLED : CancelledState.CANCELLED_BY_CALLER;
        }

        public ExecutionState getExecutionState() {
            if (task.isCancelled()) return running ? ExecutionState.CANCELLED_RUNNING : ExecutionState.CANCELLED;
            if (running) return ExecutionState.RUNNING;
            return !repeating && ran ? ExecutionState.FINISHED : ExecutionState.IDLE;
        }
    }

    private static void cancel(ArrayList<Scheduled> tasks, Plugin plugin) {
        for (Scheduled s : tasks) if (s.owner == plugin) s.task.cancel();
    }

    static final class Async implements AsyncScheduler {
        private final SchedulerBase queue;
        private final ArrayList<Scheduled> tasks = new ArrayList<>();

        Async(SchedulerBase queue) { this.queue = queue; }

        private static long ticks(long time, TimeUnit unit) { return (unit.toMillis(time) + 49) / 50; }

        private ScheduledTask add(Plugin plugin, Consumer<ScheduledTask> body, long delay, long period) {
            Scheduled s = new Scheduled(plugin, period > 0, body);
            s.task = period > 0
                    ? queue.runTaskTimerAsynchronously(plugin, s::run, delay, period)
                    : queue.runTaskLaterAsynchronously(plugin, s::run, delay);
            tasks.add(s);
            return s;
        }

        public ScheduledTask runNow(Plugin plugin, Consumer<ScheduledTask> body) { return add(plugin, body, 0, 0); }
        public ScheduledTask runDelayed(Plugin plugin, Consumer<ScheduledTask> body, long delay, TimeUnit unit) {
            return add(plugin, body, ticks(delay, unit), 0);
        }
        public ScheduledTask runAtFixedRate(Plugin plugin, Consumer<ScheduledTask> body, long delay, long period, TimeUnit unit) {
            return add(plugin, body, ticks(delay, unit), Math.max(ticks(period, unit), 1));
        }
        public void cancelTasks(Plugin plugin) { cancel(tasks, plugin); }
    }

    static final class Global implements GlobalRegionScheduler {
        private final SchedulerBase queue;
        private final ArrayList<Scheduled> tasks = new ArrayList<>();

        Global(SchedulerBase queue) { this.queue = queue; }

        private ScheduledTask add(Plugin plugin, Consumer<ScheduledTask> body, long delay, long period) {
            Scheduled s = new Scheduled(plugin, period > 0, body);
            s.task = period > 0 ? queue.runTaskTimer(plugin, s::run, delay, period) : queue.runTaskLater(plugin, s::run, delay);
            tasks.add(s);
            return s;
        }

        public void execute(Plugin plugin, Runnable body) { queue.runTask(plugin, body); }
        public ScheduledTask run(Plugin plugin, Consumer<ScheduledTask> body) { return add(plugin, body, 0, 0); }
        public ScheduledTask runDelayed(Plugin plugin, Consumer<ScheduledTask> body, long delay) { return add(plugin, body, delay, 0); }
        public ScheduledTask runAtFixedRate(Plugin plugin, Consumer<ScheduledTask> body, long delay, long period) {
            return add(plugin, body, delay, Math.max(period, 1));
        }
        public void cancelTasks(Plugin plugin) { cancel(tasks, plugin); }
    }

    /** With one region, a region's tasks are the server thread's. */
    static final class Region implements io.papermc.paper.threadedregions.scheduler.RegionScheduler {
        private final Global global;

        Region(Global global) { this.global = global; }

        public void execute(Plugin plugin, org.bukkit.World world, int x, int z, Runnable body) { global.execute(plugin, body); }
        public ScheduledTask run(Plugin plugin, org.bukkit.World world, int x, int z, Consumer<ScheduledTask> body) {
            return global.run(plugin, body);
        }
        public ScheduledTask runDelayed(Plugin plugin, org.bukkit.World world, int x, int z, Consumer<ScheduledTask> body, long delay) {
            return global.runDelayed(plugin, body, delay);
        }
        public ScheduledTask runAtFixedRate(Plugin plugin, org.bukkit.World world, int x, int z, Consumer<ScheduledTask> body, long delay, long period) {
            return global.runAtFixedRate(plugin, body, delay, period);
        }
    }

    /** An entity's tasks run on the server thread while it is in the world, else its `retired` callback does. */
    static final class OfEntity implements io.papermc.paper.threadedregions.scheduler.EntityScheduler {
        private final Global global;
        private final java.util.function.BooleanSupplier there;

        OfEntity(Global global, java.util.function.BooleanSupplier there) {
            this.global = global;
            this.there = there;
        }

        private Consumer<ScheduledTask> guard(Consumer<ScheduledTask> body, Runnable retired) {
            return task -> {
                if (there.getAsBoolean()) {
                    body.accept(task);
                } else {
                    task.cancel();
                    if (retired != null) retired.run();
                }
            };
        }

        public boolean execute(Plugin plugin, Runnable body, Runnable retired, long delay) {
            return runDelayed(plugin, task -> body.run(), retired, Math.max(delay, 1)) != null;
        }
        public ScheduledTask run(Plugin plugin, Consumer<ScheduledTask> body, Runnable retired) {
            return there.getAsBoolean() ? global.run(plugin, guard(body, retired)) : null;
        }
        public ScheduledTask runDelayed(Plugin plugin, Consumer<ScheduledTask> body, Runnable retired, long delay) {
            return there.getAsBoolean() ? global.runDelayed(plugin, guard(body, retired), delay) : null;
        }
        public ScheduledTask runAtFixedRate(Plugin plugin, Consumer<ScheduledTask> body, Runnable retired, long delay, long period) {
            return there.getAsBoolean() ? global.runAtFixedRate(plugin, guard(body, retired), delay, period) : null;
        }
    }
}
