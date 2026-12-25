// CPU and wall time of the calling thread, best of the laps. CPU time decides the family table: wall time on a shared machine also counts waiting for a core.
import java.lang.management.*;

public class Meter {
  static final ThreadMXBean MX = ManagementFactory.getThreadMXBean();
  long cpu = Long.MAX_VALUE, wall = Long.MAX_VALUE;
  /** Heap bytes the calling thread allocated in one lap, least of the laps. */
  long alloc = Long.MAX_VALUE;
  private long c0, w0, a0;

  private static long allocated() { return ((com.sun.management.ThreadMXBean) MX).getThreadAllocatedBytes(Thread.currentThread().getId()); }

  void start() { a0 = allocated(); w0 = System.nanoTime(); c0 = MX.getCurrentThreadCpuTime(); }

  void stop() { cpu = Math.min(cpu, MX.getCurrentThreadCpuTime() - c0); wall = Math.min(wall, System.nanoTime() - w0); alloc = Math.min(alloc, allocated() - a0); }

  /** The one line build.ts reads. The measured work must run on the calling thread, or its cost is missed. */
  void print(String part, int units, String digest) { System.out.println("RESULT " + part + " " + units + " " + cpu / units + " " + wall / units + " " + digest + " " + alloc / units); }
}
