// Client probe runtime: per-frame JSONL (frame time, render-thread CPU, GL GPU time, driver call counters), thread CPU, log marks.
package hyperprobe;

import java.io.BufferedWriter;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.OutputStreamWriter;
import java.io.RandomAccessFile;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.management.ManagementFactory;
import java.lang.management.ThreadInfo;
import java.lang.management.ThreadMXBean;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayDeque;
import java.util.Arrays;
import java.util.Map;
import java.util.TreeMap;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

import hyperprobe.boot.Bridge;

/**
 * Everything here only reads: counters, clocks, timer queries and (optionally) the finished back buffer.
 * Records (one JSON object per line, "k" = kind):
 *   frame   i, t (ns since first frame), dt (ns since previous boundary), cpu (render-thread CPU ns), gpu (ns or null), counters
 *   threads t, cpu {thread name: cumulative CPU ns}       every 250 ms
 *   mark    i, t, wall (epoch ms), label                 from "hyper:<kind>:<label>" lines in the game log
 *   info / note / vram / hooks / end
 */
public final class Probe {
    static final String[] COUNTER_NAMES = {"calls", "drawCalls", "draws", "verts", "upload", "copy", "mapped", "texels", "submits", "binds", "mesh"};
    static final int RING = 32;
    static final Pattern MARK = Pattern.compile("hyper:(cp|seg|end)(?::([A-Za-z0-9_.-]+))?");

    static BufferedWriter out;
    static final ThreadMXBean MX = ManagementFactory.getThreadMXBean();
    static final ConcurrentLinkedQueue<String> marks = new ConcurrentLinkedQueue<>();
    static volatile boolean closeRequested;
    static volatile String shotLabel;
    static String shotsDir;
    static String jfrFile;
    static Object recording;
    static int shotW, shotH;

    // render-thread state
    static long frame = -1, t0, last, lastCpu;
    static int kind;
    static boolean glReady, glFailed, nvx;
    static MethodHandle genQuery, queryCounter, queryAvail, queryResult, getInteger, bindFramebuffer, readPixels, pixelStore, bindBuffer;
    static final int[] q = new int[RING];
    static final ArrayDeque<long[]> pending = new ArrayDeque<>(); // {i, t, dt, cpu, slot, counters...}
    static long lastTs = -1;
    static boolean closed;

    private Probe() {
    }

    static void start(Map<String, String> opts) throws IOException {
        String path = opts.getOrDefault("out", "hyper-probe.jsonl");
        out = new BufferedWriter(new OutputStreamWriter(new FileOutputStream(path), StandardCharsets.UTF_8), 1 << 20);
        shotsDir = opts.get("shots");
        jfrFile = opts.get("jfr");
        shotW = Integer.parseInt(opts.getOrDefault("w", "0"));
        shotH = Integer.parseInt(opts.getOrDefault("h", "0"));
        emit("{\"k\":\"info\",\"stage\":\"premain\",\"java\":" + q(System.getProperty("java.version"))
                + ",\"os\":" + q(System.getProperty("os.name")) + ",\"cpus\":" + Runtime.getRuntime().availableProcessors() + "}");
        Bridge.sink = Probe::onFrame;
        String log = opts.getOrDefault("log", "logs" + File.separator + "latest.log");
        daemon("hyper-probe-log", () -> tail(new File(log)));
        daemon("hyper-probe-threads", Probe::sampleThreads);
        Runtime.getRuntime().addShutdownHook(new Thread(Probe::finish, "hyper-probe-exit"));
    }

    static void daemon(String name, Runnable r) {
        Thread t = new Thread(r, name);
        t.setDaemon(true);
        t.start();
    }

    static String q(String s) {
        if (s == null) {
            return "null";
        }
        StringBuilder b = new StringBuilder("\"");
        for (char c : s.toCharArray()) {
            if (c == '"' || c == '\\') {
                b.append('\\').append(c);
            } else if (c < 0x20) {
                b.append(String.format("\\u%04x", (int) c));
            } else {
                b.append(c);
            }
        }
        return b.append('"').toString();
    }

    static synchronized void emit(String line) {
        try {
            out.write(line);
            out.write('\n');
        } catch (IOException ignored) {
        }
    }

