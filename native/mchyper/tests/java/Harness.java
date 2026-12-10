// JVM side of native/mchyper's proof: parity of every kernel against Java's own code, and end-to-end benchmarks
// (JNI crossing + copy from Java objects into off-heap SoA). Java 8 source; run by tests/jvm.rs and examples/bench.rs.
import mchyper.bridge.Native;

import java.io.*;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.reflect.Field;
import java.nio.*;
import java.util.*;
import java.util.zip.*;

public final class Harness {
    static int failures = 0;

    static void fail(String what) {
        failures++;
        System.out.println("FAIL " + what);
    }

    // ---------------------------------------------------------------- real Minecraft classes when on the classpath

    /** Real net.minecraft.world.phys.AABB / Vec3 through method handles (only on a JVM that can load them). */
    static final class Mc {
        final MethodHandle aabbNew, intersects, vecNew, subtract;
        final Field[] aabbFields = new Field[6];
        final Field vx, vz;

        Mc() throws Exception {
            Class<?> aabb = Class.forName("net.minecraft.world.phys.AABB");
            Class<?> vec = Class.forName("net.minecraft.world.phys.Vec3");
            MethodHandles.Lookup l = MethodHandles.publicLookup();
            MethodType d6 = MethodType.methodType(void.class, double.class, double.class, double.class, double.class, double.class, double.class);
            aabbNew = l.findConstructor(aabb, d6);
            intersects = l.findVirtual(aabb, "intersects", MethodType.methodType(boolean.class, aabb));
            vecNew = l.findConstructor(vec, MethodType.methodType(void.class, double.class, double.class, double.class));
            subtract = l.findVirtual(vec, "subtract", MethodType.methodType(vec, vec));
            String[] names = {"minX", "minY", "minZ", "maxX", "maxY", "maxZ"};
            for (int k = 0; k < 6; k++) aabbFields[k] = aabb.getField(names[k]);
            vx = vec.getField("x");
            vz = vec.getField("z");
        }

        static Mc tryLoad() {
            try {
                return new Mc();
            } catch (Throwable t) {
                if (!(t instanceof ClassNotFoundException)) System.out.println("INFO minecraft classes unusable: " + t);
                return null;
            }
        }
    }

    // ---------------------------------------------------------------- deterministic inputs

    static long seed = 0x1234_5678_9abc_def1L;

    static long next() {
        seed ^= seed << 13;
        seed ^= seed >>> 7;
        seed ^= seed << 17;
        return seed;
    }

    static double f() {
        return (next() >>> 11) / (double) (1L << 53);
    }

    static final double[] SPECIAL = {0.0, -0.0, Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY, 1e300, -1e300, 1.0, 4.0, -4.0, Double.MIN_VALUE, 1.0e15, 3.0e7};

    /** Boxes as six columns; `world` = clustered like a real server (farms, villages, scattered mobs). */
    static double[][] boxes(int n, double spread, double weird, boolean world) {
        double[][] c = new double[6][n];
        double[] cx = new double[8], cz = new double[8];
        for (int k = 0; k < 8; k++) {
            cx[k] = (f() - 0.5) * spread;
            cz[k] = (f() - 0.5) * spread;
        }
        for (int i = 0; i < n; i++) {
            double x, y, z;
            if (world && (next() & 3) != 0) {
                int k = (int) ((next() >>> 1) % 8);
                double r = (k < 2) ? Math.max(2.0, Math.sqrt(n / 85.0)) : 24.0; // two dense farms (about 8 mobs per block, like entity-cramming farms), six loose clusters
                x = cx[k] + (f() - 0.5) * r;
                z = cz[k] + (f() - 0.5) * r;
                y = 64 + Math.floor(f() * 4);
            } else {
                x = (f() - 0.5) * spread;
                y = (f() - 0.5) * 64.0;
                z = (f() - 0.5) * spread;
            }
            if (next() % 3 == 0) {
                x = Math.rint(x * 2) / 2;
                z = Math.rint(z * 2) / 2;
            }
            double w, h, d;
            if (world) { // real entity sizes: item 0.25, player/zombie 0.6, cow 0.9, horse 1.4, rare 4-block ghast
                double[][] sz = {{0.25, 0.25}, {0.6, 1.8}, {0.6, 1.95}, {0.9, 1.4}, {1.3965, 1.6}, {0.6, 1.8}, {0.25, 0.25}, {0.9, 1.4}};
                double[] s = (next() % 200 == 0) ? new double[]{4.0, 4.0} : sz[(int) ((next() >>> 1) % sz.length)];
                w = s[0]; h = s[1]; d = s[0];
            } else switch ((int) ((next() >>> 1) % 10)) {
                case 0: w = 16; h = 8; d = 16; break;
                case 1: w = 0; h = 0; d = 0; break;
                case 2: w = 1; h = 1; d = 1; break;
                default: w = 0.6 + f(); h = 0.5 + 1.5 * f(); d = w;
            }
            double[] b = {x - w / 2, y, z - d / 2, x + w / 2, y + h, z + d / 2};
            if (f() < weird) b[(int) ((next() >>> 1) % 6)] = SPECIAL[(int) ((next() >>> 1) % SPECIAL.length)];
            for (int k = 0; k < 6; k++) c[k][i] = b[k];
        }
        return c;
    }

    // ---------------------------------------------------------------- Java's own predicates

    /** The bytecode of AABB.intersects(DDDDDD) (1.8 to 26.3 compile to the same compares), `this` = box b. */
    static boolean intersects(double[][] b, int i, double[][] q, int j) {
        return b[0][i] < q[3][j] && b[3][i] > q[0][j] && b[1][i] < q[4][j] && b[4][i] > q[1][j] && b[2][i] < q[5][j] && b[5][i] > q[2][j];
    }

    /** SectionPos.posToSectionCoord(double) = Mth.floor(d) >> 4, Mth.floor = (int) Math.floor(d). */
    static int section(double v) {
        return ((int) Math.floor(v)) >> 4;
    }

