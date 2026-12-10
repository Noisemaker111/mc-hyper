// Agent unit tests, run on Java 8/17/21/25 by `bun agent/build.ts test`: zip emulation vs stock, shadow catches a wrong backend, ZipSwap, rules.
package mchyper.test;

import java.io.*;
import java.lang.reflect.Method;
import java.nio.ByteBuffer;
import java.util.*;
import java.util.zip.*;
import mchyper.bridge.Bridge;
import mchyper.bridge.HyperDeflater;
import mchyper.bridge.HyperInflater;
import mchyper.bridge.Shadow;

public final class Tests {
    static int passed, failed;
    static String BACKEND;

    public static void main(String[] a) throws Exception {
        String classes = a.length > 0 ? a[0] : null;
        run("bridge: game-referenced classes ship as .bin and are defined from them", Tests::hidden);
        String lib = System.getProperty("mchyper.native");
        BACKEND = lib != null ? "native" : "java";
        if (lib != null) check(mchyper.bridge.NativeLib.load(lib, null), "native library: " + mchyper.bridge.NativeLib.status());
        Bridge.testBackend(BACKEND, null);
        check(Bridge.active(), "backend " + BACKEND + ": " + Bridge.status());
        run("deflate: Minecraft encoder sequence round-trips", Tests::deflateSequence);
        run("deflate: random sizes and levels match stock content", Tests::deflateRandom);
        run("deflate: streaming input falls back to stock", Tests::deflateStreaming);
        run("deflate: flush mode falls back to stock", Tests::deflateFlush);
        run("deflate: ByteBuffer API (Java 11+)", Tests::deflateByteBuffer);
        run("inflate: Minecraft decoder sequence", Tests::inflateSequence);
        run("inflate: errors match stock exactly", Tests::inflateErrors);
        run("inflate: short output buffer falls back and matches stock", Tests::inflateShort);
        run("inflate: ByteBuffer API (Java 11+)", Tests::inflateByteBuffer);
        run("shadow: a corrupting deflate backend is caught and disabled", Tests::shadowDeflate);
        run("shadow: a corrupting inflate backend is caught and disabled", Tests::shadowInflate);
        if (classes != null) {
            run("zipswap: rewrites construction sites and the class still runs", () -> zipSwap(new File(classes)));
            run("rules: synthetic shapes match and decoys are rejected", () -> rules(new File(classes)));
        }
        System.out.println(passed + " passed, " + failed + " failed, backend " + BACKEND + ", Java " + System.getProperty("java.version"));
        if (failed > 0) System.exit(1);
    }

    interface Body { void run() throws Exception; }

    static void run(String name, Body b) {
        try {
            b.run();
            passed++;
        } catch (Throwable t) {
            failed++;
            System.out.println("FAIL " + name + ": " + t);
            t.printStackTrace(System.out);
        }
    }

    static void check(boolean ok, String what) { if (!ok) throw new AssertionError(what); }

    static byte[] sample(Random r, int n) {
        byte[] b = new byte[n];
        // Compressible like packets: runs, small alphabets, some noise.
        for (int i = 0; i < n; ) {
            int run = 1 + r.nextInt(40);
            byte v = (byte) (r.nextInt(4) == 0 ? r.nextInt(256) : r.nextInt(8));
            for (int k = 0; k < run && i < n; k++) b[i++] = v;
        }
        return b;
    }

    static byte[] inflateStock(byte[] z, int len, int expect) throws DataFormatException {
        Inflater f = new Inflater();
        f.setInput(z, 0, len);
        byte[] out = new byte[expect];
        int n = 0;
        while (!f.finished()) {
            int k = f.inflate(out, n, out.length - n);
            if (k == 0 && (f.needsInput() || n == out.length)) break;
            n += k;
        }
        check(f.finished() && n == expect, "stock inflate of patched stream: n=" + n + " expect " + expect);
        f.end();
        return out;
    }

    /** What CompressionEncoder does: setInput, finish, deflate(buf) until finished, reset; one Deflater reused. */
    static byte[] encodeLikeMinecraft(Deflater d, byte[] in) {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[8192];
        d.setInput(in, 0, in.length);
        d.finish();
        while (!d.finished()) {
            int n = d.deflate(buf);
            out.write(buf, 0, n);
        }
        d.reset();
        return out.toByteArray();
    }