    static synchronized void flush() {
        try {
            out.flush();
        } catch (IOException ignored) {
        }
    }

    static void note(String what, String detail) {
        emit("{\"k\":\"note\",\"what\":" + q(what) + ",\"detail\":" + q(detail) + "}");
    }

    // ---- render thread -------------------------------------------------------------------------------------------

    static void onFrame(int k, long handle) {
        long now = System.nanoTime();
        long cpu = MX.getCurrentThreadCpuTime();
        long[] snap = new long[Bridge.N];
        System.arraycopy(Bridge.c, 0, snap, 0, Bridge.N);
        Arrays.fill(Bridge.c, 0);
        if (frame < 0) {
            t0 = now;
            last = now;
            lastCpu = cpu;
            kind = k;
            firstFrame(k);
        }
        frame++;
        long[] rec = new long[5 + Bridge.N];
        rec[0] = frame;
        rec[1] = now - t0;
        rec[2] = now - last;
        rec[3] = cpu - lastCpu;
        rec[4] = -1;
        System.arraycopy(snap, 0, rec, 5, Bridge.N);
        last = now;
        lastCpu = cpu;

        String m;
        while ((m = marks.poll()) != null) {
            emitApi();
            // wall = epoch ms, so JFR samples (wall-clock stamped) can be split per segment.
            emit("{\"k\":\"mark\",\"i\":" + frame + ",\"t\":" + (now - t0) + ",\"wall\":" + System.currentTimeMillis() + ",\"label\":" + q(m) + "}");
            if (m.startsWith("cp:") && shotsDir != null) {
                shotLabel = m.substring(3);
            }
        }

        boolean gl = (k == 1 || k == 2) && glReady;
        if (gl) {
            try {
                int slot = (int) (frame % RING);
                queryCounter.invokeExact(q[slot], 0x8E28); // GL_TIMESTAMP, after every command of this frame
                rec[4] = slot;
                pending.add(rec);
                drain(pending.size() > RING - 4);
                if (nvx && frame % 60 == 0) {
                    int total = (int) getInteger.invokeExact(0x9048);
                    int avail = (int) getInteger.invokeExact(0x9049);
                    emit("{\"k\":\"vram\",\"i\":" + frame + ",\"usedKB\":" + (total - avail) + ",\"totalKB\":" + total + "}");
                }
                if (shotLabel != null) {
                    String label = shotLabel;
                    shotLabel = null;
                    readBackBuffer(label);
                }
            } catch (Throwable e) {
                glReady = false;
                note("gl-query-failed", e.toString());
                emitFrame(rec, -1);
            }
        } else {
            emitFrame(rec, -1);
        }
        if (closeRequested && !closed) {
            closed = true;
            requestClose(k, handle);
        }
    }

    static void drain(boolean force) throws Throwable {
        while (!pending.isEmpty()) {
            long[] rec = pending.peek();
            int slot = (int) rec[4];
            if (!force) {
                int avail = (int) queryAvail.invokeExact(q[slot], 0x8867); // GL_QUERY_RESULT_AVAILABLE
                if (avail == 0) {
                    return;
                }
            }
            force = false;
            long ts = (long) queryResult.invokeExact(q[slot], 0x8866); // GL_QUERY_RESULT
            pending.poll();
            emitFrame(rec, lastTs < 0 ? -1 : ts - lastTs);
            lastTs = ts;
        }
    }

    /** Cumulative calls per hooked API, so the harness can diff them per segment. */
    static void emitApi() {
        StringBuilder b = new StringBuilder("{\"k\":\"api\",\"i\":").append(frame).append(",\"counts\":{");
        boolean first = true;
        for (int i = 0; i < Bridge.apiNames.length && Bridge.apiNames[i] != null; i++) {
            if (Bridge.api[i] == 0) {
                continue;
            }
            b.append(first ? "" : ",").append(q(Bridge.apiNames[i])).append(':').append(Bridge.api[i]);
            first = false;
        }
        emit(b.append("}}").toString());
    }