    // ---------------------------------------------------------------- off-heap helpers

    static ByteBuffer alloc(long bytes) {
        ByteBuffer b = Native.allocAligned(Math.max(bytes, 64));
        if (b == null) throw new OutOfMemoryError("allocAligned " + bytes);
        return b.order(ByteOrder.nativeOrder());
    }

    static int stride(int n) {
        return (n + 3) & ~3;
    }

    /** Box SoA (six double columns + three int section columns) as in docs/bridge.md. */
    static void putBoxes(ByteBuffer buf, double[][] c, int[][] sec, int n, int stride) {
        DoubleBuffer d = buf.asDoubleBuffer();
        for (int k = 0; k < 6; k++) for (int i = 0; i < n; i++) d.put(k * stride + i, c[k][i]);
        if (sec != null) {
            IntBuffer s = ((ByteBuffer) buf.duplicate().order(ByteOrder.nativeOrder()).position(48 * stride)).slice().order(ByteOrder.nativeOrder()).asIntBuffer();
            for (int k = 0; k < sec.length; k++) for (int i = 0; i < n; i++) s.put(k * stride + i, sec[k][i]);
        }
    }

    // ---------------------------------------------------------------- parity: box query

    static int boxCases = 0, boxHits = 0;

    static void aabbParity(Mc mc, long ctx, double[][] b, double[][] q, String label) throws Throwable {
        int n = b[0].length, m = q[0].length;
        if (mc != null) { // normalise through the real AABB constructor, then read its fields back, like the agent would
            b = viaMc(mc, b);
            q = viaMc(mc, q);
        }
        Object[] mb = mc == null ? null : objects(mc, b), mq = mc == null ? null : objects(mc, q);
        int[][] bs = new int[3][n], qs = new int[6][m];
        for (int i = 0; i < n; i++) for (int k = 0; k < 3; k++) bs[k][i] = section(b[k][i]);
        double[] margin = {-2.0, -4.0, -2.0, 2.0, 0.0, 2.0}; // 26.3 EntitySectionStorage.forEachAccessibleNonEmptySection
        for (int j = 0; j < m; j++) for (int k = 0; k < 6; k++) qs[k][j] = section(q[k][j] + margin[k]);

        for (int filter = 0; filter <= 1; filter++) {
            // expected: Java, every query against every box in order
            int[] wantOff = new int[m + 1];
            int[] want = new int[16];
            int total = 0;
            for (int j = 0; j < m; j++) {
                wantOff[j] = total;
                for (int i = 0; i < n; i++) {
                    boolean hit = mc != null ? (boolean) mc.intersects.invoke(mb[i], mq[j]) : intersects(b, i, q, j);
                    if (hit && filter == 1) {
                        for (int k = 0; k < 3; k++) if (bs[k][i] < qs[k][j] || bs[k][i] > qs[k + 3][j]) hit = false;
                    }
                    if (hit) {
                        if (total == want.length) want = Arrays.copyOf(want, total * 2);
                        want[total++] = i;
                    }
                }
            }
            wantOff[m] = total;
            int bst = stride(n), qst = stride(m);
            ByteBuffer bb = alloc(72L * bst), qb = alloc(72L * qst), off = alloc(4L * (m + 1));
            putBoxes(bb, b, bs, n, bst);
            putBoxes(qb, q, qs, m, qst);
            for (int scalar = 0; scalar <= 1; scalar++) {
                Native.forceScalar(scalar == 1);
                int cap = total / 2; // first call too small on purpose: must report the total and write only cap
                ByteBuffer idx = alloc(4L * Math.max(cap, 1));
                int got = Native.aabbQuery(ctx, filter, Native.address(bb), n, bst, Native.address(qb), m, qst, Native.address(off), Native.address(idx), cap);
                Native.freeAligned(idx);
                if (got != total) fail(label + " filter=" + filter + " scalar=" + scalar + " short-cap total " + got + " != " + total);
                idx = alloc(4L * Math.max(total, 1));
                got = Native.aabbQuery(ctx, filter, Native.address(bb), n, bst, Native.address(qb), m, qst, Native.address(off), Native.address(idx), total);
                IntBuffer oi = off.asIntBuffer(), ii = idx.asIntBuffer();
                boolean same = got == total;
                for (int j = 0; same && j <= m; j++) same = oi.get(j) == wantOff[j];
                for (int t = 0; same && t < total; t++) same = ii.get(t) == want[t];
                if (!same) fail(label + " filter=" + filter + " scalar=" + scalar + " n=" + n + " m=" + m + " got " + got + " want " + total);
                Native.freeAligned(idx);
            }
            Native.forceScalar(false);
            Native.freeAligned(bb);
            Native.freeAligned(qb);
            Native.freeAligned(off);
            boxCases++;
            boxHits += total;
        }
    }

    static double[][] viaMc(Mc mc, double[][] c) throws Throwable {
        int n = c[0].length;
        double[][] out = new double[6][n];
        for (int i = 0; i < n; i++) {
            Object a = mc.aabbNew.invoke(c[0][i], c[1][i], c[2][i], c[3][i], c[4][i], c[5][i]);
            for (int k = 0; k < 6; k++) out[k][i] = mc.aabbFields[k].getDouble(a);
        }
        return out;
    }

    static Object[] objects(Mc mc, double[][] c) throws Throwable {
        Object[] o = new Object[c[0].length];
        for (int i = 0; i < o.length; i++) o[i] = mc.aabbNew.invoke(c[0][i], c[1][i], c[2][i], c[3][i], c[4][i], c[5][i]);
        return o;
    }

    // ---------------------------------------------------------------- parity: tracking

    static int trackPairs = 0;

