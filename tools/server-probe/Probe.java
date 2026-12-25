// Measurement-only Java agent for bench.ts: tick times, heap, GC pauses and per-thread-group CPU, written as JSONL once a second.
// It transforms no classes. It finds the server's tick-time ring (a long[100] on the object the "Server thread" runs) by structure.
package mchyper.probe;

import java.lang.instrument.Instrumentation;
import java.lang.management.*;
import java.lang.reflect.*;
import java.io.*;
import java.util.*;
import java.util.concurrent.atomic.AtomicReference;
import javax.management.*;
import javax.management.openmbean.CompositeData;

public final class Probe implements Runnable {
  private final String out;
  private final Instrumentation inst;
  private final List<String> gcEvents = Collections.synchronizedList(new ArrayList<String>());
  private long[] ring; private long[] seen;
  private String ringWhere = "";

  private Probe(String out, Instrumentation inst) { this.out = out; this.inst = inst; }

  public static void premain(String args, Instrumentation inst) { agentmain(args, inst); }

  public static void agentmain(String args, Instrumentation inst) {
    String out = "mchyper-probe.jsonl";
    if (args != null) for (String kv : args.split(",")) if (kv.startsWith("out=")) out = kv.substring(4);
    Probe p = new Probe(out, inst);
    p.openJavaLang();
    p.listenGc();
    Thread t = new Thread(p, "mchyper-probe");
    t.setDaemon(true);
    t.start();
  }

  /** Thread.target / Thread.holder.task are private in java.base; open java.lang to this agent (Java 9+, via reflection so it builds for 8). */
  private void openJavaLang() {
    try {
      Method getModule = Class.class.getMethod("getModule");
      Object base = getModule.invoke(Object.class), me = getModule.invoke(Probe.class);
      Class<?> moduleCls = Class.forName("java.lang.Module");
      Method redefine = Instrumentation.class.getMethod("redefineModule", moduleCls, Set.class, Map.class, Map.class, Set.class, Map.class);
      Map<String, Set<Object>> opens = new HashMap<>();
      opens.put("java.lang", Collections.singleton(me));
      redefine.invoke(inst, base, Collections.emptySet(), Collections.emptyMap(), opens, Collections.emptySet(), Collections.emptyMap());
    } catch (NoSuchMethodException | ClassNotFoundException e) {
      // Java 8: everything is reflectively accessible already
    } catch (Throwable e) { System.err.println("[mchyper-probe] open java.lang failed: " + e); }
  }

  private void listenGc() {
    for (GarbageCollectorMXBean gc : ManagementFactory.getGarbageCollectorMXBeans()) {
      if (!(gc instanceof NotificationEmitter)) continue;
      ((NotificationEmitter) gc).addNotificationListener((n, hb) -> {
        if (!"com.sun.management.gc.notification".equals(n.getType())) return;
        CompositeData cd = (CompositeData) n.getUserData();
        String name = String.valueOf(cd.get("gcName"));
        String action = String.valueOf(cd.get("gcAction"));
        CompositeData info = (CompositeData) cd.get("gcInfo");
        long ms = ((Number) info.get("duration")).longValue();
        gcEvents.add("[" + q(name) + "," + q(action) + "," + ms + "]");
      }, null, null);
    }
  }

  private static Object field(Object o, Class<?> c, String name) throws Exception {
    Field f = c.getDeclaredField(name);
    f.setAccessible(true);
    return f.get(o);
  }

  /** The object a thread runs: Thread.target (<= 18) or Thread.holder.task (19+), unwrapping lambdas and AtomicReferences. */
  private static Object runnableOf(Thread t) {
    Object r = null;
    try { r = field(t, Thread.class, "target"); } catch (Exception ignored) {}
    if (r == null) try { Object h = field(t, Thread.class, "holder"); r = field(h, h.getClass(), "task"); } catch (Exception ignored) {}
    return r;
  }

