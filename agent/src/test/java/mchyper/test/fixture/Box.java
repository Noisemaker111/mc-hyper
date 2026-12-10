// Fixture: axis-aligned box shape (six final doubles, intersect and move math).
package mchyper.test.fixture;

public class Box {
    public final double x0, y0, z0, x1, y1, z1;

    public Box(double a, double b, double c, double d, double e, double f) { x0 = a; y0 = b; z0 = c; x1 = d; y1 = e; z1 = f; }

    public Box(Vec a, Vec b) { this(a.x, a.y, a.z, b.x, b.y, b.z); }

    public boolean overlaps(Box o) { return x0 < o.x1 && x1 > o.x0 && y0 < o.y1 && y1 > o.y0 && z0 < o.z1 && z1 > o.z0; }

    public Box shift(double dx, double dy, double dz) { return new Box(x0 + dx, y0 + dy, z0 + dz, x1 + dx, y1 + dy, z1 + dz); }

    public double clipX(Box o, double d) {
        if (o.y1 <= y0 || o.y0 >= y1) return d;
        if (d > 0 && o.x1 <= x0) return Math.min(d, x0 - o.x1);
        return d;
    }

    static int uses(Box b) { return 0; }
}
