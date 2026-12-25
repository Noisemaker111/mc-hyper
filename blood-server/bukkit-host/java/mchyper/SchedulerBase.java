package mchyper;

import java.util.ArrayList;
import org.bukkit.plugin.Plugin;
import org.bukkit.scheduler.BukkitScheduler;
import org.bukkit.scheduler.BukkitTask;

/** Bukkit's tick scheduler: due tasks run on the server tick, async ones on their own thread while it waits. */
public abstract class SchedulerBase implements BukkitScheduler {
    private static final class Task implements BukkitTask {
        final int id;
        final Plugin owner;
        final Runnable body;
        final boolean async;
        final long period;
        long due;
        boolean cancelled;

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
    private long now;
    private int nextId = 1;

    private Task add(Plugin plugin, Runnable body, boolean async, long delay, long period) {
        if (!plugin.isEnabled()) throw new org.bukkit.plugin.IllegalPluginAccessException("Plugin attempted to register task while disabled");
        Task task = new Task(nextId++, plugin, body, async, now + Math.max(delay, 0), period < 0 ? -1 : Math.max(period, 1));
        tasks.add(task);
        return task;
    }

    void tick() {
        now++;
        for (Task task : new ArrayList<>(tasks)) {
            if (task.cancelled || task.due > now) continue;
            if (task.period < 0) tasks.remove(task);
            else task.due = now + task.period;
            Runnable run = () -> {
                try {
                    task.body.run();
                } catch (Throwable t) {
                    task.owner.getLogger().log(java.util.logging.Level.WARNING, "Task #" + task.id + " for " + task.owner.getName() + " generated an exception", t);
                }
            };
            if (task.async) {
                Thread thread = new Thread(run, "Craft Scheduler Thread - " + task.id);
                thread.setDaemon(true);
                thread.start();
                // MC Hyper runs plugin threads only while a call into the plugin lasts, so the tick waits.
                try {
                    thread.join(2000);
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                }
                if (thread.isAlive()) task.owner.getLogger().warning("Async task #" + task.id + " is still running after 2 s and is stopped");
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
    public void cancelTask(int id) { for (Task t : tasks) if (t.id == id) t.cancelled = true; }
    public void cancelTasks(Plugin plugin) { for (Task t : tasks) if (t.owner == plugin) t.cancelled = true; }
}