    static void emitFrame(long[] r, long gpu) {
        StringBuilder b = new StringBuilder(256);
        b.append("{\"k\":\"frame\",\"i\":").append(r[0]).append(",\"t\":").append(r[1]).append(",\"dt\":").append(r[2])
                .append(",\"cpu\":").append(r[3]).append(",\"gpu\":").append(gpu < 0 ? "null" : Long.toString(gpu));
        for (int i = 0; i < Bridge.N; i++) {
            b.append(",\"").append(COUNTER_NAMES[i]).append("\":").append(r[5 + i]);
        }
        emit(b.append('}').toString());
    }

    static MethodHandle mh(Class<?> c, String name, Class<?> ret, Class<?>... args) throws Exception {
        return MethodHandles.publicLookup().findStatic(c, name, MethodType.methodType(ret, args));
    }

    static Class<?> lw(String name) throws ClassNotFoundException {
        ClassLoader l = Agent.lwjglLoader;
        return Class.forName(name, true, l != null ? l : ClassLoader.getSystemClassLoader());
    }

    static void firstFrame(int k) {
        StringBuilder info = new StringBuilder("{\"k\":\"info\",\"stage\":\"first-frame\",\"frameKind\":").append(k);
        try {
            Class<?> mu = lw("org.lwjgl.system.MemoryUtil");
            MethodHandle get = mh(mu, "memGetLong", long.class, long.class);
            MethodHandle geti = mh(mu, "memGetInt", int.class, long.class);
            Bridge.memInt = a -> {
                try {
                    return (int) geti.invokeExact(a);
                } catch (Throwable e) {
                    return 0;
                }
            };
            Bridge.mem = a -> {
                try {
                    return (long) get.invokeExact(a);
                } catch (Throwable e) {
                    return 0;
                }
            };
            info.append(",\"lwjgl\":").append(q(String.valueOf(lw("org.lwjgl.Version").getMethod("getVersion").invoke(null))));
        } catch (Throwable e) {
            note("memutil-unavailable", e.toString());
        }
        if (k == 1 || k == 2) {
            try {
                Class<?> gl11 = lw("org.lwjgl.opengl.GL11C");
                Class<?> gl15 = lw("org.lwjgl.opengl.GL15C");
                Class<?> gl33 = lw("org.lwjgl.opengl.GL33C");
                Class<?> gl30 = lw("org.lwjgl.opengl.GL30C");
                MethodHandle str = mh(gl11, "glGetString", String.class, int.class);
                info.append(",\"glVendor\":").append(q((String) str.invoke(0x1F00)))
                        .append(",\"glRenderer\":").append(q((String) str.invoke(0x1F01)))
                        .append(",\"glVersion\":").append(q((String) str.invoke(0x1F02)));
                genQuery = mh(gl15, "glGenQueries", int.class);
                queryCounter = mh(gl33, "glQueryCounter", void.class, int.class, int.class);
                queryAvail = mh(gl15, "glGetQueryObjecti", int.class, int.class, int.class);
                queryResult = mh(gl33, "glGetQueryObjecti64", long.class, int.class, int.class);
                getInteger = mh(gl11, "glGetInteger", int.class, int.class);
                bindFramebuffer = mh(gl30, "glBindFramebuffer", void.class, int.class, int.class);
                bindBuffer = mh(gl15, "glBindBuffer", void.class, int.class, int.class);
                pixelStore = mh(gl11, "glPixelStorei", void.class, int.class, int.class);
                readPixels = mh(gl11, "glReadPixels", void.class, int.class, int.class, int.class, int.class, int.class, int.class, ByteBuffer.class);
                for (int i = 0; i < RING; i++) {
                    q[i] = (int) genQuery.invokeExact();
                }
                Object caps = lw("org.lwjgl.opengl.GL").getMethod("getCapabilities").invoke(null);
                nvx = caps.getClass().getField("GL_NVX_gpu_memory_info").getBoolean(caps);
                info.append(",\"nvx\":").append(nvx);
                glReady = true;
            } catch (Throwable e) {
                glFailed = true;
                note("gl-setup-failed", e.toString());
            }
        }
        emit(info.append('}').toString());
        synchronized (Agent.hooked) {
            StringBuilder b = new StringBuilder("{\"k\":\"hooks\",\"methods\":[");
            for (int i = 0; i < Agent.hooked.size(); i++) {
                b.append(i == 0 ? "" : ",").append(q(Agent.hooked.get(i)));
            }
            emit(b.append("]}").toString());
        }
    }

