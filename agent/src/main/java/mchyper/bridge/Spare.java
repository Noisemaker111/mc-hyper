// One byte buffer kept per thread and use, so a chunk's load or save does not allocate its working arrays again.
package mchyper.bridge;

final class Spare {
    /** Larger buffers are dropped after use rather than held by every thread. */
    private static final int KEEP = 1 << 22;
    private final ThreadLocal<byte[]> held = new ThreadLocal<byte[]>();

    /** The thread's buffer if it holds at least {@code size}, else a new one. It is the caller's until {@link #give}, so a nested taker gets its own. */
    byte[] take(int size) {
        byte[] b = held.get();
        if (b == null || b.length < size) return new byte[Math.max(size, 8192)];
        held.set(null);
        return b;
    }

    void give(byte[] b) {
        if (b == null || b.length > KEEP) return;
        byte[] now = held.get();
        if (now == null || now.length < b.length) held.set(b);
    }
}
