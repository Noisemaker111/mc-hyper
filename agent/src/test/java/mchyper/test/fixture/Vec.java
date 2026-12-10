// Fixture: 3D vector shape (three final doubles, distance math).
package mchyper.test.fixture;

public class Vec {
    public final double x, y, z;

    public Vec(double x, double y, double z) { this.x = x; this.y = y; this.z = z; }

    public Vec plus(double dx, double dy, double dz) { return new Vec(x + dx, y + dy, z + dz); }

    public double distSq(Vec o) { double a = o.x - x, b = o.y - y, c = o.z - z; return a * a + b * b + c * c; }
}
