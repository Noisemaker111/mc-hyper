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
            run("tracking: patched sweep matches stock add/remove for every pair, skips most pairs", () -> tracking(new File(classes), "", false));
            run("tracking: a wrong range mask is caught by the shadow and the sweep returns to stock", () -> tracking(new File(classes), "track", false));
            run("tracking pass 2: barrier-kept positions and watcher bits match stock add/remove for every pair", () -> tracking(new File(classes), "", true));
            run("tracking pass 2: a wrong range bound is caught by the shadow", () -> tracking(new File(classes), "track", true));
            run("tracking pass 2: position writes the barrier misses are caught by the shadow", () -> tracking(new File(classes), "trackpos", true));
            run("tracking: a real heavily modded tracker class stays stock (its range flag is rewritten after the compare)", () -> moddedTracker(new File(classes)));
            run("tracking pass 2: a position whose coordinates are not final as defined (a mod accessor stripped final) is refused", Tests::mutablePosition);
            run("tracking: a sweep proved on jar bytes goes stock before its first sweep when the defined tracker fails the proof", () -> moddedTrackerDefined(new File(classes)));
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

    /**
     * The fixture is a real server tracker class as defined by a running modded server (ATM10, NeoForge 1.21.1, every
     * mixin applied; captured from the JVM, never from its jar): mods rewrote the boolean the range compare feeds, so
     * an out-of-range pair can still be added. TrackShape must refuse every one-argument update in it, for that reason.
     */
    static void moddedTracker(File root) throws Exception {
        byte[] bytes = java.nio.file.Files.readAllBytes(new File(root, "mchyper/test/fixture/atm10-tracked-entity.bin").toPath());
        final mchyper.shaded.asm.tree.ClassNode tc = new mchyper.shaded.asm.tree.ClassNode();
        new mchyper.shaded.asm.ClassReader(bytes).accept(tc, mchyper.shaded.asm.ClassReader.SKIP_FRAMES | mchyper.shaded.asm.ClassReader.SKIP_DEBUG);
        mchyper.patch.Sym.Classes classes = new mchyper.patch.Sym.Classes() {
            @Override public mchyper.shaded.asm.tree.ClassNode get(String name) { return tc.name.equals(name) ? tc : null; }
        };
        boolean sawRangeFlagRewrite = false;
        for (mchyper.shaded.asm.tree.MethodNode m : tc.methods) {
            mchyper.shaded.asm.Type[] at = mchyper.shaded.asm.Type.getArgumentTypes(m.desc);
            if (at.length != 1 || at[0].getSort() != mchyper.shaded.asm.Type.OBJECT || mchyper.shaded.asm.Type.getReturnType(m.desc).getSort() != mchyper.shaded.asm.Type.VOID) continue;
            try {
                mchyper.patch.TrackShape.analyze(classes, tc.name, m.name, m.desc);
                throw new AssertionError(tc.name + "." + m.name + " was proved, but a mod rewrites its range flag");
            } catch (mchyper.patch.Sym.Fail e) {
                if (e.getMessage().startsWith("out-of-range path calls ")) sawRangeFlagRewrite = true;
            }
        }
        check(sawRangeFlagRewrite, "no update was refused for rewriting the range flag on the out-of-range path");
    }

    /**
     * The order a modded server loads in: the sweep class is rewritten first (its proof read the tracker's jar bytes), then the
     * tracker is defined with mods' hooks in it. The re-proof on the defined bytes must refuse it, put every sweep over it in
     * stock before any sweep runs, and drop the pass-2 spec so its watcher set is not wrapped.
     */
    static void moddedTrackerDefined(File root) throws Exception {
        byte[] bytes = java.nio.file.Files.readAllBytes(new File(root, "mchyper/test/fixture/atm10-tracked-entity.bin").toPath());
        String name = new mchyper.shaded.asm.ClassReader(bytes).getClassName();
        mchyper.shaded.asm.tree.ClassNode tc = new mchyper.shaded.asm.tree.ClassNode();
        new mchyper.shaded.asm.ClassReader(bytes).accept(tc, mchyper.shaded.asm.ClassReader.SKIP_CODE);
        ClassLoader loader = new java.net.URLClassLoader(new java.net.URL[0], null);
        mchyper.patch.TrackSweep.capture(loader, name, bytes);
        // the update a sweep calls: the one-argument void method that fails on its out-of-range path
        String update = null, desc = null;
        for (mchyper.shaded.asm.tree.MethodNode m : tc.methods) {
            mchyper.shaded.asm.Type[] at = mchyper.shaded.asm.Type.getArgumentTypes(m.desc);
            if (at.length != 1 || at[0].getSort() != mchyper.shaded.asm.Type.OBJECT || !m.desc.endsWith(")V")) continue;
            try {
                mchyper.patch.TrackShape.analyze(mchyper.patch.TrackSweep.classes(loader), name, m.name, m.desc);
            } catch (mchyper.patch.Sym.Fail e) {
                if (e.getMessage().startsWith("out-of-range path calls ")) { update = m.name; desc = m.desc; }
            }
        }
        check(update != null, "no update in the fixture fails on its out-of-range path");
        int id = mchyper.bridge.Track.register("test.ModdedSweep.move", name, update, desc, "proved on jar bytes (test)");
        String why = mchyper.patch.TrackSweep.reprove(loader, name);
        check(why != null && why.contains("out-of-range path calls "), "the defined tracker was proved: " + why);
        mchyper.bridge.Track.Site s = mchyper.bridge.Track.site(id);
        check(s.state().equals("stock: " + why), "site not stock before its first sweep: " + s.state() + " / " + s.detail());
        check(mchyper.patch.TrackPass2.wrapSeen(loader, name, bytes) == null, "the watcher set of an unproved tracker was wrapped");
    }

    /** Bumblezone's accessors make 1.21.1's Vec3 x/y/z non-final at run time (seen in ATM10's defined Vec3); this shape. */
    static final class MutablePos { public double x, y, z; }

    static void mutablePosition() {
        check(mchyper.patch.TrackSweep.finalField(mchyper.test.fixture.TrackPos.class, "x"), "TrackPos.x is final");
        check(!mchyper.patch.TrackSweep.finalField(MutablePos.class, "x"), "a non-final coordinate passed as final");
        check(!mchyper.patch.TrackSweep.finalField(MutablePos.class, "w"), "a missing field passed as final");
    }

    // ---- entity tracking ----

    /** Loads the tracking fixtures child-first, patched (as the agent would) or stock; TrackMob/TrackPos stay shared. */
    static final class FixtureLoader extends ClassLoader {
        final File root;
        final boolean patch;
        final List<String> rejected = new ArrayList<String>();
        final Set<String> rewritten = new HashSet<String>();

        FixtureLoader(File root, boolean patch) {
            super(Tests.class.getClassLoader());
            this.root = root;
            this.patch = patch;
        }

        @Override protected Class<?> loadClass(String name, boolean resolve) throws ClassNotFoundException {
            if (!name.startsWith("mchyper.test.fixture.TrackWorld") && !name.startsWith("mchyper.test.fixture.TrackDecoy")) return super.loadClass(name, resolve);
            synchronized (getClassLoadingLock(name)) {
                Class<?> c = findLoadedClass(name);
                if (c != null) return c;
                try {
                    byte[] b = java.nio.file.Files.readAllBytes(new File(root, name.replace('.', '/') + ".class").toPath());
                    String in = name.replace('.', '/');
                    if (patch) {
                        if (mchyper.patch.TrackSweep.wanted(in)) {
                            mchyper.patch.TrackSweep.capture(this, in, b);
                            byte[] w = mchyper.patch.TrackPass2.wrapSeen(this, in, b);
                            if (w != null) b = w;
                        }
                        if (mchyper.patch.TrackSweep.prefilter(b)) {
                            mchyper.patch.TrackSweep.Found f = mchyper.patch.TrackSweep.find(b, this, mchyper.patch.TrackSweep.classes(this));
                            rejected.addAll(f.rejected);
                            if (!f.loops.isEmpty()) { b = mchyper.patch.TrackSweep.rewrite(f); rewritten.add(name); }
                        }
                    }
                    return defineClass(name, b, 0, b.length);
                } catch (IOException e) {
                    throw new ClassNotFoundException(name, e);
                }
            }
        }
    }

    /** The trackXZ circle contract in plain Java, used only when libmchyper.so is not loaded (tests of the Java side). */
    static final class RefKernel implements mchyper.bridge.Track.Kernel {
        @Override public long track(java.nio.ByteBuffer pb, long pa, java.nio.ByteBuffer eb, long ea, int n, int stride, java.nio.ByteBuffer ob, long oa) {
            double px = pb.getDouble(0), pz = pb.getDouble(32);
            int pr = pb.getInt(64);
            long set = 0;
            for (int w = 0; w < (n + 63) >>> 6; w++) ob.putLong(w << 3, 0);
            for (int i = 0; i < n; i++) {
                double dx = px - eb.getDouble(i << 3), dz = pz - eb.getDouble((stride + i) << 3);
                double r = (double) Math.min(eb.getInt(16 * stride + 4 * i), pr);
                if (dx * dx + dz * dz <= r * r) {
                    ob.putLong((i >>> 6) << 3, ob.getLong((i >>> 6) << 3) | (1L << i));
                    set++;
                }
            }
            return set;
        }
        @Override public boolean nativeMemory() { return false; }
    }

    /** One world driven by reflection (each loader has its own TrackWorld class). */
    static final class World {
        final Object w;
        final java.lang.reflect.Method track, move, seen;
        final List<String> events;

        @SuppressWarnings("unchecked")
        World(ClassLoader l) throws Exception {
            Class<?> c = Class.forName("mchyper.test.fixture.TrackWorld", true, l);
            w = c.getConstructor().newInstance();
            track = c.getMethod("track", mchyper.test.fixture.TrackMob.class, int.class);
            move = c.getMethod("move", mchyper.test.fixture.TrackMob.class);
            seen = c.getMethod("seen", mchyper.test.fixture.TrackMob.class);
            events = (List<String>) c.getField("events").get(w);
        }
    }

    static void tracking(File root, String faultKind, boolean pass2) throws Exception {
        if (!mchyper.patch.TrackSweep.supported()) { System.out.println("  tracking: needs Java 15+ hidden classes, skipped on " + System.getProperty("java.version")); return; }
        if (pass2 && mchyper.patch.TrackPass2.inst == null) throw new AssertionError("pass 2 needs the test agent (bun agent/build.ts test runs with it)");
        boolean fault = !faultKind.isEmpty();
        if (mchyper.bridge.NativeLib.loaded()) mchyper.bridge.Track.useNative(); else mchyper.bridge.Track.kernel = new RefKernel();
        mchyper.bridge.Track.armer = mchyper.patch.TrackSweep.ARMER;
        mchyper.bridge.Track.minEntries = 64;
        mchyper.bridge.Track.fault = faultKind.equals("track");
        mchyper.bridge.Track.pass2 = pass2;
        mchyper.bridge.TrackStore.faultPos(faultKind.equals("trackpos"));
        mchyper.patch.TrackSweep.testResetStore();
        Shadow.testReset("entity-tracking");
        Shadow.testSampling(fault ? 1000 : 12, 9);
        try {
            FixtureLoader stockL = new FixtureLoader(root, false), patchL = new FixtureLoader(root, true);
            World stock = new World(stockL), patched = new World(patchL);
            check(patchL.rewritten.contains("mchyper.test.fixture.TrackWorld"), "TrackWorld.move not rewritten; rejected: " + patchL.rejected);
            // the decoy's out-of-range path writes a field: it must stay stock, with the reason recorded
            Class.forName("mchyper.test.fixture.TrackDecoy", true, patchL);
            check(!patchL.rewritten.contains("mchyper.test.fixture.TrackDecoy"), "decoy with a side effect on the out-of-range path was rewritten");
            check(patchL.rejected.toString().contains("writes field"), "decoy rejected for the wrong reason: " + patchL.rejected);

            Random r = new Random(fault ? 7 : 42);
            List<mchyper.test.fixture.TrackMob> mobs = new ArrayList<mchyper.test.fixture.TrackMob>(), players = new ArrayList<mchyper.test.fixture.TrackMob>();
            int[] ranges = {48, 80, 128, 160, 1 << 20};
            for (int i = 0; i < 600; i++) {
                double x = r.nextDouble() * 800 - 400, z = r.nextDouble() * 800 - 400;
                // a few entities override the position getter: the field the barrier watches is not what stock reads for them
                mchyper.test.fixture.TrackMob m = i % 37 == 5 ? new mchyper.test.fixture.TrackOddMob(i, x, z) : new mchyper.test.fixture.TrackMob(i, x, z);
                m.hidden = r.nextInt(20) == 0;
                int range = ranges[r.nextInt(ranges.length)];
                mobs.add(m);
                stock.track.invoke(stock.w, m, range);
                patched.track.invoke(patched.w, m, range);
            }
            for (int i = 0; i < 8; i++) {
                mchyper.test.fixture.TrackMob p = mobs.get(i * 50); // players are tracked entities too (their own entry takes the skip branch)
                p.requested = 2 + r.nextInt(12);
                players.add(p);
            }
            int ticks = fault ? 40 : 250;
            for (int t = 0; t < ticks; t++) {
                for (mchyper.test.fixture.TrackMob p : players) {
                    double x = p.position().x, z = p.position().z;
                    if (r.nextInt(40) == 0) { x = r.nextDouble() * 900 - 450; z = r.nextDouble() * 900 - 450; } // teleport
                    else { x += r.nextGaussian() * 6; z += r.nextGaussian() * 6; }
                    if (r.nextInt(100) == 0) p.requested = 2 + r.nextInt(12);
                    if (r.nextInt(200) == 0) x = Double.NaN; // a broken coordinate must behave as stock (out of range)
                    p.setPos(new mchyper.test.fixture.TrackPos(x, 64, z));
                }
                for (int i = 0; i < 30; i++) {
                    mchyper.test.fixture.TrackMob m = mobs.get(r.nextInt(mobs.size()));
                    // moves big enough to cross range borders between sweeps, so a stale stored position would change the result
                    double step = faultKind.equals("trackpos") ? 60 : 3;
                    m.setPos(new mchyper.test.fixture.TrackPos(m.position().x + r.nextGaussian() * step, 64, m.position().z + r.nextGaussian() * step));
                    if (r.nextInt(50) == 0) m.hidden = !m.hidden;
                }
                if (r.nextInt(60) == 0) { int vd = 4 + r.nextInt(10); stock.w.getClass().getField("viewDistance").setInt(stock.w, vd); patched.w.getClass().getField("viewDistance").setInt(patched.w, vd); }
                for (mchyper.test.fixture.TrackMob p : players) {
                    stock.move.invoke(stock.w, p);
                    patched.move.invoke(patched.w, p);
                }
                for (mchyper.test.fixture.TrackMob p : players) if (Double.isNaN(p.position().x)) p.setPos(new mchyper.test.fixture.TrackPos(0, 64, 0));
                if (!stock.events.equals(patched.events)) {
                    int i = 0;
                    while (i < Math.min(stock.events.size(), patched.events.size()) && stock.events.get(i).equals(patched.events.get(i))) i++;
                    throw new AssertionError("tick " + t + ": events differ at " + i + ": stock " + stock.events.subList(i, Math.min(i + 5, stock.events.size()))
                        + " patched " + patched.events.subList(i, Math.min(i + 5, patched.events.size())));
                }
            }
            check(stock.events.size() > 500, "scenario too quiet: " + stock.events.size() + " events");
            mchyper.bridge.Track.Site s = mchyper.bridge.Track.site(mchyper.bridge.Track.sites() - 1);
            check(s.pass2() == pass2, "pass 2 " + (pass2 ? "not armed: " : "armed when off: ") + s.pass2State());
            Shadow sh = Shadow.get("entity-tracking");
            if (fault) {
                check(sh != null && sh.disabled() && sh.mismatches() > 0, "fault not caught: " + Shadow.report());
                System.out.println("  tracking " + (pass2 ? "pass 2 " : "") + "fault " + faultKind + ": caught after " + s.masks() + " masked sweeps; " + stock.events.size() + " events identical to stock");
            } else {
                check(sh == null || sh.mismatches() == 0, "shadow mismatch on a correct mask: " + Shadow.report());
                check(s.masks() > ticks * players.size() / 2, "few masked sweeps: " + s.masks() + " (" + s.state() + ")");
                check(s.skipped() > s.masks() * 300, "few skipped pairs: " + s.skipped() + " over " + s.masks() + " sweeps");
                check(s.checked() > 0, "shadow never checked a skipped pair");
                System.out.println("  tracking" + (pass2 ? " pass 2" : "") + ": " + stock.events.size() + " add/remove events identical; " + s.masks() + " masked sweeps skipped "
                    + s.skipped() + " pairs, shadow re-ran " + s.checked() + "; " + (pass2 ? s.pass2State() + "; " + mchyper.bridge.Track.report().get(mchyper.bridge.Track.report().size() - 1) : s.state()));
            }
        } finally {
            mchyper.bridge.Track.fault = false;
            mchyper.bridge.TrackStore.faultPos(false);
            Shadow.testSampling(1000, 64);
        }
    }
}