    static void trackParity(Mc mc, long ctx, int np, int ne, double weird) throws Throwable {
        double[] px = new double[np], pz = new double[np], ex = new double[ne], ez = new double[ne];
        int[] pr = new int[np], er = new int[ne];
        int[] ranges = {0, 1, 48, 80, 160, Integer.MAX_VALUE, Integer.MIN_VALUE, -5};
        int[] normal = {32, 48, 64, 80, 128, 160};
        for (int pass = 0; pass < 2; pass++) {
            double[] x = pass == 0 ? px : ex, z = pass == 0 ? pz : ez;
            int[] r = pass == 0 ? pr : er;
            for (int i = 0; i < x.length; i++) {
                x[i] = (f() - 0.5) * 600;
                z[i] = (f() - 0.5) * 600;
                if (next() % 4 == 0) { x[i] = Math.rint(x[i]); z[i] = Math.rint(z[i]); }
                r[i] = normal[(int) ((next() >>> 1) % normal.length)];
                if (f() < weird) {
                    int w = (int) ((next() >>> 1) % 3);
                    if (w == 0) x[i] = SPECIAL[(int) ((next() >>> 1) % SPECIAL.length)];
                    else if (w == 1) z[i] = SPECIAL[(int) ((next() >>> 1) % SPECIAL.length)];
                    else r[i] = ranges[(int) ((next() >>> 1) % ranges.length)];
                }
            }
        }
        int words = (ne + 63) / 64;
        int pst = stride(np), est = stride(ne);
        ByteBuffer pb = alloc(20L * pst), eb = alloc(20L * est), out = alloc(8L * np * words);
        putSide(pb, px, pz, pr, pst);
        ByteBuffer seen = alloc(8L * np * words);
        for (int k = 0; k < np * words; k++) {
            long v = next() & next() & next();
            int valid = (k % words == words - 1 && ne % 64 != 0) ? ne % 64 : 64;
            seen.putLong(8 * k, valid == 64 ? v : v & ((1L << valid) - 1));
        }
        putSide(eb, ex, ez, er, est);
        for (int shape = 0; shape <= 1; shape++) {
            long[] want = new long[np * words];
            long bits = 0;
            for (int p = 0; p < np; p++) {
                for (int e = 0; e < ne; e++) {
                    boolean in;
                    if (shape == Native.TRACK_CIRCLE) {
                        // ChunkMap.TrackedEntity.updatePlayer (26.3 bytecode): Vec3 subtract, (double) Math.min, dx*dx + dz*dz <= r*r
                        double dx, dz;
                        if (mc != null) {
                            Object d = mc.subtract.invoke(mc.vecNew.invoke(px[p], 64.0, pz[p]), mc.vecNew.invoke(ex[e], 70.0, ez[e]));
                            dx = mc.vx.getDouble(d);
                            dz = mc.vz.getDouble(d);
                        } else {
                            dx = px[p] - ex[e];
                            dz = pz[p] - ez[e];
                        }
                        double r = (double) Math.min(er[e], pr[p]);
                        double d1 = dx * dx + dz * dz;
                        double d2 = r * r;
                        in = d1 <= d2;
                    } else {
                        // 1.14-1.17: int i = Math.min(...); d.x >= (double)(-i) && d.x <= (double) i && same for z
                        double dx = px[p] - ex[e], dz = pz[p] - ez[e];
                        int i = Math.min(er[e], pr[p]);
                        in = dx >= (double) (-i) && dx <= (double) i && dz >= (double) (-i) && dz <= (double) i;
                    }
                    if (in) {
                        want[p * words + e / 64] |= 1L << (e % 64);
                        bits++;
                    }
                }
            }
            for (int scalar = 0; scalar <= 1; scalar++) {
                Native.forceScalar(scalar == 1);
                for (int withSeen = 0; withSeen <= 1; withSeen++) {
                    long expBits = 0;
                    long[] exp = new long[want.length];
                    for (int k = 0; k < want.length; k++) {
                        exp[k] = want[k] | (withSeen == 1 ? seen.getLong(8 * k) : 0);
                        expBits += Long.bitCount(exp[k]);
                    }
                    long got = Native.trackXZ(ctx, shape, Native.address(pb), np, pst, Native.address(eb), ne, est, withSeen == 1 ? Native.address(seen) : 0, Native.address(out));
                    LongBuffer lb = out.asLongBuffer();
                    boolean same = got == expBits;
                    for (int k = 0; same && k < exp.length; k++) same = lb.get(k) == exp[k];
                    if (!same) fail("track shape=" + shape + " scalar=" + scalar + " seen=" + withSeen + " np=" + np + " ne=" + ne + " got " + got + " want " + expBits);
                }
            }
            Native.forceScalar(false);
            trackPairs += np * ne;
        }
        Native.freeAligned(seen);
        Native.freeAligned(pb);
        Native.freeAligned(eb);
        Native.freeAligned(out);
    }

    static void putSide(ByteBuffer buf, double[] x, double[] z, int[] r, int stride) {
        DoubleBuffer d = buf.asDoubleBuffer();
        for (int i = 0; i < x.length; i++) {
            d.put(i, x[i]);
            d.put(stride + i, z[i]);
            buf.putInt(16 * stride + 4 * i, r[i]);
        }
    }

    // ---------------------------------------------------------------- parity: compression on real region chunks

    /** Every stored chunk of a region file: [type, payload...]. */
    static List<byte[]> regionChunks(File f) throws IOException {
        byte[] all = new byte[(int) f.length()];
        DataInputStream in = new DataInputStream(new FileInputStream(f));
        try {
            in.readFully(all);
        } finally {
            in.close();
        }
        List<byte[]> out = new ArrayList<byte[]>();
        ByteBuffer bb = ByteBuffer.wrap(all);
        for (int k = 0; k < 1024 && all.length >= 8192; k++) {
            int loc = bb.getInt(4 * k);
            int off = (loc >>> 8) * 4096;
            if (loc == 0 || off + 5 > all.length) continue;
            int len = bb.getInt(off);
            if (len < 1 || off + 4 + len > all.length) continue;
            out.add(Arrays.copyOfRange(all, off + 4, off + 4 + len));
        }
        return out;
    }

