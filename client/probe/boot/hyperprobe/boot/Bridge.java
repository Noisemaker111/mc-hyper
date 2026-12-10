// Client probe counters, loaded on the bootstrap class path so the one copy is shared by every class loader (vanilla, Fabric Knot, Forge).
package hyperprobe.boot;

import java.util.function.LongUnaryOperator;

/**
 * Injected LWJGL wrappers call these static methods. They only count; they never change arguments or results.
 * Single-writer by design: OpenGL and Vulkan command recording happen on the render thread, and the frame handler
 * snapshots and clears the counters on that same thread.
 */
public final class Bridge {
    public static final int CALLS = 0;       // every terminal OpenGL/Vulkan entry point (driver calls)
    public static final int DRAW_CALLS = 1;  // API calls that draw (single, multi, indirect, mesh)
    public static final int DRAWS = 2;       // draws inside those calls (multi/indirect drawcount, 1 for single)
    public static final int VERTS = 3;       // vertices or indices of direct single draws (count x instances)
    public static final int UPLOAD = 4;      // bytes handed to the driver from CPU memory (BufferData/SubData/Storage, vkCmdUpdateBuffer)
    public static final int COPY = 5;        // bytes copied buffer to buffer on the GPU (staging uploads land here)
    public static final int MAPPED = 6;      // bytes mapped for writing (an upper bound on CPU-written GPU memory)
    public static final int TEXELS = 7;      // texels uploaded with TexSubImage
    public static final int SUBMITS = 8;     // vkQueueSubmit batches
    public static final int BINDS = 9;       // program / pipeline / vertex array binds (state changes the driver validates)
    public static final int MESH = 10;       // mesh-shader task launches
    public static final int N = 11;

    public static final long[] c = new long[N];
    /** Calls per hooked API (index assigned by the agent at transform time); cumulative, never cleared. */
    public static final long[] api = new long[512];
    public static final String[] apiNames = new String[512];

    // Hook kinds, one per argument shape (see hyperprobe.Agent's table).
    public static final int K_DRAW = 1, K_MULTI = 2, K_UPLOAD_IF = 3, K_UPLOAD = 4, K_COPY = 5, K_MAP = 6, K_TEX = 7,
            K_SUBMIT = 8, K_VKCOPY = 9, K_VKCOPY2 = 10, K_BIND = 11, K_MESH = 12, K_MESH_MULTI = 13, K_VKMAP = 14,
            K_MULTI_COUNTS = 15, K_VK_MULTI = 16;

    /** Reads a long from native memory; set by the probe from LWJGL's MemoryUtil so no Unsafe is needed here. */
    public static volatile LongUnaryOperator mem;
    /** Reads an int from native memory (never reads past it). */
    public static volatile java.util.function.LongToIntFunction memInt;
    /** Frame boundary sink: (kind, window or queue handle). Set by the probe. */
    public static volatile FrameSink sink;

    public interface FrameSink {
        void frame(int kind, long handle);
    }

    private Bridge() {
    }

    /** "api <- caller <- caller <- caller" -> samples; one stack walk per 4096 calls of an API (and its first call). */
    public static final java.util.concurrent.ConcurrentHashMap<String, Long> callers = new java.util.concurrent.ConcurrentHashMap<>();

    public static void api(int i) {
        if ((api[i]++ & 4095) == 0) {
            sampleCaller(i);
        }
    }

    static void sampleCaller(int i) {
        StringBuilder b = new StringBuilder(apiNames[i]);
        int n = 0;
        for (StackTraceElement e : new Throwable().getStackTrace()) {
            String c = e.getClassName();
            if (c.startsWith("org.lwjgl.") || c.startsWith("hyperprobe.") || c.startsWith("java.") || c.startsWith("jdk.")) {
                continue;
            }
            b.append(" <- ").append(c).append('.').append(e.getMethodName());
            if (++n == 4) {
                break;
            }
        }
        callers.merge(b.toString(), 1L, Long::sum);
    }

    public static void call() {
        c[CALLS]++;
    }

    /** Multidraw with a CPU-side count array: a = drawcount, b = address of int counts, c = stride in bytes (0 = 4) at offset off. */
    public static void ev3(int kind, long a, long b, long st) {
        c[DRAW_CALLS]++;
        c[DRAWS] += a;
        java.util.function.LongToIntFunction m = memInt;
        if (m == null || b == 0 || a <= 0 || a > 1_000_000) {
            return;
        }
        long stride = kind == K_VK_MULTI && st > 0 ? st : 4;
        long off = kind == K_VK_MULTI ? 4 : 0; // VkMultiDraw(Indexed)InfoEXT: {first, count, ...}
        long sum = 0;
        for (long i = 0; i < a; i++) {
            sum += m.applyAsInt(b + i * stride + off) & 0xffffffffL;
        }
        c[VERTS] += sum;
    }

    public static void ev(int kind, long a, long b) {
        switch (kind) {
            case K_DRAW:
                c[DRAW_CALLS]++;
                c[DRAWS]++;
                c[VERTS] += a * (b > 1 ? b : 1);
                break;
            case K_MULTI:
                c[DRAW_CALLS]++;
                c[DRAWS] += a;
                break;
            case K_UPLOAD_IF:
                if (b != 0) {
                    c[UPLOAD] += a;
                }
                break;
            case K_UPLOAD:
                c[UPLOAD] += a;
                break;
            case K_COPY:
                c[COPY] += a;
                break;
            case K_MAP:
                if ((b & 0x2) != 0) {
                    c[MAPPED] += a;
                }
                break;
            case K_VKMAP:
                if (a != -1L) {
                    c[MAPPED] += a;
                }
                break;
            case K_TEX:
                c[TEXELS] += a * b;
                break;
            case K_SUBMIT:
                c[SUBMITS] += a;
                break;
            case K_VKCOPY: {
                LongUnaryOperator m = mem;
                if (m != null && b != 0) {
                    for (long i = 0; i < a; i++) {
                        c[COPY] += m.applyAsLong(b + i * 24 + 16); // VkBufferCopy {srcOffset, dstOffset, size}
                    }
                }
                break;
            }
            case K_VKCOPY2: {
                LongUnaryOperator m = mem;
                if (m != null && a != 0) {
                    long n = m.applyAsLong(a + 32) & 0xffffffffL; // VkCopyBufferInfo2.regionCount
                    long p = m.applyAsLong(a + 40);               // VkCopyBufferInfo2.pRegions
                    for (long i = 0; i < n && p != 0; i++) {
                        c[COPY] += m.applyAsLong(p + i * 40 + 32); // VkBufferCopy2.size
                    }
                }
                break;
            }
            case K_BIND:
                c[BINDS]++;
                break;
            case K_MESH:
                c[DRAW_CALLS]++;
                c[DRAWS]++;
                c[MESH] += a;
                break;
            case K_MESH_MULTI:
                c[DRAW_CALLS]++;
                c[DRAWS] += a;
                break;
            default:
                break;
        }
    }

    public static void frame(int kind, long handle) {
        FrameSink s = sink;
        if (s != null) {
            s.frame(kind, handle);
        }
    }
}