    /** Fabric's Knot refuses classes it finds as resources in jars it doesn't know; ours must not be findable as .class. */
    static void hidden() {
        for (String n : Bridge.HIDDEN) check(Tests.class.getClassLoader().getResource(n.replace('.', '/') + ".class") == null, n + " is a .class resource");
        check(Bridge.defineHidden(), Bridge.hiddenStatus());
        check(Bridge.visibleFrom(Tests.class.getClassLoader()), "not visible from the test loader");
    }

    static void deflateSequence() throws Exception {
        Random r = new Random(1);
        Deflater d = new HyperDeflater();
        for (int i = 0; i < 200; i++) {
            byte[] in = sample(r, 256 + r.nextInt(70000));
            byte[] z = encodeLikeMinecraft(d, in);
            check(Arrays.equals(inflateStock(z, z.length, in.length), in), "content differs at packet " + i);
        }
        d.end();
    }

    static void deflateRandom() throws Exception {
        Random r = new Random(2);
        for (int level = -1; level <= 9; level++) {
            Deflater h = new HyperDeflater(level), s = new Deflater(level);
            for (int i = 0; i < 20; i++) {
                byte[] in = sample(r, r.nextInt(5000));
                byte[] hz = encodeLikeMinecraft(h, in), sz = encodeLikeMinecraft(s, in);
                check(Arrays.equals(inflateStock(hz, hz.length, in.length), in), "level " + level);
                // the java-reference backend uses the JDK's zlib, so its bytes match too; libdeflate's may differ
                if (BACKEND.equals("java")) check(Arrays.equals(hz, sz), "java backend bytes differ at level " + level);
            }
        }
    }

    static void deflateStreaming() throws Exception {
        Random r = new Random(3);
        byte[] in = sample(r, 50000);
        Deflater h = new HyperDeflater(), s = new Deflater();
        for (Deflater d : new Deflater[] {h, s}) {
            d.setInput(in, 0, 20000);
            byte[] buf = new byte[100000];
            int n = d.deflate(buf); // before finish: streaming use
            d.setInput(in, 20000, 30000);
            d.finish();
            while (!d.finished()) n += d.deflate(buf, n, buf.length - n);
            check(Arrays.equals(inflateStock(buf, n, in.length), in), "streaming content");
            check(d.getBytesRead() == in.length, "bytesRead " + d.getBytesRead());
        }
        check(h.getAdler() == s.getAdler(), "adler");
    }

    static void deflateFlush() throws Exception {
        byte[] in = sample(new Random(4), 3000);
        Deflater h = new HyperDeflater(), s = new Deflater();
        byte[] hb = new byte[10000], sb = new byte[10000];
        h.setInput(in);
        s.setInput(in);
        int hn = h.deflate(hb, 0, hb.length, Deflater.SYNC_FLUSH), sn = s.deflate(sb, 0, sb.length, Deflater.SYNC_FLUSH);
        check(hn == sn && Arrays.equals(Arrays.copyOf(hb, hn), Arrays.copyOf(sb, sn)), "sync flush output");
    }

    static Method find(Class<?> c, String name, Class<?>... p) {
        try { return c.getMethod(name, p); } catch (NoSuchMethodException e) { return null; }
    }

    static void deflateByteBuffer() throws Exception {
        if (find(Deflater.class, "setInput", ByteBuffer.class) == null) return; // Java 8
        byte[] in = sample(new Random(5), 40000);
        Deflater d = new HyperDeflater();
        Method setInput = Deflater.class.getMethod("setInput", ByteBuffer.class), deflate = Deflater.class.getMethod("deflate", ByteBuffer.class);
        for (boolean direct : new boolean[] {false, true}) {
            ByteBuffer src = direct ? ByteBuffer.allocateDirect(in.length) : ByteBuffer.allocate(in.length);
            src.put(in).flip();
            setInput.invoke(d, src);
            d.finish();
            ByteBuffer out = ByteBuffer.allocate(60000);
            while (!d.finished()) deflate.invoke(d, out);
            check(src.remaining() == 0, "input consumed");
            out.flip();
            byte[] z = new byte[out.remaining()];
            out.get(z);
            check(Arrays.equals(inflateStock(z, z.length, in.length), in), "bytebuffer content direct=" + direct);
            d.reset();
        }
    }