    static byte[] javaInflate(byte[] src, int off, int len, boolean nowrap) throws DataFormatException {
        Inflater inf = new Inflater(nowrap);
        inf.setInput(src, off, len);
        ByteArrayOutputStream o = new ByteArrayOutputStream(len * 4);
        byte[] buf = new byte[65536];
        while (!inf.finished()) {
            int r = inf.inflate(buf);
            if (r == 0 && (inf.needsInput() || inf.needsDictionary())) throw new DataFormatException("truncated");
            o.write(buf, 0, r);
        }
        inf.end();
        return o.toByteArray();
    }

    static byte[] javaGunzip(byte[] src, int off, int len) throws IOException {
        GZIPInputStream in = new GZIPInputStream(new ByteArrayInputStream(src, off, len));
        ByteArrayOutputStream o = new ByteArrayOutputStream(len * 4);
        byte[] buf = new byte[65536];
        int r;
        while ((r = in.read(buf)) > 0) o.write(buf, 0, r);
        return o.toByteArray();
    }

    static byte[] javaDeflate(byte[] raw, int level, boolean nowrap) {
        Deflater d = new Deflater(level, nowrap);
        d.setInput(raw);
        d.finish();
        byte[] out = new byte[raw.length + raw.length / 100 + 64];
        int n = 0;
        while (!d.finished()) {
            if (n == out.length) out = Arrays.copyOf(out, out.length * 2);
            n += d.deflate(out, n, out.length - n);
        }
        d.end();
        return Arrays.copyOf(out, n);
    }

    static long compChunks = 0, compBytes = 0;

    static void compressionParity(List<byte[]> raws, List<byte[]> stored, List<Integer> types) throws Exception {
        long dec = Native.decompressorNew();
        long[] comps = {Native.compressorNew(1), Native.compressorNew(6), Native.compressorNew(9), Native.compressorNew(12)};
        int[] levels = {1, 6, 9, 12};
        ByteBuffer src = alloc(1 << 20), dst = alloc(1 << 22);
        for (int c = 0; c < raws.size(); c++) {
            byte[] raw = raws.get(c);
            // (a) the bytes Minecraft stored (zlib or gzip from the JDK) decompress identically through native
            byte[] st = stored.get(c);
            int fmt = types.get(c) == 1 ? Native.FORMAT_GZIP : Native.FORMAT_ZLIB;
            byte[] back = new byte[raw.length];
            int r = Native.decompressArray(dec, fmt, st, 0, st.length, back, 0, back.length);
            if (r != raw.length || !Arrays.equals(back, raw)) fail("chunk " + c + " stored decompress r=" + r);
            if (raw.length > 0) {
                r = Native.decompressArray(dec, fmt, st, 0, st.length, back, 0, raw.length - 1);
                if (r != Native.ERR_SHORT_OUTPUT) fail("chunk " + c + " short output r=" + r);
            }
            // (b) Deflater output at three levels, raw and zlib, decompresses identically through native (direct buffers)
            for (int lvl : new int[]{1, 6, 9}) {
                for (int nowrap = 0; nowrap <= 1; nowrap++) {
                    byte[] z = javaDeflate(raw, lvl, nowrap == 1);
                    src.clear();
                    src.put(z);
                    r = Native.decompress(dec, nowrap == 1 ? Native.FORMAT_RAW : Native.FORMAT_ZLIB, Native.address(src), z.length, Native.address(dst), raw.length);
                    byte[] got = new byte[Math.max(r, 0)];
                    dst.clear();
                    dst.get(got);
                    if (r != raw.length || !Arrays.equals(got, raw)) fail("chunk " + c + " deflater lvl " + lvl + " nowrap " + nowrap);
                }
            }
            // (c) native output at four levels, all three formats, inflates identically through the JDK
            src.clear();
            src.put(raw);
            for (int k = 0; k < comps.length; k++) {
                for (int format = 0; format <= 2; format++) {
                    int bound = Native.compressBound(comps[k], format, raw.length);
                    int n = Native.compress(comps[k], format, Native.address(src), raw.length, Native.address(dst), bound);
                    if (n <= 0) {
                        fail("chunk " + c + " compress lvl " + levels[k] + " format " + format + " n=" + n);
                        continue;
                    }
                    byte[] z = new byte[n];
                    dst.clear();
                    dst.get(z);
                    byte[] got = format == Native.FORMAT_GZIP ? javaGunzip(z, 0, n) : javaInflate(z, 0, n, format == Native.FORMAT_RAW);
                    if (!Arrays.equals(got, raw)) fail("chunk " + c + " native lvl " + levels[k] + " format " + format + " inflates differently");
                }
                // byte[] form gives the same bytes as the address form
                byte[] za = new byte[Native.compressBound(comps[k], 1, raw.length)];
                int na = Native.compressArray(comps[k], 1, raw, 0, raw.length, za, 0, za.length);
                if (!Arrays.equals(javaInflate(za, 0, na, false), raw)) fail("chunk " + c + " compressArray lvl " + levels[k]);
            }
            compChunks++;
            compBytes += raw.length;
        }
        // garbage and argument errors come back as codes, never crash
        byte[] junk = new byte[4096];
        for (int i = 0; i < junk.length; i++) junk[i] = (byte) next();
        if (Native.decompressArray(dec, 1, junk, 0, junk.length, new byte[65536], 0, 65536) >= 0) fail("junk decompressed");
        if (Native.decompressArray(dec, 1, junk, 4000, 200, new byte[16], 0, 16) != Native.ERR_ARGS) fail("out-of-range array slice accepted");
        if (Native.compress(comps[0], 7, 0, 0, 0, 0) != Native.ERR_ARGS) fail("bad format accepted");
        if (Native.compressorNew(13) != 0) fail("level 13 accepted");
        for (long c : comps) Native.compressorFree(c);
        Native.decompressorFree(dec);
        Native.freeAligned(src);
        Native.freeAligned(dst);
    }

