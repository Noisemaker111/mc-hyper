// Real compiled bytecode fixtures matching 1.12.2 (Forge/MCP), 1.20.1 (Fabric Intermediary), and 1.21.1 (Mojang)
// for proving Structural bytecode discovery without hardcoded 1.21.1 ShapeHashes.
package mchyper.test.fixture;

public final class MultiVersionFixtures {
    private MultiVersionFixtures() {}

    /** 1.12.2 Forge AxisAlignedBB shape (6 double fields + intersects(DDDDDD)Z + intersects(Box)Z). */
    public static final class Aabb1122 {
        public final double minX, minY, minZ, maxX, maxY, maxZ;
        public Aabb1122(double x1, double y1, double z1, double x2, double y2, double z2) {
            this.minX = x1; this.minY = y1; this.minZ = z1; this.maxX = x2; this.maxY = y2; this.maxZ = z2;
        }
        public boolean intersects(double x1, double y1, double z1, double x2, double y2, double z2) {
            return this.minX < x2 && this.maxX > x1 && this.minY < y2 && this.maxY > y1 && this.minZ < z2 && this.maxZ > z1;
        }
        public boolean intersects(Aabb1122 other) {
            return this.intersects(other.minX, other.minY, other.minZ, other.maxX, other.maxY, other.maxZ);
        }
    }

    /** 1.20.1 Fabric Intermediary class_238 (obfuscated field/method names, identical AABB semantics). */
    public static final class Aabb1201Intermediary {
        public final double field_1323, field_1322, field_1321, field_1320, field_1325, field_1324;
        public Aabb1201Intermediary(double a, double b, double c, double d, double e, double f) {
            field_1323 = a; field_1322 = b; field_1321 = c; field_1320 = d; field_1325 = e; field_1324 = f;
        }
        public boolean method_1003(double x1, double y1, double z1, double x2, double y2, double z2) {
            return this.field_1323 < x2 && this.field_1320 > x1 && this.field_1322 < y2 && this.field_1325 > y1 && this.field_1321 < z2 && this.field_1324 > z1;
        }
    }

    /** 1.20.1 Fabric Intermediary class_4766 (LinearCongruentialGenerator.next). */
    public static final class ZoomLcg1201 {
        public static long method_24836(long seed, long salt) {
            seed *= seed * 6364136223846793005L + 1442695040888963407L;
            return seed + salt;
        }
    }

    public static final class Pos1201 {
        public final int x, y, z;
        public Pos1201(int x, int y, int z) { this.x = x; this.y = y; this.z = z; }
        public int method_10263() { return x; }
        public int method_10264() { return y; }
        public int method_10260() { return z; }
    }

    public interface BiomeSource1201 {
        String method_16359(int qx, int qy, int qz);
    }

    /** 1.20.1 Fabric Intermediary class_4543 (BiomeManager) with obfuscated field and method names. */
    public static final class ZoomManager1201 {
        private final BiomeSource1201 field_20640;
        private final long field_20641;

        public ZoomManager1201(BiomeSource1201 src, long seed) {
            this.field_20640 = src;
            this.field_20641 = seed;
        }

        public String method_22385(Pos1201 pos) {
            int i = pos.method_10263() - 2;
            int j = pos.method_10264() - 2;
            int k = pos.method_10260() - 2;
            int l = i >> 2, m = j >> 2, n = k >> 2;
            double d = (double) (i & 3) / 4.0, e = (double) (j & 3) / 4.0, f = (double) (k & 3) / 4.0;
            int o = 0;
            double g = Double.POSITIVE_INFINITY;
            for (int p = 0; p < 8; p++) {
                boolean bl = (p & 4) == 0, bl2 = (p & 2) == 0, bl3 = (p & 1) == 0;
                int q = bl ? l : l + 1, r = bl2 ? m : m + 1, s = bl3 ? n : n + 1;
                double h = bl ? d : d - 1.0, t = bl2 ? e : e - 1.0, u = bl3 ? f : f - 1.0;
                double v = method_22386(this.field_20641, q, r, s, h, t, u);
                if (g > v) { o = p; g = v; }
            }
            int p = (o & 4) == 0 ? l : l + 1;
            int q = (o & 2) == 0 ? m : m + 1;
            int r = (o & 1) == 0 ? n : n + 1;
            return this.field_20640.method_16359(p, q, r);
        }

        private static double method_22386(long seed, int x, int y, int z, double dx, double dy, double dz) {
            long l = ZoomLcg1201.method_24836(seed, x);
            l = ZoomLcg1201.method_24836(l, y);
            l = ZoomLcg1201.method_24836(l, z);
            l = ZoomLcg1201.method_24836(l, x);
            l = ZoomLcg1201.method_24836(l, y);
            l = ZoomLcg1201.method_24836(l, z);
            double d = method_22387(l);
            l = ZoomLcg1201.method_24836(l, seed);
            double e = method_22387(l);
            l = ZoomLcg1201.method_24836(l, seed);
            double f = method_22387(l);
            double ax = dx + d, ay = dy + e, az = dz + f;
            return az * az + ay * ay + ax * ax;
        }

        private static double method_22387(long l) {
            double d = (double) Math.floorMod(l >> 24, 1024) / 1024.0;
            return (d - 0.5) * 0.9;
        }
    }

    /** 1.20.1 Fabric Intermediary class_3980 (Cursor3D) shape. */
    public static final class CollideCursor1201 {
        private int x0, y0, z0, w, h, d, idx, total, x, y, z;
        public CollideCursor1201(int ax, int ay, int az, int bx, int by, int bz) {
            x0 = ax; y0 = ay; z0 = az; w = bx - ax + 1; h = by - ay + 1; d = bz - az + 1; total = w * h * d;
        }
        public boolean method_17963() {
            if (idx == total) return false;
            x = idx % w; int r = idx / w; y = r % h; z = r / h; idx++;
            return true;
        }
        public int method_22368() {
            int t = 0;
            if (x == 0 || x == w - 1) t++;
            if (y == 0 || y == h - 1) t++;
            if (z == 0 || z == d - 1) t++;
            return t;
        }
    }

    /** 1.20.1 Fabric Intermediary class_2841 (PalettedContainer) shape. */
    public static final class CollideContainer1201 {
        private final Object[] values = new Object[4096];
        public Object method_12321(int i) { return values[i]; }
        public void method_12328(int i, Object v) { values[i] = v; }
        public Object method_12336(int i, Object v) { Object old = values[i]; values[i] = v; return old; }
    }
}
