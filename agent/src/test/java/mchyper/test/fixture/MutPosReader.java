// Test fixture: reads a position's coordinates and writes only its own double field (no in-place write of the position).
package mchyper.test.fixture;

public class MutPosReader {
    public double last;

    public double read(MutPos p) {
        last = p.x + p.z;
        return last;
    }
}