    static void loadRegions(String[] files, List<byte[]> raws, List<byte[]> stored, List<Integer> types) throws Exception {
        int max = Integer.getInteger("mchyper.maxChunks", Integer.MAX_VALUE);
        for (String path : files) {
            for (byte[] ch : regionChunks(new File(path))) {
                if (raws.size() >= max) return;
                int type = ch[0] & 0x7f; // 0x80 = stored in an external .mcc file
                if ((ch[0] & 0x80) != 0 || (type != 1 && type != 2)) continue;
                byte[] z = Arrays.copyOfRange(ch, 1, ch.length);
                byte[] raw = type == 1 ? javaGunzip(z, 0, z.length) : javaInflate(z, 0, z.length, false);
                if (raw.length > (1 << 20)) continue;
                raws.add(raw);
                stored.add(z);
                types.add(type);
            }
        }
    }

    // ---------------------------------------------------------------- benchmarks (end to end, as the server would pay)

    static final class Box { // AABB-shaped object, like the entity's bounding box field
        final double minX, minY, minZ, maxX, maxY, maxZ;
        Box(double a, double b, double c, double d, double e, double f) { minX = a; minY = b; minZ = c; maxX = d; maxY = e; maxZ = f; }
        boolean intersects(Box o) { return minX < o.maxX && maxX > o.minX && minY < o.maxY && maxY > o.minY && minZ < o.maxZ && maxZ > o.minZ; }
    }

    static final class Ent {
        Box box; double x, z; int range, sx, sy, sz;
    }

    static volatile long sink;

    static long time(Runnable r, int reps) {
        long best = Long.MAX_VALUE;
        for (int i = 0; i < reps; i++) {
            long t = System.nanoTime();
            r.run();
            best = Math.min(best, System.nanoTime() - t);
        }
        return best;
    }

    static void emit(String kernel, String variant, int n, int m, long ns, String extra) {
        System.out.println("BENCH {\"kernel\":\"" + kernel + "\",\"variant\":\"" + variant + "\",\"n\":" + n + ",\"m\":" + m + ",\"ns\":" + ns
            + ",\"java\":\"" + System.getProperty("java.version") + "\"" + extra + "}");
    }

    static void benchAabb(long ctx, int n) {
        double[][] c = boxes(n, Math.max(32, Math.sqrt(n) * 12), 0, true);
        final Ent[] es = new Ent[n];
        for (int i = 0; i < n; i++) {
            Ent e = new Ent();
            e.box = new Box(c[0][i], c[1][i], c[2][i], c[3][i], c[4][i], c[5][i]);
            e.sx = section(c[0][i]); e.sy = section(c[1][i]); e.sz = section(c[2][i]);
            es[i] = e;
        }
        // Stock-shaped Java: entities filed in 16^3 sections (hash map of lists), each entity queries its box inflated
        // by 0.2 against the sections in range (the pushEntities / getEntities pattern), intersects on objects.
        final HashMap<Long, ArrayList<Ent>> sections = new HashMap<Long, ArrayList<Ent>>();
        for (Ent e : es) {
            long key = ((long) e.sx & 0x3FFFFF) << 42 | ((long) e.sz & 0x3FFFFF) << 20 | (e.sy & 0xFFFFF);
            ArrayList<Ent> l = sections.get(key);
            if (l == null) sections.put(key, l = new ArrayList<Ent>());
            l.add(e);
        }
        Runnable java = new Runnable() {
            public void run() {
                long hits = 0;
                for (Ent q : es) {
                    Box b = q.box;
                    Box qb = new Box(b.minX - 0.2, b.minY - 0.2, b.minZ - 0.2, b.maxX + 0.2, b.maxY + 0.2, b.maxZ + 0.2);
                    int x0 = section(qb.minX - 2), x1 = section(qb.maxX + 2), y0 = section(qb.minY - 4), y1 = section(qb.maxY), z0 = section(qb.minZ - 2), z1 = section(qb.maxZ + 2);
                    for (int sx = x0; sx <= x1; sx++) for (int sz = z0; sz <= z1; sz++) for (int sy = y0; sy <= y1; sy++) {
                        ArrayList<Ent> l = sections.get(((long) sx & 0x3FFFFF) << 42 | ((long) sz & 0x3FFFFF) << 20 | (sy & 0xFFFFF));
                        if (l == null) continue;
                        for (int k = 0, len = l.size(); k < len; k++) if (l.get(k).box.intersects(qb)) hits++;
                    }
                }
                sink = hits;
            }
        };
        final int st = stride(n);
        final ByteBuffer bb = alloc(72L * st), qb = alloc(72L * st), off = alloc(4L * (n + 1)), idx = alloc(4L * n * 256);
        final long ba = Native.address(bb), qa = Native.address(qb), oa = Native.address(off), ia = Native.address(idx);
        final int cap = n * 256;
        Runnable nat = new Runnable() {
            public void run() {
                // copy Java-shaped objects into SoA (boxes and inflated queries), one JNI call, read every result
                for (int i = 0; i < n; i++) {
                    Box b = es[i].box;
                    bb.putDouble(8 * i, b.minX); bb.putDouble(8 * (st + i), b.minY); bb.putDouble(8 * (2 * st + i), b.minZ);
                    bb.putDouble(8 * (3 * st + i), b.maxX); bb.putDouble(8 * (4 * st + i), b.maxY); bb.putDouble(8 * (5 * st + i), b.maxZ);
                    qb.putDouble(8 * i, b.minX - 0.2); qb.putDouble(8 * (st + i), b.minY - 0.2); qb.putDouble(8 * (2 * st + i), b.minZ - 0.2);
                    qb.putDouble(8 * (3 * st + i), b.maxX + 0.2); qb.putDouble(8 * (4 * st + i), b.maxY + 0.2); qb.putDouble(8 * (5 * st + i), b.maxZ + 0.2);
                }
                int total = Native.aabbQuery(ctx, 0, ba, n, st, qa, n, st, oa, ia, cap);
                if (total > cap) throw new IllegalStateException("bench index buffer too small: " + total);
                long s = 0;
                for (int t = 0; t < total; t++) s += idx.getInt(4 * t);
                sink = s;
            }
        };
        Runnable callOnly = new Runnable() {
            public void run() { sink = Native.aabbQuery(ctx, 0, ba, n, st, qa, n, st, oa, ia, cap); }
        };
        int reps = Math.max(20, 2_000_000 / Math.max(n, 1));
        for (int w = 0; w < 3; w++) { time(java, reps); time(nat, reps); time(callOnly, reps); }
        nat.run();
        long hits = off.getInt(4 * n);
        emit("aabb", "java-sections", n, n, time(java, reps), ",\"hits\":" + hits);
        emit("aabb", "native-e2e", n, n, time(nat, reps), ",\"hits\":" + hits);
        emit("aabb", "native-call", n, n, time(callOnly, reps), ",\"hits\":" + hits);
        Native.forceScalar(true);
        emit("aabb", "native-call-scalar", n, n, time(callOnly, reps), ",\"hits\":" + hits);
        Native.forceScalar(false);
        Native.freeAligned(bb); Native.freeAligned(qb); Native.freeAligned(off); Native.freeAligned(idx);
    }

