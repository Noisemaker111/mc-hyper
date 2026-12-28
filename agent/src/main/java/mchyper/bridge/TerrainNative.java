// The terrain calls of blood-dropin/terrain.blood. Buffers cross as (address, element count). Contract: docs/bridge.md, "Terrain tables".
package mchyper.bridge;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;

final class TerrainNative {
    private TerrainNative() {}

    /** A trap in Blood ends the call and returns 0 with the buffers half written; every call here answers at least 1. */
    static long done(long answer) {
        if (answer < 1) throw new IllegalStateException("Blood stopped inside a terrain call");
        return answer - 1;
    }

    static native long probe(long g, long ng, long code, long nCode, long k, long nk, long regions, long nr, long noise, long nn, long tab, long nt, long perm, long np,
        long sp, long ns, long sf, long nf, int n, long m, long nm, long w, long nw);

    static native long density(long g, long ng, long code, long nCode, long k, long nk, long regions, long nr, long noise, long nn, long tab, long nt, long perm, long np,
        long sp, long ns, long sf, long nf, long outs, long no, long beard, long nb, long sign, long nsi, long sure, long nsu, long flats, long nfl, long corners, long nc, long have, long nh, long m, long nm, long w, long nw, long density, long nd, long kind, long nki);

    static native long wants(long g, long ng, long q, long nq, long global, long ngl, long flags, long nfl, long density, long nd, long kind, long nki, long status, long nst);

    static native long blocks(long g, long ng, long code, long nCode, long k, long nk, long regions, long nr, long noise, long nn, long tab, long nt, long perm, long np,
        long sp, long ns, long sf, long nf, long outs, long no, long flats, long nfl, long corners, long nc, long have, long nh, long m, long nm, long w, long nw, long density, long nd, long kind, long nki, int out, long q, long nq, int y0,
        long centre, long nce, long status, long nst, long global, long ngl, long flags, long nflg, long ore, long nore, long seeds, long nse, int barrier, long ids, long ni);

    static native long surface(long g, long ng, long code, long nCode, long k, long nk, long regions, long nr, long noise, long nn, long tab, long nt, long perm, long np,
        long sp, long ns, long sf, long nf, long r, long nrr, long outs, long no, long columns, long nco, long keep, long nke, long m, long nm, long w, long nw, long levels, long nl);

    static native long sections(long g, long ng, long ids, long ni, long traits, long nt, long raw, long nr, long kinds, long nk, long tops, long nto, long marks, long nm);

    /** Direct memory with its address, in elements of one size. */
    static final class Mem {
        final ByteBuffer b;
        final long at, n;

        Mem(int elements, int size) {
            b = ByteBuffer.allocateDirect(Math.max(1, elements) * size).order(ByteOrder.nativeOrder());
            at = Native.address(b);
            n = elements;
        }

        static Mem of(int[] v) { Mem m = new Mem(v.length, 4); m.b.asIntBuffer().put(v); return m; }
        static Mem of(double[] v) { Mem m = new Mem(v.length, 8); m.b.asDoubleBuffer().put(v); return m; }
        static Mem of(float[] v) { Mem m = new Mem(v.length, 4); m.b.asFloatBuffer().put(v); return m; }
        static Mem of(long[] v) { Mem m = new Mem(v.length, 8); m.b.asLongBuffer().put(v); return m; }
        static Mem of(byte[] v) { Mem m = new Mem(v.length, 1); m.b.put(v); return m; }
    }
}