    /** Copies the finished back buffer right before the swap; restores every binding it touches. */
    static void readBackBuffer(String label) {
        if (shotW <= 0 || shotH <= 0) {
            return;
        }
        try {
            int prevRead = (int) getInteger.invokeExact(0x8CAA); // GL_READ_FRAMEBUFFER_BINDING
            int prevPack = (int) getInteger.invokeExact(0x88ED); // GL_PIXEL_PACK_BUFFER_BINDING
            int prevAlign = (int) getInteger.invokeExact(0x0D05); // GL_PACK_ALIGNMENT
            bindFramebuffer.invokeExact(0x8CA8, 0);
            bindBuffer.invokeExact(0x88EB, 0);
            pixelStore.invokeExact(0x0D05, 1);
            ByteBuffer px = ByteBuffer.allocateDirect(shotW * shotH * 4).order(ByteOrder.nativeOrder());
            readPixels.invokeExact(0, 0, shotW, shotH, 0x1908, 0x1401, px); // GL_RGBA, GL_UNSIGNED_BYTE
            pixelStore.invokeExact(0x0D05, prevAlign);
            bindBuffer.invokeExact(0x88EB, prevPack);
            bindFramebuffer.invokeExact(0x8CA8, prevRead);
            final int w = shotW, h = shotH;
            final long i = frame;
            daemon("hyper-probe-shot", () -> writeRaw(label, px, w, h, i));
        } catch (Throwable e) {
            note("shot-failed", e.toString());
        }
    }

    /** Raw RGBA rows bottom-up (GL order) with a 16-byte header; the harness converts to PNG. */
    static void writeRaw(String label, ByteBuffer px, int w, int h, long i) {
        File f = new File(shotsDir, label + ".rgba");
        try (FileOutputStream o = new FileOutputStream(f)) {
            ByteBuffer hdr = ByteBuffer.allocate(16).order(ByteOrder.LITTLE_ENDIAN);
            hdr.putInt(0x41424752).putInt(w).putInt(h).putInt(1); // "RGBA", width, height, bottom-up
            o.write(hdr.array());
            byte[] a = new byte[px.capacity()];
            px.rewind();
            px.get(a);
            o.write(a);
            emit("{\"k\":\"shot\",\"i\":" + i + ",\"label\":" + q(label) + ",\"file\":" + q(f.getName()) + "}");
        } catch (IOException e) {
            note("shot-write-failed", e.toString());
        }
    }

    static void requestClose(int k, long handle) {
        try {
            if (k == 1) {
                Class<?> glfw = lw("org.lwjgl.glfw.GLFW");
                glfw.getMethod("glfwSetWindowShouldClose", long.class, boolean.class).invoke(null, handle, true);
                note("close", "glfw");
                return;
            }
            Class<?> ev = lw("org.lwjgl.sdl.SDL_Event");
            Class<?> events = lw("org.lwjgl.sdl.SDLEvents");
            Object e = ev.getMethod("calloc").invoke(null);
            ev.getMethod("type", int.class).invoke(e, 0x100); // SDL_EVENT_QUIT
            events.getMethod("SDL_PushEvent", ev).invoke(null, e);
            Class<?> video = lw("org.lwjgl.sdl.SDLVideo");
            if (handle != 0) {
                int id = (int) video.getMethod("SDL_GetWindowID", long.class).invoke(null, handle);
                Object w = ev.getMethod("window").invoke(e);
                w.getClass().getMethod("type", int.class).invoke(w, 0x210); // SDL_EVENT_WINDOW_CLOSE_REQUESTED
                w.getClass().getMethod("windowID", int.class).invoke(w, id);
                events.getMethod("SDL_PushEvent", ev).invoke(null, e);
            }
            note("close", "sdl");
        } catch (Throwable e) {
            note("close-failed", e.toString());
        }
    }

    // ---- background threads --------------------------------------------------------------------------------------

