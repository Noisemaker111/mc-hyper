// Test fixture: another class that writes a position's coordinate in place (pass 2 must refuse while such a writer exists).
package mchyper.test.fixture;

public class MutPosUser {
    public static void nudge(MutPos p) { p.x += 1; }
}
