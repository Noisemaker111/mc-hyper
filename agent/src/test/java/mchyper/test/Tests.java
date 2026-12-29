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
        run("chunk streams: content, truncated and corrupt input, and failing sources match stock", Tests::chunkStreams);
        run("shadow: a corrupting deflate backend is caught and disabled", Tests::shadowDeflate);
        run("shadow: a corrupting inflate backend is caught and disabled", Tests::shadowInflate);
        if (classes != null) run("pins: code of another version is refused, a long constant is not a change", () -> pins(new File(classes)));
        if (classes != null) run("rules: only a rule that turns away all but one class is known", () -> onlyRules(new File(classes)));
        if (classes != null) run("streams: an empty list answers as the JDK would, and only where the stream is finished on the spot", () -> quietStreams(new File(classes)));
        run("surface lane: a mod that writes what another chunk reads keeps the step in its queue, one that keeps to its chunk or thread does not", Tests::surfaceLane);
        run("biome list: the kept list follows every change of the one it came from, and no caller gets another's", Tests::biomeList);
        run("huge pages: Java's heap is asked for where Linux lets a program ask, and the reason is given where not", Tests::hugePages);
        run("f1: IndexedArrayList and IndexedLinkedList match stock across randomized list, deque, iterator and clone operations", Tests::f1Parity);
        run("f1: unsafe equals-only elements and in-place hashCode mutation fail closed to stock", Tests::f1UnsafeFailClosed);
        run("f1: fault injection is caught by shadow verification on first sampled query and disables patch", Tests::f1FaultCaught);
        if (classes != null) {
            run("f1: F1Patch rewrites verified ArrayList and LinkedList sites by shapeHash+pc and matches stock", () -> f1PatchRewrite(new File(classes)));
            run("f1: F1Patch fails closed when post-mixin shapeHash mismatches", () -> f1PatchShapeMismatch(new File(classes)));
            run("f1: ServerMap loads JSONL multi-site allocs and deduplicates shared sites", () -> f1ServerMapLoad(new File(classes)));
            run("zipswap: rewrites construction sites and the class still runs", () -> zipSwap(new File(classes)));
            run("rules: synthetic shapes match and decoys are rejected", () -> rules(new File(classes)));
            run("tracking: patched sweep matches stock add/remove for every pair, skips most pairs", () -> tracking(new File(classes), "", false, false));
            run("tracking: a wrong range mask is caught by the shadow and the sweep returns to stock", () -> tracking(new File(classes), "track", false, false));
            run("tracking pass 2: barrier-kept positions and watcher bits match stock add/remove for every pair", () -> tracking(new File(classes), "", true, false));
            run("tracking pass 2: a wrong range bound is caught by the shadow", () -> tracking(new File(classes), "track", true, false));
            run("tracking pass 2: position writes the barrier misses are caught by the shadow", () -> tracking(new File(classes), "trackpos", true, false));
            run("tracking with mod hooks past the compare: skipped pairs run the residual copy, every hook runs for every pair as in stock", () -> tracking(new File(classes), "", false, true));
            run("tracking with mod hooks: a wrong range mask is caught by stock's own compare on sampled pairs", () -> tracking(new File(classes), "track", false, true));
            run("tracking pass 2 with mod hooks: residual copy on stored positions, no-op adds and removes by bit, same events and hook calls", () -> tracking(new File(classes), "", true, true));
            run("tracking pass 2 with mod hooks: a wrong range bound is caught", () -> tracking(new File(classes), "track", true, true));
            run("tracking pass 2 with mod hooks: position writes the barrier misses are caught", () -> tracking(new File(classes), "trackpos", true, true));
            run("tracking: a real heavily modded tracker class (hooks rewrite its range flag after the compare) is proved in residual mode", () -> moddedTracker(new File(classes)));
            run("tracking pass 2: finalField tells final coordinates from ones a mod accessor made writable", Tests::mutablePosition);
            run("tracking pass 2: the write index finds in-place writers of a position's coordinates (another class, a subclass's inherited field), not readers", () -> writeIndex(new File(classes)));
            run("tracking pass 2: non-final coordinates: the position class's own in-place writes are barriered, constructor stores into the new object are not", () -> inPlaceBarrier(new File(classes)));
            run("tracking: the real modded tracker as defined gets its residual copy: the update instruction for instruction but the compare", () -> moddedTrackerDefined(new File(classes)));
            run("structural multi-version: discovers 1.12.2 Forge, 1.20.1 Fabric Intermediary, and 1.21.1 Mojang AABB/Zoom/Collision without hardcoded hashes", () -> structuralMultiVersionDiscovery(new File(classes)));
            run("multi-loader mods/ jar: ships Forge 1.12.2 FMLCorePlugin, Forge 1.20.1, NeoForge 1.21.1, and Fabric entrypoints in one jar", Tests::multiLoaderDropinJar);
            run("compiler directives: HotSpot accepts every C2 exclusion pattern without Value errors", Tests::compilerDirectives);
        }
        System.out.println(passed + " passed, " + failed + " failed, backend " + BACKEND + ", Java " + System.getProperty("java.version"));
        if (failed > 0) System.exit(1);
    }

    interface Body { void run() throws Exception; }

    static void surfaceLane() throws Exception {
        for (final String mod : new String[] { "Own", "PerThread", "Counts", "Remembers", "Draws", "Looks", "Keeps" }) {
            ClassLoader l = new ClassLoader(Tests.class.getClassLoader()) {
                @Override public InputStream getResourceAsStream(String n) { return super.getResourceAsStream(n.equals("lanes/Mods.class") ? "lanes/Mods$" + mod + ".class" : n); }
            };
            String why = new mchyper.patch.Shared().shared(l, null, null, new TreeSet<String>());
            check((why == null) == (mod.equals("Own") || mod.equals("PerThread")), mod + ": " + why);
        }
    }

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

    static void chunkStreams() throws Exception {
        Random r = new Random(5);
        for (int i = 0; i < 300; i++) {
            byte[] raw = sample(r, i == 0 ? 0 : r.nextInt(i % 50 == 1 ? 3000000 : 60000));
            ByteArrayOutputStream z = new ByteArrayOutputStream();
            OutputStream o = new mchyper.bridge.HyperDeflaterOutputStream(z);
            for (int at = 0; at < raw.length; ) {
                int n = Math.min(raw.length - at, 1 + r.nextInt(9000));
                if (n == 1) o.write(raw[at]); else o.write(raw, at, n);
                at += n;
            }
            o.close();
            o.close();
            check(Arrays.equals(readAll(new InflaterInputStream(new ByteArrayInputStream(z.toByteArray())))[0], raw), "stock reads what we wrote");
            byte[] src = z.toByteArray();
            int kind = i % 4;
            if (kind == 1) src = Arrays.copyOf(src, r.nextInt(src.length + 1));
            if (kind == 2) src[r.nextInt(src.length)] ^= 1 << r.nextInt(8);
            if (kind == 3) src = Arrays.copyOf(src, src.length + r.nextInt(2000));
            final byte[] bytes = src;
            final boolean fails = i % 7 == 0;
            byte[][] want = readAll(new InflaterInputStream(source(bytes, fails))), got = readAll(new mchyper.bridge.HyperInflaterInputStream(source(bytes, fails)));
            check(Arrays.equals(want[0], got[0]), "content of case " + i);
            check(Arrays.equals(want[1], got[1]), "ending of case " + i + ": " + new String(want[1]) + " vs " + new String(got[1]));
        }
        check(Shadow.get("chunk-load").mismatches() == 0 && Shadow.get("chunk-save").mismatches() == 0, "no shadow mismatch");
    }

    static InputStream source(final byte[] b, final boolean fails) {
        return new ByteArrayInputStream(b) {
            @Override public synchronized int read(byte[] d, int off, int len) {
                int n = super.read(d, off, len);
                if (n < 0 && fails) Tests.<RuntimeException>sneak(new IOException("disk gone"));
                return n;
            }
        };
    }

    @SuppressWarnings("unchecked") static <T extends Throwable> void sneak(Throwable t) throws T { throw (T) t; }

    /** What a stream gives before it ends, and how it ended. */
    static byte[][] readAll(InputStream in) {
        ByteArrayOutputStream got = new ByteArrayOutputStream();
        try {
            byte[] b = new byte[777];
            for (int n; (n = in.read(b, 0, b.length)) >= 0; ) got.write(b, 0, n);
            in.close();
            return new byte[][] {got.toByteArray(), "end".getBytes()};
        } catch (IOException e) {
            return new byte[][] {got.toByteArray(), String.valueOf(e).getBytes()};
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
     * mixin applied; captured from the JVM, never from its jar): two mods' hooks rewrite the boolean the range compare feeds,
     * so an out-of-range pair can still be added. The strict proof (skip the pair) must not hold; the residual one must, on
     * the one update that has the squared-distance compare, with the watcher set found past the hooks (for pass 2's bits).
     */
    static void moddedTracker(File root) throws Exception {
        byte[] bytes = java.nio.file.Files.readAllBytes(new File(root, "mchyper/test/fixture/atm10-tracked-entity.bin").toPath());
        final mchyper.shaded.asm.tree.ClassNode tc = new mchyper.shaded.asm.tree.ClassNode();
        new mchyper.shaded.asm.ClassReader(bytes).accept(tc, mchyper.shaded.asm.ClassReader.SKIP_FRAMES | mchyper.shaded.asm.ClassReader.SKIP_DEBUG);
        // the position type as ATM10 defines it (Bumblezone's setters in it), so the proof follows subtract into its constructor
        final mchyper.shaded.asm.tree.ClassNode vc = new mchyper.shaded.asm.tree.ClassNode();
        new mchyper.shaded.asm.ClassReader(java.nio.file.Files.readAllBytes(new File(root, "mchyper/test/fixture/atm10-vec3.bin").toPath()))
            .accept(vc, mchyper.shaded.asm.ClassReader.SKIP_FRAMES | mchyper.shaded.asm.ClassReader.SKIP_DEBUG);
        mchyper.patch.Sym.Classes classes = new mchyper.patch.Sym.Classes() {
            @Override public mchyper.shaded.asm.tree.ClassNode get(String name) { return tc.name.equals(name) ? tc : vc.name.equals(name) ? vc : null; }
        };
        int proved = 0;
        for (mchyper.shaded.asm.tree.MethodNode m : tc.methods) {
            mchyper.shaded.asm.Type[] at = mchyper.shaded.asm.Type.getArgumentTypes(m.desc);
            if (at.length != 1 || at[0].getSort() != mchyper.shaded.asm.Type.OBJECT || mchyper.shaded.asm.Type.getReturnType(m.desc).getSort() != mchyper.shaded.asm.Type.VOID) continue;
            mchyper.patch.TrackShape.Spec s;
            try {
                s = mchyper.patch.TrackShape.analyze(classes, tc.name, m.name, m.desc);
            } catch (mchyper.patch.Sym.Fail e) {
                continue; // updates without the compare (removePlayer, broadcast...)
            }
            proved++;
            check(s.residual, m.name + " proved without residual mode, but hooks rewrite its range flag: " + s.summary);
            check(s.residualWhy != null && s.residualWhy.startsWith("out-of-range path calls "), "residual for another reason: " + s.residualWhy);
            int k = 0;
            mchyper.shaded.asm.tree.AbstractInsnNode c = null;
            for (mchyper.shaded.asm.tree.AbstractInsnNode p = m.instructions.getFirst(); p != null; p = p.getNext()) if (p.getOpcode() >= 0 && k++ == s.cmpAt) c = p;
            check(c != null && c.getOpcode() == s.cmpOp && s.cmpOp == mchyper.shaded.asm.Opcodes.DCMPG, "compare ordinal " + s.cmpAt + " is not the dcmpg: " + c);
            check(s.seenSet != null && "seenBy".equals(s.seenSet.name) && s.p2fail == null, "watcher set not found past the hooks: " + s.seenSet + " / " + s.p2fail);
            check(s.range != null && s.range.toString().contains("getPlayerViewDistance"), "bound B: " + s.range);
        }
        check(proved == 1, proved + " updates proved, expected updatePlayer only");
    }

    /**
     * The order a modded server loads in: the sweep class is rewritten first (its proof read the tracker's jar bytes), then the
     * tracker is defined with mods' hooks in it. The re-proof on the defined bytes holds in residual mode, and the bytes the JVM
     * gets carry the residual copy: the update instruction for instruction except the compare (pop2, pop2, iconst_1), frames,
     * handlers and line numbers kept, plus the watcher set wrapped where pass 2 can use it.
     */
    static void moddedTrackerDefined(File root) throws Exception {
        byte[] bytes = java.nio.file.Files.readAllBytes(new File(root, "mchyper/test/fixture/atm10-tracked-entity.bin").toPath());
        String name = new mchyper.shaded.asm.ClassReader(bytes).getClassName();
        mchyper.shaded.asm.tree.ClassNode tc = new mchyper.shaded.asm.tree.ClassNode();
        new mchyper.shaded.asm.ClassReader(bytes).accept(tc, 0);
        ClassLoader loader = new java.net.URLClassLoader(new java.net.URL[0], null);
        mchyper.patch.TrackSweep.capture(loader, name, bytes);
        byte[] vec = java.nio.file.Files.readAllBytes(new File(root, "mchyper/test/fixture/atm10-vec3.bin").toPath());
        mchyper.patch.TrackSweep.capture(loader, new mchyper.shaded.asm.ClassReader(vec).getClassName(), vec);
        String update = null, desc = null;
        for (mchyper.shaded.asm.tree.MethodNode m : tc.methods) {
            mchyper.shaded.asm.Type[] at = mchyper.shaded.asm.Type.getArgumentTypes(m.desc);
            if (at.length != 1 || at[0].getSort() != mchyper.shaded.asm.Type.OBJECT || !m.desc.endsWith(")V")) continue;
            try {
                if (mchyper.patch.TrackShape.analyze(mchyper.patch.TrackSweep.classes(loader), name, m.name, m.desc).residual) { update = m.name; desc = m.desc; }
            } catch (mchyper.patch.Sym.Fail e) {
                // not the update
            }
        }
        check(update != null, "no update in the fixture is proved in residual mode");
        int id = mchyper.bridge.Track.register("test.ModdedSweep.move", name, update, desc, "proved on jar bytes (test)");
        String why = mchyper.patch.TrackSweep.reprove(loader, name);
        check(why == null, "the defined tracker was refused: " + why);
        mchyper.bridge.Track.Site s = mchyper.bridge.Track.site(id);
        check(!s.state().startsWith("stock"), "site stock before its first sweep: " + s.state());
        byte[] out = mchyper.patch.TrackSweep.defined(loader, name, bytes);
        check(out != null, "the defined tracker was handed to the JVM unchanged");
        mchyper.shaded.asm.tree.ClassNode oc = new mchyper.shaded.asm.tree.ClassNode();
        new mchyper.shaded.asm.ClassReader(out).accept(oc, 0);
        mchyper.shaded.asm.tree.MethodNode orig = mchyper.patch.Sym.find(tc, update, desc), far = mchyper.patch.Sym.find(oc, mchyper.patch.TrackShape.FAR, desc);
        check(far != null, "no " + mchyper.patch.TrackShape.FAR + desc + " in the defined bytes");
        List<String> a = listing(orig), b = listing(far);
        int diff = 0;
        for (int i = 0, j = 0; i < a.size() || j < b.size(); i++, j++) {
            if (i < a.size() && j < b.size() && a.get(i).equals(b.get(j))) continue;
            // the one change: dcmpg -> pop2, pop2, iconst_1
            check(diff++ == 0 && a.get(i).equals("op " + mchyper.shaded.asm.Opcodes.DCMPG) && b.get(j).equals("op " + mchyper.shaded.asm.Opcodes.POP2)
                && b.get(j + 1).equals("op " + mchyper.shaded.asm.Opcodes.POP2) && b.get(j + 2).equals("op " + mchyper.shaded.asm.Opcodes.ICONST_1),
                "residual copy differs at " + i + ": " + a.subList(i, Math.min(i + 3, a.size())) + " vs " + b.subList(j, Math.min(j + 3, b.size())));
            j += 2;
        }
        check(diff == 1, "residual copy has " + diff + " changes, expected exactly the compare");
        check(far.tryCatchBlocks.size() == orig.tryCatchBlocks.size(), "handlers not copied");
        // and the original update is untouched
        check(listing(mchyper.patch.Sym.find(oc, update, desc)).equals(a), "the stock update changed");
    }

    /** Real instructions and frames of a method, with labels as their position, for comparing a copy with its source. */
    static List<String> listing(mchyper.shaded.asm.tree.MethodNode m) {
        Map<mchyper.shaded.asm.tree.LabelNode, Integer> at = new HashMap<mchyper.shaded.asm.tree.LabelNode, Integer>();
        int k = 0;
        for (mchyper.shaded.asm.tree.AbstractInsnNode p = m.instructions.getFirst(); p != null; p = p.getNext()) if (p instanceof mchyper.shaded.asm.tree.LabelNode) at.put((mchyper.shaded.asm.tree.LabelNode) p, k++);
        List<String> out = new ArrayList<String>();
        for (mchyper.shaded.asm.tree.AbstractInsnNode p = m.instructions.getFirst(); p != null; p = p.getNext()) {
            if (p instanceof mchyper.shaded.asm.tree.FrameNode) { out.add("frame " + ((mchyper.shaded.asm.tree.FrameNode) p).type + " " + ((mchyper.shaded.asm.tree.FrameNode) p).local + " " + ((mchyper.shaded.asm.tree.FrameNode) p).stack); continue; }
            if (p.getOpcode() < 0) continue;
            StringBuilder sb = new StringBuilder("op " + p.getOpcode());
            if (p instanceof mchyper.shaded.asm.tree.JumpInsnNode) sb.append(" -> L").append(at.get(((mchyper.shaded.asm.tree.JumpInsnNode) p).label));
            if (p instanceof mchyper.shaded.asm.tree.MethodInsnNode) { mchyper.shaded.asm.tree.MethodInsnNode mi = (mchyper.shaded.asm.tree.MethodInsnNode) p; sb.append(' ').append(mi.owner).append('.').append(mi.name).append(mi.desc); }
            if (p instanceof mchyper.shaded.asm.tree.FieldInsnNode) { mchyper.shaded.asm.tree.FieldInsnNode fi = (mchyper.shaded.asm.tree.FieldInsnNode) p; sb.append(' ').append(fi.owner).append('.').append(fi.name); }
            if (p instanceof mchyper.shaded.asm.tree.VarInsnNode) sb.append(" v").append(((mchyper.shaded.asm.tree.VarInsnNode) p).var);
            if (p instanceof mchyper.shaded.asm.tree.IntInsnNode) sb.append(" #").append(((mchyper.shaded.asm.tree.IntInsnNode) p).operand);
            if (p instanceof mchyper.shaded.asm.tree.LdcInsnNode) sb.append(" ldc ").append(((mchyper.shaded.asm.tree.LdcInsnNode) p).cst);
            out.add(sb.toString());
        }
        return out;
    }

    /** Bumblezone's accessors make 1.21.1's Vec3 x/y/z non-final at run time (seen in ATM10's defined Vec3); this shape. */
    static final class MutablePos { public double x, y, z; }

    static void mutablePosition() {
        check(mchyper.patch.TrackSweep.finalField(mchyper.test.fixture.TrackPos.class, "x"), "TrackPos.x is final");
        check(!mchyper.patch.TrackSweep.finalField(MutablePos.class, "x"), "a non-final coordinate passed as final");
        check(!mchyper.patch.TrackSweep.finalField(MutablePos.class, "w"), "a missing field passed as final");
    }

    static final String MUT = "mchyper/test/fixture/MutPos";

    static void observe(File root, String... names) throws IOException {
        for (String n : names) mchyper.patch.Writes.observe("mchyper/test/fixture/" + n, classBytes(root, "mchyper/test/fixture/" + n));
    }

    static Object storeField(String f) throws Exception {
        java.lang.reflect.Field x = mchyper.bridge.TrackStore.class.getDeclaredField(f);
        x.setAccessible(true);
        return x.get(null);
    }

    /** A do-nothing TrackOps, enough to start the store (the hooks under test never call it). */
    static mchyper.bridge.TrackOps stubOps() {
        return (mchyper.bridge.TrackOps) java.lang.reflect.Proxy.newProxyInstance(Tests.class.getClassLoader(), new Class<?>[] {mchyper.bridge.TrackOps.class},
            (proxy, m, args) -> m.getReturnType() == boolean.class ? Boolean.FALSE : m.getReturnType() == double.class ? 0.0 : m.getReturnType() == int.class ? 0 : null);
    }

    static void writeIndex(File root) throws Exception {
        mchyper.patch.Writes.start();
        mchyper.patch.Writes.testReset();
        observe(root, "MutPos", "MutPosReader");
        check(foreign("x") == null && foreign("z") == null, "a reader or the class itself counted as a writer: " + foreign("x") + " / " + foreign("z"));
        observe(root, "MutPosUser", "MutPosSub");
        check(foreign("x") != null && foreign("x").contains("MutPosUser") && !foreign("x").contains("MutPosReader"), "x writers: " + foreign("x"));
        check(foreign("z") != null && foreign("z").contains("MutPosSub"), "a subclass's write of the inherited z was missed: " + foreign("z"));
        check(foreign("y") == null, "y has no foreign writer: " + foreign("y"));
        // armed on MutPos: a writer defined from now on stops the store before it runs
        mchyper.patch.Writes.testReset();
        observe(root, "MutPos");
        mchyper.bridge.TrackStore.testReset();
        mchyper.bridge.TrackStore.start(stubOps(), Thread.currentThread(), null, null, true);
        java.lang.reflect.Method watch = mchyper.patch.Writes.class.getDeclaredMethod("watch", String.class, String[].class);
        watch.setAccessible(true);
        watch.invoke(null, MUT, new String[] {"x", "z"});
        observe(root, "MutPosReader");
        check(storeField("stopped") == null, "a reader stopped the store: " + storeField("stopped"));
        observe(root, "MutPosUser");
        check(storeField("stopped") != null && String.valueOf(storeField("stopped")).contains("MutPosUser"), "a writer defined after arming did not stop the store: " + storeField("stopped"));
        mchyper.bridge.TrackStore.testReset();
        mchyper.patch.Writes.testReset();
    }

    static String foreign(String f) throws Exception {
        java.lang.reflect.Method m = mchyper.patch.Writes.class.getDeclaredMethod("foreignWriters", String.class, String.class);
        m.setAccessible(true);
        return (String) m.invoke(null, MUT, f);
    }

    static void inPlaceBarrier(File root) throws Exception {
        if (mchyper.patch.TrackPass2.inst == null) throw new AssertionError("needs the test agent (bun agent/build.ts test runs with it)");
        mchyper.patch.Writes.start();
        mchyper.patch.Writes.testReset();
        observe(root, "MutPos", "MutPosReader");
        mchyper.patch.TrackShape.Spec s = new mchyper.patch.TrackShape.Spec();
        s.fxOwner = MUT; s.fx = "x"; s.fz = "z";
        mchyper.test.fixture.MutPos before = new mchyper.test.fixture.MutPos(1, 2, 3); // loaded before the barrier, as Vec3 is
        String r = mchyper.patch.TrackPass2.inPlace(s, mchyper.test.fixture.MutPos.class);
        check(r.startsWith("2 in-place write(s)") && r.contains("(2 constructor store(s)"), "barrier: " + r);
        mchyper.bridge.TrackStore.testReset();
        mchyper.bridge.TrackStore.start(stubOps(), Thread.currentThread(), null, null, true);
        new mchyper.test.fixture.MutPos(4, 5, 6);
        check(!(Boolean) storeField("dirty"), "a constructor marked the store dirty");
        before.setX(9);
        check((Boolean) storeField("dirty") && ((Long) storeField("inPlaceWrites")) == 1, "an in-place write was not seen");
        check(before.x == 9, "the write itself was lost");
        // a foreign writer known when arming refuses
        observe(root, "MutPosUser");
        String refused = null;
        try {
            mchyper.patch.TrackPass2.inPlace(s, mchyper.test.fixture.MutPos.class);
        } catch (Exception e) {
            refused = e.getMessage();
        }
        check(refused != null && refused.contains("MutPosUser"), "a foreign writer did not refuse: " + refused);
        mchyper.bridge.TrackStore.testReset();
        mchyper.patch.Writes.testReset();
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
            if (!name.startsWith("mchyper.test.fixture.TrackWorld") && !name.startsWith("mchyper.test.fixture.TrackHookWorld")
                && !name.startsWith("mchyper.test.fixture.TrackDecoy")) return super.loadClass(name, resolve);
            synchronized (getClassLoadingLock(name)) {
                Class<?> c = findLoadedClass(name);
                if (c != null) return c;
                try {
                    byte[] b = java.nio.file.Files.readAllBytes(new File(root, name.replace('.', '/') + ".class").toPath());
                    String in = name.replace('.', '/');
                    if (patch) {
                        if (mchyper.patch.TrackSweep.wanted(in)) { // as the agent does when a tracker class is defined
                            mchyper.patch.TrackSweep.capture(this, in, b);
                            String why = mchyper.patch.TrackSweep.reprove(this, in);
                            if (why != null) rejected.add(why);
                            else {
                                byte[] w = mchyper.patch.TrackSweep.defined(this, in, b);
                                if (w != null) b = w;
                            }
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
        final boolean hooks;

        @SuppressWarnings("unchecked")
        World(ClassLoader l, boolean hooks) throws Exception {
            this.hooks = hooks;
            Class<?> c = Class.forName(hooks ? "mchyper.test.fixture.TrackHookWorld" : "mchyper.test.fixture.TrackWorld", true, l);
            w = c.getConstructor().newInstance();
            track = c.getMethod("track", mchyper.test.fixture.TrackMob.class, int.class);
            move = c.getMethod("move", mchyper.test.fixture.TrackMob.class);
            seen = c.getMethod("seen", mchyper.test.fixture.TrackMob.class);
            events = (List<String>) c.getField("events").get(w);
        }

        Object field(String f) throws Exception { return w.getClass().getField(f).get(w); }
        @SuppressWarnings("unchecked") List<mchyper.test.fixture.TrackPos> frames() throws Exception { return (List<mchyper.test.fixture.TrackPos>) field("frames"); }
        @SuppressWarnings("unchecked") Map<mchyper.test.fixture.TrackMob, mchyper.test.fixture.TrackPos> cameras() throws Exception { return (Map<mchyper.test.fixture.TrackMob, mchyper.test.fixture.TrackPos>) field("cameras"); }
        @SuppressWarnings("unchecked") Set<Integer> always() throws Exception { return (Set<Integer>) field("always"); }
        String hookLog() throws Exception { return hooks ? field("hookCalls") + " calls, hash " + field("hookHash") : ""; }
    }

    static void tracking(File root, String faultKind, boolean pass2, boolean hooks) throws Exception {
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
            World stock = new World(stockL, hooks), patched = new World(patchL, hooks);
            String worldName = hooks ? "mchyper.test.fixture.TrackHookWorld" : "mchyper.test.fixture.TrackWorld";
            check(patchL.rewritten.contains(worldName), worldName + ".move not rewritten; rejected: " + patchL.rejected);
            // the decoy's range compare can run twice (a retry loop): it must stay stock, with the reason recorded
            Class.forName("mchyper.test.fixture.TrackDecoy", true, patchL);
            check(!patchL.rewritten.contains("mchyper.test.fixture.TrackDecoy"), "decoy whose range compare can run twice was rewritten");
            check(patchL.rejected.toString().contains("backward jump reaches the range compare"), "decoy rejected for the wrong reason: " + patchL.rejected);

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
            if (hooks) for (World w : new World[] {stock, patched}) {
                // a few watched spots, a few always-tracked entities: far pairs the hooks keep tracked
                Random h = new Random(5);
                for (int i = 0; i < 3; i++) w.frames().add(new mchyper.test.fixture.TrackPos(h.nextDouble() * 800 - 400, 64, h.nextDouble() * 800 - 400));
                for (int i = 0; i < 6; i++) w.always().add(h.nextInt(600));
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
                if (hooks && r.nextInt(10) == 0) {
                    // a player mounts a camera somewhere far, or leaves it
                    mchyper.test.fixture.TrackMob p = players.get(r.nextInt(players.size()));
                    mchyper.test.fixture.TrackPos cam = r.nextBoolean() ? new mchyper.test.fixture.TrackPos(r.nextDouble() * 900 - 450, 64, r.nextDouble() * 900 - 450) : null;
                    for (World w : new World[] {stock, patched}) { if (cam == null) w.cameras().remove(p); else w.cameras().put(p, cam); }
                }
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
                check(stock.hookLog().equals(patched.hookLog()), "tick " + t + ": hooks ran differently: stock " + stock.hookLog() + ", patched " + patched.hookLog());
            }
            check(stock.events.size() > 500, "scenario too quiet: " + stock.events.size() + " events");
            mchyper.bridge.Track.Site s = mchyper.bridge.Track.site(mchyper.bridge.Track.sites() - 1);
            check(s.pass2() == pass2, "pass 2 " + (pass2 ? "not armed: " : "armed when off: ") + s.pass2State());
            check(s.residual() == hooks, "residual mode " + s.residual() + " on " + worldName + ": " + s.detail());
            if (hooks && !fault) {
                check(s.residualPairs() > s.masks() * 300, "few pairs ran the residual copy: " + s.residualPairs() + " over " + s.masks() + " sweeps");
                // far pairs the hooks keep tracked: an always-tracked entity is added for every player wherever they are
                Set<String> adds = new HashSet<String>(stock.events);
                int everywhere = 0;
                for (int a : stock.always()) {
                    int n = 0;
                    for (mchyper.test.fixture.TrackMob p : players) if (p.id != a && adds.contains("+" + a + "/" + p.id)) n++;
                    if (n >= players.size() - 1) everywhere++;
                }
                check(everywhere > 0, "no always-tracked entity was added for every player: the hooks never added a far pair");
            }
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

    // ---- Server Map F1 (IndexedArrayList / IndexedLinkedList / F1Patch) ----

    static final class EqualsOnlyKey {
        final int v;
        EqualsOnlyKey(int v) { this.v = v; }
        @Override public boolean equals(Object o) { return o instanceof EqualsOnlyKey && ((EqualsOnlyKey) o).v == v; }
        // intentionally omits hashCode()
    }

    static final class MutableKey {
        int v;
        MutableKey(int v) { this.v = v; }
        @Override public boolean equals(Object o) { return o instanceof MutableKey && ((MutableKey) o).v == v; }
        @Override public int hashCode() { return v; }
    }

    static void pins(File root) throws Exception {
        final String name = "mchyper/test/fixture/Rule", desc = "()Ljava/lang/String;";
        // the game's own copy, and the same with so many constants before it that the method's no longer fits the short form
        final byte[] own = named(name, 0), grown = named(name, 300);
        ClassLoader game = new ClassLoader(null) { @Override public InputStream getResourceAsStream(String n) { return n.equals(name + ".class") ? new ByteArrayInputStream(own) : null; } };
        Method m = Class.forName("mchyper.patch.Hooks").getDeclaredMethod("pinned", ClassLoader.class, byte[].class, String.class, String.class, String.class, String.class);
        m.setAccessible(true);
        String pin = mchyper.map.ShapeHash.ofMethod(own, "says", desc);
        check(!pin.equals(mchyper.map.ShapeHash.ofMethod(grown, "says", desc)), "the grown class writes its constant the same way");
        check(m.invoke(null, game, own, name, "says", desc, pin).equals(""), "the pinned code itself");
        check(m.invoke(null, game, grown, name, "says", desc, pin).equals(""), "the pinned code in a longer class");
        check(!m.invoke(null, game, own, name, "says", desc, "0123456789abcdef").equals(""), "another version's own code was accepted");
        check(!m.invoke(null, game, grown, name, "says", desc, "0123456789abcdef").equals(""), "another version's own code in a longer class was accepted");
        check(!m.invoke(null, game, own, name, "gone", desc, pin).equals(""), "a missing method was accepted");
    }

    /** {@code public static String says() { return "the answer"; }}, with so many other constants before that one. */
    private static byte[] named(String name, int before) throws IOException {
        ByteArrayOutputStream b = new ByteArrayOutputStream();
        DataOutputStream o = new DataOutputStream(b);
        String[] text = { name, "java/lang/Object", "says", "()Ljava/lang/String;", "Code", "the answer" };
        int answer = 10 + before;
        o.writeInt(0xCAFEBABE);
        o.writeInt(52);
        o.writeShort(answer + 1);
        for (int i = 0; i < 6; i++) { o.writeByte(1); o.writeUTF(text[i]); }                     // 1 to 6
        for (int i = 0; i < 2; i++) { o.writeByte(7); o.writeShort(1 + i); }                       // 7 this, 8 its parent
        for (int i = 9; i < answer; i++) { o.writeByte(3); o.writeInt(i); }
        o.writeByte(8);
        o.writeShort(6);
        for (int v : new int[] { 0x21, 7, 8, 0, 0, 1, 9, 3, 4, 1, 5 }) o.writeShort(v);
        boolean wide = answer > 255;
        int code = wide ? 4 : 3;
        o.writeInt(12 + code);
        o.writeShort(1);
        o.writeShort(0);
        o.writeInt(code);
        if (wide) { o.writeByte(19); o.writeShort(answer); } else { o.writeByte(18); o.writeByte(answer); }
        o.writeByte(176);
        o.writeShort(0);
        o.writeShort(0);
        o.writeShort(0);
        return b.toByteArray();
    }

    static void onlyRules(File root) throws Exception {
        final String name = "mchyper.test.fixture.Rule";
        byte[] in = java.nio.file.Files.readAllBytes(new File(root, name.replace('.', '/') + ".class").toPath());
        check(mchyper.bridge.Classes.may(mchyper.bridge.Classes.facts(in), mchyper.bridge.Classes.RULES), "the class is not seen to make rules");
        final byte[] out = new mchyper.patch.FleePatch().apply(Tests.class.getClassLoader(), name.replace('.', '/'), in).bytes;
        ClassLoader own = new ClassLoader(Tests.class.getClassLoader()) {
            @Override protected Class<?> loadClass(String n, boolean link) throws ClassNotFoundException {
                Class<?> c = findLoadedClass(n);
                return c != null ? c : n.equals(name) ? defineClass(n, out, 0, out.length) : super.loadClass(n, link);
            }
        };
        Class<?> c = own.loadClass(name), vec = mchyper.test.fixture.Vec.class;
        Object[][] made = { {"plain", c.getMethod("plain").invoke(null), vec}, {"also", c.getMethod("also", long.class, boolean.class).invoke(null, 2L, true), vec}, {"not", c.getMethod("not").invoke(null), null},
            {"or", c.getMethod("or", boolean.class).invoke(null, true), null}, {"other", c.getMethod("other", Object.class).invoke(null, "x"), null}, {"later", c.getMethod("later", boolean.class).invoke(null, true), null},
            {"either", c.getMethod("either").invoke(null), null} };
        for (Object[] m : made) check(mchyper.bridge.Rules.only(m[1]) == m[2], m[0] + " is known as " + mchyper.bridge.Rules.only(m[1]));
        @SuppressWarnings("unchecked") java.util.function.Predicate<Object> plain = (java.util.function.Predicate<Object>) made[0][1];
        check(!plain.test("x"), "the rule itself still answers");
    }

    static void quietStreams(File root) throws Exception {
        final String name = "mchyper.test.fixture.Pipes";
        byte[] in = java.nio.file.Files.readAllBytes(new File(root, name.replace('.', '/') + ".class").toPath());
        check(mchyper.bridge.Classes.may(mchyper.bridge.Classes.facts(in), mchyper.bridge.Classes.STREAMS), "the class is not seen to use streams");
        mchyper.patch.ZipSwap.Result done = new mchyper.patch.StreamPatch().apply(Tests.class.getClassLoader(), name.replace('.', '/'), in);
        check(done != null && done.detail.startsWith("5 "), "five of the nine may answer at once: " + done.detail);
        final byte[] out = done.bytes;
        ClassLoader own = new ClassLoader(Tests.class.getClassLoader()) {
            @Override protected Class<?> loadClass(String n, boolean link) throws ClassNotFoundException {
                Class<?> c = findLoadedClass(n);
                return c != null ? c : n.equals(name) ? defineClass(n, out, 0, out.length) : super.loadClass(n, link);
            }
        };
        Object fast = own.loadClass(name).getConstructor(int.class).newInstance(1);
        mchyper.test.fixture.Pipes stock = new mchyper.test.fixture.Pipes(1);
        java.lang.reflect.Method all = fast.getClass().getMethod("all", List.class);
        for (int kind = 0; kind < 6; kind++) for (Integer[] of : new Integer[][] { {}, {1}, {3, 0, 2, 2} }) {
            String want = stock.all(list(kind, of)), got = (String) all.invoke(fast, list(kind, of));
            check(want.equals(got), "kind " + kind + " of " + of.length + ": " + got + ", the JDK says " + want);
        }
    }

    private static List<Integer> list(int kind, Integer[] of) {
        List<Integer> l = new ArrayList<Integer>(Arrays.asList(of));
        switch (kind) {
            case 0: return l;
            case 1: return new LinkedList<Integer>(l);
            case 2: return Collections.unmodifiableList(l);
            case 3: return Arrays.asList(of);
            case 4: return of.length == 0 ? Collections.<Integer>emptyList() : l;
            default: return new ArrayList<Integer>(l) { };
        }
    }

    static void biomeList() {
        List<Object> from = new ArrayList<Object>(Arrays.<Object>asList("b", "a", "b", null, "c", "a"));
        for (int turn = 0; turn < 300; turn++) {
            if (turn % 50 == 20) from.add(turn);
            if (turn % 50 == 30) from.set(1, new String("b")); // equal, not the same
            if (turn % 50 == 40) Collections.reverse(from);
            List<Object> got = mchyper.bridge.Asks.distinct(from), want = from.stream().distinct().collect(java.util.stream.Collectors.toList());
            check(got.equals(want), "turn " + turn + ": " + got + ", the JDK says " + want);
            got.clear();
        }
        check(mchyper.bridge.Asks.KINDS.mismatches() == 0, "a kept list was wrong");
    }

    static void hugePages() throws Exception {
        String said = mchyper.bridge.Pages.start();
        mchyper.bridge.Pages.again();
        mchyper.bridge.Pages.again();
        if (!mchyper.bridge.NativeLib.loaded() || said.startsWith("off: switched off") || said.startsWith("off: this system")) { check(mchyper.bridge.Pages.status().equals("off"), said); return; }
        check(said.startsWith("on: asked for ") && Integer.parseInt(said.split(" ")[3]) >= Runtime.getRuntime().totalMemory() >> 21, said + ", heap " + (Runtime.getRuntime().totalMemory() >> 20));
        long asked = 0;
        BufferedReader r = new BufferedReader(new FileReader("/proc/self/smaps"));
        String head = "", l;
        long kb = 0;
        while ((l = r.readLine()) != null) {
            if (l.matches("[0-9a-f]+-[0-9a-f]+ .*")) head = l;
            else if (l.startsWith("Size:")) kb = Long.parseLong(l.replaceAll("[^0-9]", ""));
            else if (l.startsWith("VmFlags:") && l.contains(" hg")) asked += kb;
        }
        r.close();
        check(asked >> 10 >= Runtime.getRuntime().totalMemory() >> 21, "Linux shows " + (asked >> 10) + " MB asked for");
    }

    static void f1Parity() throws Exception {
        Shadow.testReset("f1:test-arr");
        Shadow.testReset("f1:test-lnk");
        Shadow.testSampling(200, 8);
        try {
            ArrayList<String> stockA = new ArrayList<String>();
            mchyper.bridge.IndexedArrayList<String> fastA = new mchyper.bridge.IndexedArrayList<String>("f1:test-arr");
            LinkedList<String> stockL = new LinkedList<String>();
            mchyper.bridge.IndexedLinkedList<String> fastL = new mchyper.bridge.IndexedLinkedList<String>("f1:test-lnk");
            Random r = new Random(42);
            String[] pool = new String[40];
            for (int i = 0; i < pool.length - 1; i++) pool[i] = "k" + i;
            pool[pool.length - 1] = null; // exercise null handling too

            for (int step = 0; step < 3000; step++) {
                String v = pool[r.nextInt(pool.length)];
                int op = r.nextInt(14);
                switch (op) {
                    case 0: case 1: case 2:
                        stockA.add(v); fastA.add(v);
                        stockL.add(v); fastL.add(v);
                        break;
                    case 3:
                        int idx = stockA.isEmpty() ? 0 : r.nextInt(stockA.size() + 1);
                        stockA.add(idx, v); fastA.add(idx, v);
                        stockL.add(idx, v); fastL.add(idx, v);
                        break;
                    case 4:
                        stockL.addFirst(v); fastL.addFirst(v);
                        stockA.add(0, v); fastA.add(0, v);
                        break;
                    case 5:
                        if (!stockA.isEmpty()) {
                            int i = r.nextInt(stockA.size());
                            check(Objects.equals(stockA.set(i, v), fastA.set(i, v)), "arr set");
                            check(Objects.equals(stockL.set(i, v), fastL.set(i, v)), "lnk set");
                        }
                        break;
                    case 6:
                        if (!stockA.isEmpty()) {
                            int i = r.nextInt(stockA.size());
                            check(Objects.equals(stockA.remove(i), fastA.remove(i)), "arr remove(i)");
                            check(Objects.equals(stockL.remove(i), fastL.remove(i)), "lnk remove(i)");
                        }
                        break;
                    case 7:
                        check(stockA.remove(v) == fastA.remove(v), "arr remove(o)");
                        check(stockL.remove(v) == fastL.remove(v), "lnk remove(o)");
                        break;
                    case 8:
                        check(Objects.equals(stockL.poll(), fastL.poll()), "lnk poll");
                        if (!stockA.isEmpty()) { stockA.remove(0); fastA.remove(0); }
                        break;
                    case 9:
                        if (stockA.size() > 60) {
                            List<String> rm = Arrays.asList(pool[0], pool[1], null);
                            check(stockA.removeAll(rm) == fastA.removeAll(rm), "arr removeAll");
                            check(stockL.removeAll(rm) == fastL.removeAll(rm), "lnk removeAll");
                        }
                        break;
                    case 10:
                        if (stockA.size() > 5) {
                            Iterator<String> ia = stockA.iterator(), fa = fastA.iterator();
                            Iterator<String> il = stockL.iterator(), fl = fastL.iterator();
                            ia.next(); fa.next(); ia.remove(); fa.remove();
                            il.next(); fl.next(); il.remove(); fl.remove();
                        }
                        break;
                    case 11:
                        if (stockA.size() > 4) {
                            ListIterator<String> lia = stockA.listIterator(1), lfa = fastA.listIterator(1);
                            lia.next(); lfa.next(); lia.set(v); lfa.set(v); lia.add("extra"); lfa.add("extra");
                            ListIterator<String> lil = stockL.listIterator(1), lfl = fastL.listIterator(1);
                            lil.next(); lfl.next(); lil.set(v); lfl.set(v); lil.add("extra"); lfl.add("extra");
                        }
                        break;
                    case 12:
                        if (step % 500 == 0) {
                            @SuppressWarnings("unchecked") ArrayList<String> ca = (ArrayList<String>) fastA.clone();
                            @SuppressWarnings("unchecked") LinkedList<String> cl = (LinkedList<String>) fastL.clone();
                            check(ca.equals(stockA), "arr clone eq");
                            check(cl.equals(stockL), "lnk clone eq");
                            ca.add("clone-only");
                            cl.add("clone-only");
                            check(!fastA.contains("clone-only"), "arr clone isolated");
                            check(!fastL.contains("clone-only"), "lnk clone isolated");
                        }
                        break;
                    default:
                        if (stockA.size() > 120) {
                            stockA.clear(); fastA.clear();
                            stockL.clear(); fastL.clear();
                        }
                        break;
                }
                for (int q = 0; q < 3; q++) {
                    String probe = pool[r.nextInt(pool.length)];
                    check(stockA.contains(probe) == fastA.contains(probe), "arr contains " + probe);
                    check(stockL.contains(probe) == fastL.contains(probe), "lnk contains " + probe);
                    check(stockA.indexOf(probe) == fastA.indexOf(probe), "arr indexOf " + probe);
                    check(stockL.indexOf(probe) == fastL.indexOf(probe), "lnk indexOf " + probe);
                    check(stockA.lastIndexOf(probe) == fastA.lastIndexOf(probe), "arr lastIndexOf " + probe);
                    check(stockL.lastIndexOf(probe) == fastL.lastIndexOf(probe), "lnk lastIndexOf " + probe);
                }
            }
            check(stockA.equals(fastA), "arr final equals");
            check(stockL.equals(fastL), "lnk final equals");
            Shadow sa = Shadow.get("f1:test-arr"), sl = Shadow.get("f1:test-lnk");
            check(sa != null && sa.mismatches() == 0 && !sa.disabled(), "arr shadow clean: " + Shadow.report());
            check(sl != null && sl.mismatches() == 0 && !sl.disabled(), "lnk shadow clean: " + Shadow.report());
        } finally {
            Shadow.testSampling(1000, 64);
        }
    }

    static void f1UnsafeFailClosed() {
        Shadow.testReset("f1:unsafe");
        mchyper.bridge.IndexedArrayList<EqualsOnlyKey> eqOnly = new mchyper.bridge.IndexedArrayList<EqualsOnlyKey>("f1:unsafe");
        for (int i = 0; i < 30; i++) eqOnly.add(new EqualsOnlyKey(i));
        // Even though EqualsOnlyKey violates hashCode, fail-closed drops the index and matches stock exactly.
        check(eqOnly.contains(new EqualsOnlyKey(15)), "equals-only must still match by value");
        check(!eqOnly.contains(new EqualsOnlyKey(999)), "equals-only absent");

        // In-place hashCode mutation while inside the list:
        mchyper.bridge.IndexedArrayList<MutableKey> mut = new mchyper.bridge.IndexedArrayList<MutableKey>("f1:unsafe");
        MutableKey target = new MutableKey(10);
        for (int i = 0; i < 30; i++) mut.add(i == 10 ? target : new MutableKey(i));
        check(mut.contains(new MutableKey(10)), "before mutation");
        target.v = 777; // mutates hashCode in place
        mut.remove(10); // detects missing hash entry -> drops index cleanly
        check(!mut.contains(new MutableKey(777)), "removed after mutation");
        check(mut.contains(new MutableKey(25)), "other elements still match");
    }

    static void f1FaultCaught() {
        Shadow.testReset("f1:fault-test");
        Shadow.testSampling(10, 1);
        Bridge.testF1Fault(true);
        try {
            mchyper.bridge.IndexedArrayList<String> list = new mchyper.bridge.IndexedArrayList<String>("f1:fault-test");
            for (int i = 0; i < 32; i++) list.add("item-" + i);
            // Fault flips the fast answer; shadow catches it and returns the true stock answer!
            check(list.contains("item-10"), "shadow must return stock true despite fault");
            Shadow sh = Shadow.get("f1:fault-test");
            check(sh != null && sh.disabled() && sh.mismatches() == 1, "fault must disable f1 patch: " + Shadow.report());
            // Subsequent calls go straight to stock cleanly
            check(list.contains("item-20"), "post-disable true");
            check(!list.contains("missing"), "post-disable false");
        } finally {
            Bridge.testF1Fault(false);
            Shadow.testSampling(1000, 64);
        }
    }

    static void f1PatchRewrite(File classes) throws Exception {
        byte[] raw = java.nio.file.Files.readAllBytes(new File(classes, "mchyper/test/fixture/F1Fixture.class").toPath());
        String walkHash = mchyper.map.ShapeHash.ofMethod(raw, "walk", "(I)Ljava/util/List;");
        String clsHash = mchyper.map.ShapeHash.ofMethod(raw, "listClasses", "()Ljava/lang/String;");
        check(walkHash != null && walkHash.length() == 16, "walk shapeHash: " + walkHash);
        check(clsHash != null && clsHash.length() == 16, "listClasses shapeHash: " + clsHash);

        // Locate exact NEW pcs in F1Fixture.walk and F1Fixture.listClasses via bytecode scan
        int walkArrPc = 0, walkLnkPc = 8, clsArrPc = 0, clsLnkPc = 8;
        List<mchyper.map.ServerMap.Entry> entries = new ArrayList<mchyper.map.ServerMap.Entry>();
        entries.add(new mchyper.map.ServerMap.Entry("f1:fixture:walk:arr", "proven", "F1", "F1-indexed-list", "ArrayList",
            null, "fixture", "mchyper/test/fixture/F1Fixture", "walk", "(I)Ljava/util/List;", walkArrPc, walkHash));
        entries.add(new mchyper.map.ServerMap.Entry("f1:fixture:walk:lnk", "proven", "F1", "F1-indexed-list", "LinkedList",
            null, "fixture", "mchyper/test/fixture/F1Fixture", "walk", "(I)Ljava/util/List;", walkLnkPc, walkHash));
        entries.add(new mchyper.map.ServerMap.Entry("f1:fixture:cls:arr", "proven", "F1", "F1-indexed-list", "ArrayList",
            null, "fixture", "mchyper/test/fixture/F1Fixture", "listClasses", "()Ljava/lang/String;", clsArrPc, clsHash));
        entries.add(new mchyper.map.ServerMap.Entry("f1:fixture:cls:lnk", "proven", "F1", "F1-indexed-list", "LinkedList",
            null, "fixture", "mchyper/test/fixture/F1Fixture", "listClasses", "()Ljava/lang/String;", clsLnkPc, clsHash));

        mchyper.map.F1Patch.Outcome out = mchyper.map.F1Patch.apply(raw, entries);
        check(out.bytes != null, "F1Patch produced null bytes; skipped=" + out.skipped);
        check(out.applied.size() == 4 && out.skipped.isEmpty(), "expected 4 applied, got applied=" + out.applied + " skipped=" + out.skipped);

        final byte[] patchedBytes = out.bytes;
        ClassLoader cl = new ClassLoader(Tests.class.getClassLoader()) {
            @Override protected Class<?> loadClass(String name, boolean resolve) throws ClassNotFoundException {
                if ("mchyper.test.fixture.F1Fixture".equals(name)) {
                    Class<?> c = findLoadedClass(name);
                    if (c == null) c = defineClass(name, patchedBytes, 0, patchedBytes.length);
                    return c;
                }
                return super.loadClass(name, resolve);
            }
        };
        Class<?> patched = cl.loadClass("mchyper.test.fixture.F1Fixture");
        String names = (String) patched.getMethod("listClasses").invoke(null);
        check("mchyper.bridge.IndexedArrayList|mchyper.bridge.IndexedLinkedList".equals(names), "expected indexed list classes, got " + names);

        Object stockRes = mchyper.test.fixture.F1Fixture.walk(500);
        Object patchedRes = patched.getMethod("walk", int.class).invoke(null, Integer.valueOf(500));
        check(stockRes.equals(patchedRes), "patched walk(500) must equal stock exactly");
        check("mchyper.bridge.IndexedArrayList".equals(patchedRes.getClass().getName()), "returned list is IndexedArrayList");
    }

    static void f1PatchShapeMismatch(File classes) throws Exception {
        byte[] raw = java.nio.file.Files.readAllBytes(new File(classes, "mchyper/test/fixture/F1Fixture.class").toPath());
        List<mchyper.map.ServerMap.Entry> entries = Collections.singletonList(
            new mchyper.map.ServerMap.Entry("f1:fixture:bad", "proven", "F1", "F1-indexed-list", "ArrayList",
                null, "fixture", "mchyper/test/fixture/F1Fixture", "walk", "(I)Ljava/util/List;", 0, "0000000000000000"));
        mchyper.map.F1Patch.Outcome out = mchyper.map.F1Patch.apply(raw, entries);
        check(out.bytes == null, "mismatched shapeHash must fail closed (null bytes)");
        check(out.applied.isEmpty() && out.skipped.size() == 1 && out.skipped.get(0).contains("shapeHash mismatch"), "expected shapeHash skip: " + out.skipped);
    }

    static void f1ServerMapLoad(File classes) throws Exception {
        byte[] raw = java.nio.file.Files.readAllBytes(new File(classes, "mchyper/test/fixture/F1Fixture.class").toPath());
        String walkHash = mchyper.map.ShapeHash.ofMethod(raw, "walk", "(I)Ljava/util/List;");
        File tmp = File.createTempFile("mchyper-map-", ".jsonl");
        tmp.deleteOnExit();
        String row1 = "{\"status\":\"proven\",\"finder\":\"F1\",\"jar\":{\"sha256\":\"deadbeef\",\"modId\":\"fixture\"},\"where\":{\"class\":\"mchyper/test/fixture/F1Fixture\",\"method\":\"walk\"},\"fix\":{\"family\":\"F1-indexed-list\",\"kind\":\"ArrayList\",\"allocs\":[{\"kind\":\"ArrayList\",\"class\":\"mchyper/test/fixture/F1Fixture\",\"method\":\"walk\",\"desc\":\"(I)Ljava/util/List;\",\"pc\":0,\"shapeHash\":\"" + walkHash + "\"},{\"kind\":\"LinkedList\",\"class\":\"mchyper/test/fixture/F1Fixture\",\"method\":\"walk\",\"desc\":\"(I)Ljava/util/List;\",\"pc\":8,\"shapeHash\":\"" + walkHash + "\"}]}}\n";
        // Second row pointing at the same allocation site (like getStackInSlot + extractItem sharing one field) must deduplicate
        String row2 = "{\"status\":\"fixed\",\"finder\":\"F1\",\"jar\":{\"sha256\":\"deadbeef\",\"modId\":\"fixture\"},\"where\":{\"class\":\"mchyper/test/fixture/F1Fixture\",\"method\":\"walk2\"},\"fix\":{\"family\":\"F1-indexed-list\",\"kind\":\"ArrayList\",\"allocs\":[{\"kind\":\"ArrayList\",\"class\":\"mchyper/test/fixture/F1Fixture\",\"method\":\"walk\",\"desc\":\"(I)Ljava/util/List;\",\"pc\":0,\"shapeHash\":\"" + walkHash + "\"}]}}\n";
        java.nio.file.Files.write(tmp.toPath(), (row1 + row2).getBytes(java.nio.charset.Charset.forName("UTF-8")));

        // mode=proven loads only row1 (2 unique alloc sites)
        mchyper.map.ServerMap provenOnly = mchyper.map.ServerMap.load(tmp, "proven", false);
        check(provenOnly.loadedRows == 2 && provenOnly.activeRows == 1, "provenOnly counts: " + provenOnly.loadedRows + "/" + provenOnly.activeRows);
        List<mchyper.map.ServerMap.Entry> entries = provenOnly.forClass("mchyper/test/fixture/F1Fixture");
        check(entries != null && entries.size() == 2, "expected 2 entries, got " + (entries == null ? 0 : entries.size()));

        // mode=fixed deduplicates row2's overlapping site so still only 2 unique sites
        mchyper.map.ServerMap fixedMap = mchyper.map.ServerMap.load(tmp, "fixed", false);
        check(fixedMap.forClass("mchyper/test/fixture/F1Fixture").size() == 2, "duplicate alloc site must deduplicate");

        mchyper.map.F1Patch.Outcome out = mchyper.map.F1Patch.apply(raw, entries);
        check(out.bytes != null && out.applied.size() == 2 && out.skipped.isEmpty(), "expected 2 applied from JSONL map: " + out.applied + " / " + out.skipped);
    }

    static void structuralMultiVersionDiscovery(File classes) throws Exception {
        String base = "mchyper/test/fixture/MultiVersionFixtures$";
        // 1. 1.12.2 AxisAlignedBB + 1.20.1 Intermediary class_238 structurally proved by NearPatch (zero hardcoded hashes)
        byte[] aabb1122 = java.nio.file.Files.readAllBytes(new File(classes, base + "Aabb1122.class").toPath());
        byte[] aabb1201 = java.nio.file.Files.readAllBytes(new File(classes, base + "Aabb1201Intermediary.class").toPath());
        mchyper.patch.NearPatch near = new mchyper.patch.NearPatch();
        check(near.wants("net/minecraft/util/math/AxisAlignedBB", aabb1122), "NearPatch must accept 1.12.2 AxisAlignedBB");
        check(near.wants("net/minecraft/class_238", aabb1201), "NearPatch must accept 1.20.1 Intermediary class_238");
        mchyper.patch.ZipSwap.Result r1122 = near.apply(Tests.class.getClassLoader(), "net/minecraft/util/math/AxisAlignedBB", aabb1122);
        mchyper.patch.ZipSwap.Result r1201 = near.apply(Tests.class.getClassLoader(), "net/minecraft/class_238", aabb1201);
        check(r1122 != null && r1122.bytes != null, "1.12.2 AxisAlignedBB structural proof failed: " + (r1122 == null ? "null" : r1122.detail));
        check(r1201 != null && r1201.bytes != null, "1.20.1 Intermediary AABB structural proof failed: " + (r1201 == null ? "null" : r1201.detail));

        // 2. 1.20.1 Intermediary LCG (class_4766) + BiomeManager (class_4543) structurally discovered and rewritten by ZoomPatch
        byte[] lcgBytes = java.nio.file.Files.readAllBytes(new File(classes, base + "ZoomLcg1201.class").toPath());
        byte[] mgrBytes = java.nio.file.Files.readAllBytes(new File(classes, base + "ZoomManager1201.class").toPath());
        mchyper.patch.ZoomPatch zoom = new mchyper.patch.ZoomPatch();
        check(zoom.wants("net/minecraft/class_4766", lcgBytes), "ZoomPatch must accept Intermediary LCG");
        check(zoom.wants("net/minecraft/class_4543", mgrBytes), "ZoomPatch must accept Intermediary BiomeManager");
        mchyper.patch.ZipSwap.Result zl = zoom.apply(Tests.class.getClassLoader(), "net/minecraft/class_4766", lcgBytes);
        mchyper.patch.ZipSwap.Result zm = zoom.apply(Tests.class.getClassLoader(), "net/minecraft/class_4543", mgrBytes);
        check(zl != null && zl.bytes != null, "Intermediary LCG structural proof failed: " + (zl == null ? "null" : zl.detail));
        check(zm != null && zm.bytes != null && zm.bytes != mgrBytes, "Intermediary BiomeManager must be rewritten: " + (zm == null ? "null" : zm.detail));

        // 2b. Execute the rewritten 1.20.1 Intermediary BiomeManager against live shared Blood mc_engine.zoom_corner and verify bit-exact parity!
        final byte[] patchedMgr = zm.bytes;
        ClassLoader patchedLoader = new ClassLoader(Tests.class.getClassLoader()) {
            @Override protected Class<?> loadClass(String n, boolean resolve) throws ClassNotFoundException {
                if (n.equals("mchyper.test.fixture.MultiVersionFixtures$ZoomManager1201")) {
                    Class<?> c = defineClass(n, patchedMgr, 0, patchedMgr.length);
                    if (resolve) resolveClass(c);
                    return c;
                }
                return super.loadClass(n, resolve);
            }
        };
        mchyper.test.fixture.MultiVersionFixtures.BiomeSource1201 src = (qx, qy, qz) -> qx + "," + qy + "," + qz;
        mchyper.test.fixture.MultiVersionFixtures.ZoomManager1201 stockMgr = new mchyper.test.fixture.MultiVersionFixtures.ZoomManager1201(src, 0x123456789ABCDEF0L);
        Class<?> patchedCls = patchedLoader.loadClass("mchyper.test.fixture.MultiVersionFixtures$ZoomManager1201");
        Object patchedInst = patchedCls.getConstructor(mchyper.test.fixture.MultiVersionFixtures.BiomeSource1201.class, long.class).newInstance(src, Long.valueOf(0x123456789ABCDEF0L));
        Method getBiome = patchedCls.getMethod("method_22385", mchyper.test.fixture.MultiVersionFixtures.Pos1201.class);
        Random rnd = new Random(2026);
        for (int i = 0; i < 128; i++) {
            mchyper.test.fixture.MultiVersionFixtures.Pos1201 pos = new mchyper.test.fixture.MultiVersionFixtures.Pos1201(rnd.nextInt(4000) - 2000, rnd.nextInt(384) - 64, rnd.nextInt(4000) - 2000);
            String want = stockMgr.method_22385(pos);
            String got = (String) getBiome.invoke(patchedInst, pos);
            check(want.equals(got), "1.20.1 Intermediary ZoomManager Blood parity mismatch: want " + want + ", got " + got);
        }

        // 3. 1.20.1 Intermediary Cursor3D (class_3980) + PalettedContainer (class_2841) structurally discovered by CollidePatch
        byte[] curBytes = java.nio.file.Files.readAllBytes(new File(classes, base + "CollideCursor1201.class").toPath());
        byte[] palBytes = java.nio.file.Files.readAllBytes(new File(classes, base + "CollideContainer1201.class").toPath());
        mchyper.patch.CollidePatch collide = new mchyper.patch.CollidePatch();
        mchyper.patch.ZipSwap.Result cr = collide.apply(Tests.class.getClassLoader(), "net/minecraft/class_3980", curBytes);
        mchyper.patch.ZipSwap.Result pr = collide.apply(Tests.class.getClassLoader(), "net/minecraft/class_2841", palBytes);
        check(cr != null && cr.bytes != null, "Intermediary Cursor3D structural proof failed: " + (cr == null ? "null" : cr.detail));
        check(pr != null && pr.bytes != null && pr.bytes != palBytes, "Intermediary PalettedContainer must be rewritten: " + (pr == null ? "null" : pr.detail));
    }

    static void multiLoaderDropinJar() throws Exception {
        File jarFile = new File("build/mc-hyper.jar");
        if (!jarFile.isFile()) return;
        try (java.util.jar.JarFile jf = new java.util.jar.JarFile(jarFile)) {
            java.util.jar.Attributes attrs = jf.getManifest().getMainAttributes();
            check("mchyper.launch.ForgeLegacyStart".equals(attrs.getValue("FMLCorePlugin")), "missing FMLCorePlugin for Forge 1.12.2");
            check(attrs.getValue("FMLCorePluginContainsFMLMod") == null, "FMLCorePluginContainsFMLMod must be omitted so Forge 1.12.2 ASM 5.2 skips Java 17 launch classes");
            check(jf.getEntry("fabric.mod.json") != null, "missing fabric.mod.json for Fabric 1.20.1/1.21.1");
            check(jf.getEntry("META-INF/mods.toml") != null, "missing META-INF/mods.toml for Forge 1.20.1");
            check(jf.getEntry("META-INF/neoforge.mods.toml") != null, "missing META-INF/neoforge.mods.toml for NeoForge 1.21.1");
            check(jf.getEntry("META-INF/services/cpw.mods.modlauncher.api.ITransformationService") != null, "missing ModLauncher ITransformationService");
            check(jf.getEntry("mchyper/launch/ForgeLegacyStart.class") != null, "missing ForgeLegacyStart.class");
            check(jf.getEntry("mchyper/launch/ForgeLegacyTransformer.class") != null, "missing ForgeLegacyTransformer.class");
            check(jf.getEntry("mc-hyper-engine.jar") != null, "missing nested mc-hyper-engine.jar");
        }
    }

    static void compilerDirectives() throws Exception {
        if (System.getProperty("java.version").startsWith("1.8")) return; // compilerDirectivesAdd is Java 9+
        Class<?> c = Class.forName("mchyper.agent.Compiler");
        Method m = c.getDeclaredMethod("spare");
        m.setAccessible(true);
        String out = String.valueOf(m.invoke(null));
        check(!out.contains("Value error") && !out.contains("Key error") && !out.contains("error"), "invalid HotSpot compiler directive: " + out);
        check(out.contains("compiler directives added"), "unexpected Compiler.spare() result: " + out);
    }
}
