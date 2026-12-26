// CPU and wall time of the calling thread, best of the laps. CPU time decides the family table: wall time on a shared machine also counts waiting for a core.
import java.lang.management.*;

public class Meter {
  static final ThreadMXBean MX = ManagementFactory.getThreadMXBean();
  /** The real stdout: the game replaces System.out when it starts. */
  private static final java.io.PrintStream OUT = new java.io.PrintStream(new java.io.FileOutputStream(java.io.FileDescriptor.out), true);
  long cpu = Long.MAX_VALUE, wall = Long.MAX_VALUE;
  /** Heap bytes the calling thread allocated in one lap, least of the laps. */
  long alloc = Long.MAX_VALUE;
  private long c0, w0, a0;

  private static long allocated() { return ((com.sun.management.ThreadMXBean) MX).getThreadAllocatedBytes(Thread.currentThread().getId()); }

  void start() { a0 = allocated(); w0 = System.nanoTime(); c0 = MX.getCurrentThreadCpuTime(); }

  void stop() { cpu = Math.min(cpu, MX.getCurrentThreadCpuTime() - c0); wall = Math.min(wall, System.nanoTime() - w0); alloc = Math.min(alloc, allocated() - a0); }

  private long c1, w1, a1;

  /** For a lap with untimed work between its parts: {@code first} opens it, {@link #pause} ends each part, {@link #stop0} the lap. */
  void start0(boolean first) { if (first) c1 = w1 = a1 = 0; start(); }

  void pause() { c1 += MX.getCurrentThreadCpuTime() - c0; w1 += System.nanoTime() - w0; a1 += allocated() - a0; }

  void stop0() { cpu = Math.min(cpu, c1); wall = Math.min(wall, w1); alloc = Math.min(alloc, a1); }

  /** The one line build.ts reads. The measured work must run on the calling thread, or its cost is missed. */
  void print(String part, int units, String digest) { OUT.println("RESULT " + part + " " + units + " " + cpu / units + " " + wall / units + " " + digest + " " + alloc / units); }
}