    static byte[] zlib(byte[] in) {
        Deflater d = new Deflater();
        byte[] z = encodeLikeMinecraft(d, in);
        d.end();
        return z;
    }

    static void inflateSequence() throws Exception {
        Random r = new Random(6);
        Inflater h = new HyperInflater();
        for (int i = 0; i < 200; i++) {
            byte[] in = sample(r, 1 + r.nextInt(70000));
            byte[] z = zlib(in);
            h.setInput(z);
            byte[] out = new byte[in.length];
            int n = h.inflate(out);
            check(n == in.length && Arrays.equals(out, in), "content");
            check(h.finished() && h.getRemaining() == 0, "finished/remaining");
            check(h.getBytesRead() == z.length && h.getBytesWritten() == in.length, "counters");
            h.reset();
        }
    }

    static Object inflateOutcome(Inflater f, byte[] z, int cap) {
        f.setInput(z);
        byte[] out = new byte[cap];
        try {
            int n = f.inflate(out);
            return n + ":" + f.finished() + ":" + f.needsInput() + ":" + f.getRemaining() + ":" + Arrays.hashCode(out);
        } catch (DataFormatException e) {
            return "DFE:" + e.getMessage();
        } finally {
            f.reset();
        }
    }

    static void inflateErrors() throws Exception {
        byte[] good = zlib(sample(new Random(7), 5000));
        byte[] bad = good.clone();
        bad[0] = 0x12;
        byte[] corrupt = good.clone();
        corrupt[good.length / 2] ^= 0x40;
        byte[] truncated = Arrays.copyOf(good, good.length / 2);
        byte[] trailing = Arrays.copyOf(good, good.length + 7);
        for (byte[] z : new byte[][] {bad, corrupt, truncated, trailing}) {
            Object h = inflateOutcome(new HyperInflater(), z, 5000), s = inflateOutcome(new Inflater(), z, 5000);
            check(h.equals(s), "outcome hyper " + h + " vs stock " + s);
        }
    }

    static void inflateShort() throws Exception {
        byte[] in = sample(new Random(8), 9000);
        byte[] z = zlib(in);
        Inflater h = new HyperInflater(), s = new Inflater();
        h.setInput(z);
        s.setInput(z);
        byte[] ho = new byte[9000], so = new byte[9000];
        int hn = h.inflate(ho, 0, 4000), sn = s.inflate(so, 0, 4000);
        check(hn == sn && h.finished() == s.finished() && h.getRemaining() == s.getRemaining(), "first part");
        hn += h.inflate(ho, hn, 9000 - hn);
        sn += s.inflate(so, sn, 9000 - sn);
        check(hn == sn && Arrays.equals(ho, so) && h.finished() && s.finished(), "second part");
    }

    static void inflateByteBuffer() throws Exception {
        if (find(Inflater.class, "setInput", ByteBuffer.class) == null) return;
        byte[] in = sample(new Random(9), 30000);
        byte[] z = zlib(in);
        Inflater h = new HyperInflater();
        Method setInput = Inflater.class.getMethod("setInput", ByteBuffer.class), inflate = Inflater.class.getMethod("inflate", ByteBuffer.class);
        ByteBuffer src = ByteBuffer.allocateDirect(z.length);
        src.put(z).flip();
        setInput.invoke(h, src);
        ByteBuffer out = ByteBuffer.allocateDirect(in.length);
        int n = (Integer) inflate.invoke(h, out);
        check(n == in.length && h.finished() && src.remaining() == 0, "n=" + n);
        out.flip();
        byte[] back = new byte[n];
        out.get(back);
        check(Arrays.equals(back, in), "content");
    }

    static Map<?, ?> shadowState(String id) {
        for (Object o : Shadow.report()) if (id.equals(((Map<?, ?>) o).get("id"))) return (Map<?, ?>) o;
        return null;
    }

    static void shadowDeflate() throws Exception {
        Bridge.testBackend(BACKEND, "deflate");
        try {
            Random r = new Random(10);
            Deflater d = new HyperDeflater();
            for (int i = 0; i < 50; i++) {
                byte[] in = sample(r, 1000 + r.nextInt(10000));
                byte[] z = encodeLikeMinecraft(d, in);
                // every call must still produce correct content: the mismatch call itself falls back to stock
                check(Arrays.equals(inflateStock(z, z.length, in.length), in), "content after fault at " + i);
            }
            Map<?, ?> s = shadowState("deflate");
            check(s != null && "disabled".equals(s.get("state")) && ((Long) s.get("mismatches")) >= 1, "shadow state " + s);
            check(new HyperDeflater().getClass() != null, "");
        } finally {
            Bridge.testBackend(BACKEND, null);
        }
    }