  private long[] findRing(Object root) {
    Deque<Object> todo = new ArrayDeque<>();
    Set<Object> done = Collections.newSetFromMap(new IdentityHashMap<Object, Boolean>());
    todo.add(root);
    int steps = 0;
    while (!todo.isEmpty() && steps++ < 64) {
      Object o = todo.poll();
      if (o == null || !done.add(o)) continue;
      if (o instanceof AtomicReference) { todo.add(((AtomicReference<?>) o).get()); continue; }
      List<long[]> rings = new ArrayList<>();
      List<String> names = new ArrayList<>();
      for (Class<?> c = o.getClass(); c != null && c != Object.class; c = c.getSuperclass())
        for (Field f : c.getDeclaredFields()) {
          if (Modifier.isStatic(f.getModifiers())) continue;
          try {
            if (f.getType() == long[].class) {
              f.setAccessible(true);
              long[] a = (long[]) f.get(o);
              if (a != null && a.length == 100) { rings.add(a); names.add(c.getName() + "." + f.getName()); }
            } else if (o.getClass().getName().contains("$$Lambda") || f.getType() == AtomicReference.class) {
              f.setAccessible(true);
              todo.add(f.get(o));
            }
          } catch (Throwable ignored) {}
        }
      if (rings.size() == 1) { ringWhere = names.get(0); return rings.get(0); }
      if (rings.size() > 1) { ringWhere = "ambiguous:" + names; return null; } // fail closed
    }
    return null;
  }

  public void run() {
    ThreadMXBean tmx = ManagementFactory.getThreadMXBean();
    MemoryMXBean mem = ManagementFactory.getMemoryMXBean();
    OperatingSystemMXBean os = ManagementFactory.getOperatingSystemMXBean();
    Map<Long, Long> lastCpu = new HashMap<>();
    long lastProc = procCpu(os);
    try (PrintStream ps = new PrintStream(new FileOutputStream(out, true), true, "UTF-8")) {
      ps.println("{\"event\":\"start\",\"ts\":" + System.currentTimeMillis() + ",\"pid\":" + pid() + "}");
      long nextFull = System.currentTimeMillis() + 1000;
      List<Long> ticks = new ArrayList<>();
      int findTries = 0;
      while (true) {
        Thread.sleep(100);
        if (ring == null) {
          if (++findTries % 20 == 1) for (Thread t : Thread.getAllStackTraces().keySet())
            if ("Server thread".equals(t.getName())) {
              ring = findRing(runnableOf(t));
              if (ring != null) { seen = ring.clone(); ps.println("{\"event\":\"ring\",\"where\":" + q(ringWhere) + "}"); }
            }
        } else {
          for (int i = 0; i < 100; i++) { long v = ring[i]; if (v != seen[i]) { seen[i] = v; ticks.add(v); } }
        }
        long now = System.currentTimeMillis();
        if (now < nextFull) continue;
        nextFull += 1000;
        StringBuilder sb = new StringBuilder(512);
        sb.append("{\"ts\":").append(now).append(",\"ticks\":").append(ticks.toString().replace(" ", ""));
        ticks.clear();
        MemoryUsage h = mem.getHeapMemoryUsage();
        sb.append(",\"heapUsedMb\":").append(h.getUsed() >> 20).append(",\"heapCommittedMb\":").append(h.getCommitted() >> 20);
        synchronized (gcEvents) { sb.append(",\"gc\":").append(gcEvents.toString().replace(" ", "")); gcEvents.clear(); }
        Map<String, Long> groups = new TreeMap<>();
        Map<Long, String> names = new HashMap<>();
        for (ThreadInfo ti : tmx.getThreadInfo(tmx.getAllThreadIds())) if (ti != null) names.put(ti.getThreadId(), ti.getThreadName());
        Map<Long, Long> nowCpu = new HashMap<>();
        for (Map.Entry<Long, String> e : names.entrySet()) {
          long c = tmx.getThreadCpuTime(e.getKey());
          if (c < 0) continue;
          nowCpu.put(e.getKey(), c);
          Long prev = lastCpu.get(e.getKey());
          long d = c - (prev == null ? 0 : prev);
          if (d > 0) groups.merge(e.getValue().replaceAll("[0-9]+", "#"), d, Long::sum);
        }
        lastCpu = nowCpu;
        sb.append(",\"cpuNs\":{");
        boolean first = true;
        for (Map.Entry<String, Long> e : groups.entrySet()) { if (!first) sb.append(','); first = false; sb.append(q(e.getKey())).append(':').append(e.getValue()); }
        long pc = procCpu(os);
        sb.append("},\"procCpuNs\":").append(pc - lastProc).append('}');
        lastProc = pc;
        ps.println(sb);
      }
    } catch (Throwable e) { System.err.println("[mchyper-probe] stopped: " + e); }
  }

  private static long procCpu(OperatingSystemMXBean os) {
    if (os instanceof com.sun.management.OperatingSystemMXBean) return ((com.sun.management.OperatingSystemMXBean) os).getProcessCpuTime();
    return -1;
  }

  private static String pid() { String n = ManagementFactory.getRuntimeMXBean().getName(); return n.substring(0, Math.max(0, n.indexOf('@'))); }

  private static String q(String s) { return "\"" + s.replace("\\", "\\\\").replace("\"", "\\\"") + "\""; }
}
