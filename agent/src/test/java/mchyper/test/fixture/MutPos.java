// Test fixture: a position whose coordinates are not final (as ATM10's Vec3 after Bumblezone's accessor), with in-place setters inside the class.
package mchyper.test.fixture;

public class MutPos {
    public double x, y, z;

    public MutPos(double x, double y, double z) {
        this.x = x;
        this.y = y;
        this.z = z;
    }

    public void setX(double v) { this.x = v; }

    public void setZ(double v) { this.z = v; }
}
