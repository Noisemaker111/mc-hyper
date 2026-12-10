// Fixture decoy: six doubles but mutable and no box math; must not be taken for the box.
package mchyper.test.fixture;

public class DecoyBox {
    public double a, b, c, d, e, f;

    public DecoyBox(double a, double b, double c, double d, double e, double f) { this.a = a; }

    public DecoyBox set(double x, double y, double z) { a = x; return this; }
}
