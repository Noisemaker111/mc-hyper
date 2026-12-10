// Test fixture: an immutable position with Vec3's arithmetic shape (subtract = add of negated components, fields set by the constructor).
package mchyper.test.fixture;

public class TrackPos {
    public final double x, y, z;

    public TrackPos(double x, double y, double z) {
        this.x = x;
        this.y = y;
        this.z = z;
    }

    public TrackPos subtract(TrackPos o) { return subtract(o.x, o.y, o.z); }

    public TrackPos subtract(double dx, double dy, double dz) { return add(-dx, -dy, -dz); }

    public TrackPos add(double dx, double dy, double dz) { return new TrackPos(x + dx, y + dy, z + dz); }
}