    static void tail(File log) {
        long pos = 0;
        StringBuilder partial = new StringBuilder();
        byte[] buf = new byte[1 << 16];
        while (true) {
            try {
                Thread.sleep(50);
                if (!log.exists()) {
                    continue;
                }
                long len = log.length();
                if (len < pos) {
                    pos = 0;
                }
                if (len == pos) {
                    continue;
                }
                try (RandomAccessFile f = new RandomAccessFile(log, "r")) {
                    f.seek(pos);
                    int n;
                    while ((n = f.read(buf)) > 0) {
                        pos += n;
                        partial.append(new String(buf, 0, n, StandardCharsets.UTF_8));
                    }
                }
                int nl;
                while ((nl = partial.indexOf("\n")) >= 0) {
                    String line = partial.substring(0, nl);
                    partial.delete(0, nl + 1);
                    Matcher m = MARK.matcher(line);
                    if (m.find()) {
                        String label = m.group(1) + (m.group(2) != null ? ":" + m.group(2) : "");
                        if (jfrFile != null && label.equals("seg:fly")) {
                            startJfr();
                        }
                        if (m.group(1).equals("end")) {
                            stopJfr();
                        }
                        marks.add(label);
                        if (m.group(1).equals("end")) {
                            closeRequested = true;
                        }
                    }
                }
            } catch (InterruptedException e) {
                return;
            } catch (Throwable ignored) {
            }
        }
    }

    /** JFR "profile" settings over the camera path only (from the fly segment to the end), not game start-up. Reflection keeps Java 8 builds. */
    static void startJfr() {
        try {
            Class<?> conf = Class.forName("jdk.jfr.Configuration");
            Object c = conf.getMethod("getConfiguration", String.class).invoke(null, "profile");
            Class<?> rec = Class.forName("jdk.jfr.Recording");
            recording = rec.getConstructor(conf).newInstance(c);
            rec.getMethod("start").invoke(recording);
            note("jfr", "started");
        } catch (Throwable e) {
            note("jfr-failed", e.toString());
        }
    }

    static void stopJfr() {
        Object r = recording;
        recording = null;
        if (r == null) {
            return;
        }
        try {
            r.getClass().getMethod("stop").invoke(r);
            r.getClass().getMethod("dump", java.nio.file.Path.class).invoke(r, new File(jfrFile).toPath());
            r.getClass().getMethod("close").invoke(r);
            note("jfr", "written");
        } catch (Throwable e) {
            note("jfr-failed", e.toString());
        }
    }

    static void sampleThreads() {
        while (true) {
            try {
                Thread.sleep(250);
                long now = System.nanoTime();
                long[] ids = MX.getAllThreadIds();
                ThreadInfo[] infos = MX.getThreadInfo(ids);
                Map<String, Long> by = new TreeMap<>();
                for (int i = 0; i < ids.length; i++) {
                    if (infos[i] == null) {
                        continue;
                    }
                    long c = MX.getThreadCpuTime(ids[i]);
                    if (c > 0) {
                        by.merge(infos[i].getThreadName(), c, Long::sum);
                    }
                }
                StringBuilder b = new StringBuilder("{\"k\":\"threads\",\"t\":").append(frame < 0 ? -1 : now - t0)
                        .append(",\"i\":").append(frame).append(",\"cpu\":{");
                boolean first = true;
                for (Map.Entry<String, Long> e : by.entrySet()) {
                    b.append(first ? "" : ",").append(q(e.getKey())).append(':').append(e.getValue());
                    first = false;
                }
                emit(b.append("}}").toString());
                flush();
            } catch (InterruptedException e) {
                return;
            } catch (Throwable ignored) {
            }
        }
    }

    static void finish() {
        synchronized (Probe.class) {
            for (long[] rec : pending) {
                emitFrame(rec, -1);
            }
            pending.clear();
            emitApi();
            StringBuilder cb = new StringBuilder("{\"k\":\"callers\",\"every\":4096,\"samples\":{");
            boolean first = true;
            for (Map.Entry<String, Long> e : Bridge.callers.entrySet()) {
                cb.append(first ? "" : ",").append(q(e.getKey())).append(':').append(e.getValue());
                first = false;
            }
            emit(cb.append("}}").toString());
            emit("{\"k\":\"end\",\"frames\":" + (frame + 1) + "}");
            flush();
        }
    }
}