    static void benchTrack(long ctx, final int np, final int ne) {
        final Ent[] ps = new Ent[np], es = new Ent[ne];
        int[] normal = {48, 64, 80, 128, 160};
        for (int k = 0; k < np + ne; k++) {
            Ent e = new Ent();
            e.x = (f() - 0.5) * 2000; e.z = (f() - 0.5) * 2000;
            e.range = k < np ? 160 : normal[(int) ((next() >>> 1) % normal.length)];
            if (k < np) ps[k] = e; else es[k - np] = e;
        }
        Runnable java = new Runnable() {
            public void run() {
                long in = 0;
                for (Ent e : es) for (Ent p : ps) { // TrackedEntity.updatePlayers: per entity, every player
                    double dx = p.x - e.x, dz = p.z - e.z, r = (double) Math.min(e.range, p.range);
                    if (dx * dx + dz * dz <= r * r) in++;
                }
                sink = in;
            }
        };
        final int words = (ne + 63) / 64, pst = stride(np), est = stride(ne);
        final ByteBuffer pb = alloc(20L * pst), eb = alloc(20L * est), out = alloc(8L * np * words);
        final long pa = Native.address(pb), ea = Native.address(eb), oa = Native.address(out);
        Runnable nat = new Runnable() {
            public void run() {
                for (int i = 0; i < np; i++) { pb.putDouble(8 * i, ps[i].x); pb.putDouble(8 * (pst + i), ps[i].z); pb.putInt(16 * pst + 4 * i, ps[i].range); }
                for (int i = 0; i < ne; i++) { eb.putDouble(8 * i, es[i].x); eb.putDouble(8 * (est + i), es[i].z); eb.putInt(16 * est + 4 * i, es[i].range); }
                long bits = Native.trackXZ(ctx, 0, pa, np, pst, ea, ne, est, 0, oa);
                long s = 0; // read every word back, as the caller walking set bits would
                for (int w = 0; w < np * words; w++) s ^= out.getLong(8 * w);
                sink = bits + s;
            }
        };
        Runnable callOnly = new Runnable() {
            public void run() { sink = Native.trackXZ(ctx, 0, pa, np, pst, ea, ne, est, 0, oa); }
        };
        int reps = Math.max(20, 20_000_000 / Math.max(np * ne, 1));
        for (int w = 0; w < 3; w++) { time(java, reps); time(nat, reps); time(callOnly, reps); }
        emit("track", "java", ne, np, time(java, reps), "");
        emit("track", "native-e2e", ne, np, time(nat, reps), "");
        emit("track", "native-call", ne, np, time(callOnly, reps), "");
        Native.forceScalar(true);
        emit("track", "native-call-scalar", ne, np, time(callOnly, reps), "");
        Native.forceScalar(false);
        Native.freeAligned(pb); Native.freeAligned(eb); Native.freeAligned(out);
    }