    static void shadowInflate() throws Exception {
        Bridge.testBackend(BACKEND, "inflate");
        try {
            Random r = new Random(11);
            Inflater f = new HyperInflater();
            for (int i = 0; i < 50; i++) {
                byte[] in = sample(r, 1000 + r.nextInt(10000));
                byte[] z = zlib(in);
                f.setInput(z);
                byte[] out = new byte[in.length];
                int n = f.inflate(out);
                check(n == in.length && Arrays.equals(out, in), "content after fault at " + i);
                f.reset();
            }
            Map<?, ?> s = shadowState("inflate");
            check(s != null && "disabled".equals(s.get("state")) && ((Long) s.get("mismatches")) >= 1, "shadow state " + s);
        } finally {
            Bridge.testBackend(BACKEND, null);
        }
    }

    // ---- ZipSwap and rules over the fixture classes in mchyper.test.fixture ----

    static byte[] classBytes(File root, String internal) throws IOException {
        File f = new File(root, internal + ".class");
        InputStream in = new FileInputStream(f);
        try {
            ByteArrayOutputStream b = new ByteArrayOutputStream();
            byte[] buf = new byte[8192];
            for (int n; (n = in.read(buf)) > 0; ) b.write(buf, 0, n);
            return b.toByteArray();
        } finally {
            in.close();
        }
    }

    static void zipSwap(File root) throws Exception {
        final String name = "mchyper/test/fixture/Codec";
        mchyper.patch.ZipSwap.Result r = mchyper.patch.ZipSwap.apply(classBytes(root, name));
        check(r.bytes != null, "not patched: " + r.detail);
        final byte[] patched = r.bytes;
        ClassLoader l = new ClassLoader(Tests.class.getClassLoader()) {
            @Override protected Class<?> loadClass(String n, boolean resolve) throws ClassNotFoundException {
                if (n.equals(name.replace('/', '.'))) {
                    Class<?> c = findLoadedClass(n);
                    return c != null ? c : defineClass(n, patched, 0, patched.length);
                }
                return super.loadClass(n, resolve);
            }
        };
        Class<?> c = l.loadClass(name.replace('/', '.'));
        Object codec = c.getConstructor().newInstance();
        check(c.getMethod("deflater").invoke(codec) instanceof HyperDeflater, "deflater not swapped");
        check(c.getMethod("inflater").invoke(codec) instanceof HyperInflater, "inflater not swapped");
        byte[] in = sample(new Random(12), 20000);
        byte[] back = (byte[]) c.getMethod("roundTrip", byte[].class).invoke(codec, (Object) in);
        check(Arrays.equals(back, in), "round trip through the patched class");
    }

    static void rules(File root) throws Exception {
        mchyper.discovery.Discovery d = new mchyper.discovery.Discovery(mchyper.discovery.Discovery.builtinRules());
        for (String n : new String[] {"Box", "Vec", "DecoyBox", "Encoder", "Decoder", "Codec", "Tracker", "NotTracker"})
            d.observe(classBytes(root, "mchyper/test/fixture/" + n), "test");
        Map<String, String> found = new HashMap<String, String>();
        for (Object o : d.report()) {
            Map<?, ?> m = (Map<?, ?>) o;
            Object f = m.get("found");
            found.put((String) m.get("id"), f == null ? m.get("status") + "" : String.valueOf(((Map<?, ?>) ((List<?>) f).get(0)).get("class")));
        }
        check("mchyper.test.fixture.Encoder".equals(found.get("net.compression-encoder")), "encoder: " + found);
        check("mchyper.test.fixture.Decoder".equals(found.get("net.compression-decoder")), "decoder: " + found);
        check("mchyper.test.fixture.Box".equals(found.get("phys.aabb")), "aabb: " + found);
        check("mchyper.test.fixture.Vec".equals(found.get("phys.vec3")), "vec3: " + found);
        check("mchyper.test.fixture.Tracker".equals(found.get("entity.tracker")), "tracker: " + found);
        check("not-found".equals(found.get("tick.loop")), "tick.loop should not match: " + found);
    }
}
