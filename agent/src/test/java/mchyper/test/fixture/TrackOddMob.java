// Test fixture: an entity class that overrides the position getter (reports a shifted position), so the field the barrier watches is not what stock reads; tracking pass 2 must run every pair of it stock.
package mchyper.test.fixture;

public class TrackOddMob extends TrackMob {
    public TrackOddMob(int id, double x, double z) { super(id, x, z); }

    @Override public TrackPos position() {
        TrackPos p = super.position();
        return new TrackPos(p.x + 300, p.y, p.z - 300);
    }
}