    /** ChunkMap.move shape: each moving player checks every tracked entity (p = 1 per call), entity columns written
     *  once per tick, the player's seen row ORed in, then Java walks the marked entities (what it would hand to the
     *  stock updatePlayer). The Java variant is only the range math on objects; stock pays ~760 ns per pair on top. */
    static void benchMove(final long ctx, final int np, final int ne, final double spread) {
        final Ent[] ps = new Ent[np], es = new Ent[ne];
        int[] normal = {48, 64, 80, 128, 160};
        for (int k = 0; k < np + ne; k++) {
            Ent e = new Ent();
            e.x = (f() - 0.5) * spread; e.z = (f() - 0.5) * spread;
            e.range = k < np ? 160 : normal[(int) ((next() >>> 1) % normal.length)];
            if (k < np) ps[k] = e; else es[k - np] = e;
        }
        final int words = (ne + 63) / 64, est = stride(ne);
        final ByteBuffer pb = alloc(128), eb = alloc(20L * est), out = alloc(8L * words), seen = alloc(8L * np * words);
        final long pa = Native.address(pb), ea = Native.address(eb), oa = Native.address(out), sa = Native.address(seen);
        // seen rows: the entities each player saw after the previous tick (in range then)
        for (int p = 0; p < np; p++) for (int i = 0; i < ne; i++) {
            double dx = ps[p].x - es[i].x, dz = ps[p].z - es[i].z, r = Math.min(es[i].range, ps[p].range);
            if (dx * dx + dz * dz <= r * r) seen.putLong(8 * (p * words + i / 64), seen.getLong(8 * (p * words + i / 64)) | (1L << (i % 64)));
        }
        Runnable snapshot = new Runnable() {
            public void run() {
                for (int i = 0; i < ne; i++) { eb.putDouble(8 * i, es[i].x); eb.putDouble(8 * (est + i), es[i].z); eb.putInt(16 * est + 4 * i, es[i].range); }
            }
        };
        Runnable java = new Runnable() {
            public void run() {
                long in = 0;
                for (Ent p : ps) for (Ent e : es) {
                    double dx = p.x - e.x, dz = p.z - e.z, r = (double) Math.min(e.range, p.range);
                    if (dx * dx + dz * dz <= r * r) in++;
                }
                sink = in;
            }
        };
        final long[] marked = new long[1];
        Runnable nat = new Runnable() {
            public void run() {
                long m = 0;
                for (int p = 0; p < np; p++) {
                    pb.putDouble(0, ps[p].x); pb.putDouble(32, ps[p].z); pb.putInt(64, ps[p].range);
                    Native.trackXZ(ctx, 0, pa, 1, 4, ea, ne, est, sa + 8L * p * words, oa);
                    for (int w = 0; w < words; w++) {
                        long bits = out.getLong(8 * w);
                        while (bits != 0) { m += (w << 6) + Long.numberOfTrailingZeros(bits); bits &= bits - 1; }
                    }
                }
                marked[0] = m;
            }
        };
        snapshot.run();
        // count the marked pairs once
        long count = 0;
        for (int p = 0; p < np; p++) {
            pb.putDouble(0, ps[p].x); pb.putDouble(32, ps[p].z); pb.putInt(64, ps[p].range);
            count += Native.trackXZ(ctx, 0, pa, 1, 4, ea, ne, est, sa + 8L * p * words, oa);
        }
        int reps = 50;
        for (int w = 0; w < 5; w++) { java.run(); nat.run(); snapshot.run(); }
        String extra = ",\"spread\":" + spread + ",\"marked_pairs\":" + count + ",\"pairs\":" + (long) np * ne;
        emit("move", "java-math", ne, np, time(java, reps), extra);
        emit("move", "native-e2e", ne, np, time(nat, reps), extra);
        emit("move", "entity-snapshot", ne, np, time(snapshot, reps), extra);
        Native.freeAligned(pb); Native.freeAligned(eb); Native.freeAligned(out); Native.freeAligned(seen);
    }

    static void benchCompression(List<byte[]> raws) throws Exception {
        long rawBytes = 0;
        for (byte[] r : raws) rawBytes += r.length;
        final int level = 6;
        // Java: Deflater(6) on byte[] (what CompressionEncoder and RegionFile do), reused per thread
        final Deflater def = new Deflater(level);
        final byte[] jout = new byte[1 << 21];
        final List<byte[]> rs = raws;
        final long[] jz = new long[1];
        Runnable javaDeflate = new Runnable() {
            public void run() {
                long z = 0;
                for (byte[] r : rs) {
                    def.reset(); def.setInput(r); def.finish();
                    int n = 0;
                    while (!def.finished()) n += def.deflate(jout, n, jout.length - n);
                    z += n;
                }
                jz[0] = z;
            }
        };
        final long comp = Native.compressorNew(level), dec = Native.decompressorNew();
        final ByteBuffer src = alloc(1 << 21), dst = alloc(1 << 21);
        final long sa = Native.address(src), da = Native.address(dst);
        final long[] nz = new long[1];
        Runnable natDirect = new Runnable() { // the packet already sits in a direct Netty buffer: copy-free
            public void run() {
                long z = 0;
                for (byte[] r : rs) z += Native.compress(comp, 1, sa, r.length, da, 1 << 21);
                nz[0] = z;
            }
        };
        Runnable natArray = new Runnable() { // heap byte[] in and out (pinned)
            public void run() {
                long z = 0;
                for (byte[] r : rs) z += Native.compressArray(comp, 1, r, 0, r.length, jout, 0, jout.length);
                nz[0] = z;
            }
        };
        // per-chunk compressed copies for the inflate side
        final List<byte[]> zs = new ArrayList<byte[]>();
        for (byte[] r : raws) zs.add(javaDeflate(r, level, false));
        final Inflater inf = new Inflater();
        final byte[] iout = new byte[1 << 21];
        Runnable javaInflate = new Runnable() {
            public void run() {
                long s = 0;
                try {
                    for (byte[] z : zs) { inf.reset(); inf.setInput(z); s += inf.inflate(iout); }
                } catch (DataFormatException e) { throw new RuntimeException(e); }
                sink = s;
            }
        };
        Runnable natInflate = new Runnable() {
            public void run() {
                long s = 0;
                for (byte[] z : zs) s += Native.decompressArray(dec, 1, z, 0, z.length, iout, 0, iout.length);
                sink = s;
            }
        };
        // the direct form needs the input in the source buffer; time it over one buffer holding the largest chunk
        byte[] big = raws.get(0);
        for (byte[] r : raws) if (r.length > big.length) big = r;
        final byte[] bigRaw = big;
        src.clear(); src.put(bigRaw);
        for (int w = 0; w < 2; w++) { javaDeflate.run(); natArray.run(); javaInflate.run(); natInflate.run(); }
        long jd = time(javaDeflate, 5), na = time(natArray, 5), ji = time(javaInflate, 5), ni = time(natInflate, 5);
        javaDeflate.run(); natArray.run();
        String extra = ",\"chunks\":" + raws.size() + ",\"raw_bytes\":" + rawBytes;
        emit("deflate6", "java-Deflater", raws.size(), 0, jd, extra + ",\"out_bytes\":" + jz[0]);
        emit("deflate6", "native-array", raws.size(), 0, na, extra + ",\"out_bytes\":" + nz[0]);
        emit("inflate", "java-Inflater", raws.size(), 0, ji, extra);
        emit("inflate", "native-array", raws.size(), 0, ni, extra);
        // one chunk, direct buffer vs byte[]: the copy-free path Netty buffers allow
        final int bl = bigRaw.length;
        Runnable one = new Runnable() { public void run() { sink = Native.compress(comp, 1, sa, bl, da, 1 << 21); } };
        Runnable oneArr = new Runnable() { public void run() { sink = Native.compressArray(comp, 1, bigRaw, 0, bl, jout, 0, jout.length); } };
        Runnable oneJava = new Runnable() { public void run() { def.reset(); def.setInput(bigRaw); def.finish(); int n = 0; while (!def.finished()) n += def.deflate(jout, n, jout.length - n); sink = n; } };
        for (int w = 0; w < 20; w++) { one.run(); oneArr.run(); oneJava.run(); }
        emit("deflate6-one", "java-Deflater", 1, bl, time(oneJava, 50), "");
        emit("deflate6-one", "native-direct", 1, bl, time(one, 50), "");
        emit("deflate6-one", "native-array", 1, bl, time(oneArr, 50), "");
        // small packets: where the JNI crossing could matter (Minecraft compresses packets >= 256 bytes)
        for (int size : new int[]{256, 1024, 4096}) {
            final int sz = size;
            final byte[] small = Arrays.copyOf(bigRaw, sz);
            src.clear(); src.put(small);
            Runnable sj = new Runnable() { public void run() { def.reset(); def.setInput(small); def.finish(); int n = 0; while (!def.finished()) n += def.deflate(jout, n, jout.length - n); sink = n; } };
            Runnable sn = new Runnable() { public void run() { sink = Native.compress(comp, 1, sa, sz, da, 1 << 21); } };
            for (int w = 0; w < 2000; w++) { sj.run(); sn.run(); }
            emit("deflate6-small", "java-Deflater", 1, sz, time(sj, 2000), "");
            emit("deflate6-small", "native-direct", 1, sz, time(sn, 2000), "");
        }
        def.end(); inf.end();
        Native.compressorFree(comp); Native.decompressorFree(dec);
        Native.freeAligned(src); Native.freeAligned(dst);
    }

