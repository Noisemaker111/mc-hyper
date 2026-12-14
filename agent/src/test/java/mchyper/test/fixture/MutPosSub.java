// Test fixture: a subclass writing an inherited coordinate (the field reference names the subclass, not the declaring class).
package mchyper.test.fixture;

public class MutPosSub extends MutPos {
    public double w;

    public MutPosSub() { super(0, 0, 0); }

    public void shift() {
        this.z = 3;
        this.w = 1;
    }
}