    // ---------------------------------------------------------------- main

    public static void main(String[] args) throws Throwable {
        System.load(args[0]);
        String mode = args[1];
        String[] regions = Arrays.copyOfRange(args, 2, args.length);
        if (Native.abiVersion() != Native.ABI) {
            System.out.println("FAIL abi " + Native.abiVersion() + " != " + Native.ABI);
            System.exit(1);
        }
        int feat = Native.cpuFeatures();
        System.out.println("INFO java " + System.getProperty("java.version") + " features 0x" + Integer.toHexString(feat));
        Mc mc = Mc.tryLoad();
        System.out.println("INFO minecraft classes " + (mc != null ? "real (net.minecraft.world.phys.AABB/Vec3)" : "absent, using the bytecode transcription"));
        List<byte[]> raws = new ArrayList<byte[]>(), stored = new ArrayList<byte[]>();
        List<Integer> types = new ArrayList<Integer>();
        loadRegions(regions, raws, stored, types);
        long ctx = Native.kernelContextNew();

        if (mode.equals("parity")) {
            // argument checks
            if (Native.aabbQuery(ctx, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0) != Native.ERR_ARGS) fail("bad section flag accepted");
            if (Native.aabbQuery(ctx, 0, 0, 5, 4, 0, 0, 0, 0, 0, 0) != Native.ERR_ARGS) fail("stride < n accepted");
            if (Native.trackXZ(ctx, 9, 0, 0, 0, 0, 0, 0, 0, 0) != Native.ERR_ARGS) fail("bad shape accepted");
            if (Native.address(ByteBuffer.allocate(8)) != 0) fail("heap buffer has an address");
            ByteBuffer a = Native.allocAligned(1000);
            if (Native.address(a) % 64 != 0) fail("allocAligned not 64-byte aligned");
            Native.freeAligned(a);

            compressionParity(raws, stored, types);
            System.out.println("OK compression chunks=" + compChunks + " raw_bytes=" + compBytes);

            int[] sizes = {0, 1, 3, 47, 48, 49, 200, 1000, 3000};
            double[] spreads = {8, 64, 400, 3.0e7};
            for (int round = 0; round < 36; round++) {
                int n = sizes[round % sizes.length];
                double spread = spreads[round % spreads.length];
                double weird = round % 3 == 0 ? 0.05 : 0;
                double[][] b = boxes(n, spread, weird, round % 2 == 0);
                double[][] q = boxes(120, spread, weird, round % 2 == 0);
                for (int k = 0; k < Math.min(n, 120) / 2; k++) for (int c = 0; c < 3; c++) { // inflated copies of boxes
                    q[c][k] = b[c][k] - 0.5;
                    q[c + 3][k] = b[c + 3][k] + 0.5;
                }
                aabbParity(mc, ctx, b, q, "aabb round " + round);
            }
            System.out.println("OK aabb cases=" + boxCases + " hits=" + boxHits);

            int[][] dims = {{1, 0}, {1, 1}, {3, 63}, {3, 64}, {7, 65}, {17, 1000}, {100, 4099}};
            for (int r = 0; r < dims.length * 2; r++) trackParity(mc, ctx, dims[r % dims.length][0], dims[r % dims.length][1], r % 2 == 0 ? 0.1 : 0);
            System.out.println("OK track pairs=" + trackPairs);
        } else {
            for (int n : new int[]{16, 48, 128, 512, 2000, 5000, 20000}) benchAabb(ctx, n);
            for (int[] d : new int[][]{{1, 64}, {4, 256}, {10, 1000}, {20, 2000}, {100, 5000}}) benchTrack(ctx, d[0], d[1]);
            benchMove(ctx, 80, 5200, 400);  // Track 3 Super-Heavy: 80 bots, 5,200 mobs, everyone near spawn
            benchMove(ctx, 80, 5200, 4000); // same crowd spread over a 4,000-block square
            if (!raws.isEmpty()) benchCompression(raws);
        }
        Native.kernelContextFree(ctx);
        System.out.println(failures == 0 ? "PASS" : "FAILURES " + failures);
        System.exit(failures == 0 ? 0 : 1);
    }
}
