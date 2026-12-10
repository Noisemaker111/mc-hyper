// Test fixture: an entity or player with a position (a private field written only through setPos, as the game's entity does), a requested view distance and a connection object (the watcher-set key).
package mchyper.test.fixture;

public class TrackMob {
    public final int id;
    public final Object connection = new Object();
    private TrackPos position;
    public int requested = 10;
    public boolean hidden;

    public TrackMob(int id, double x, double z) {
        this.id = id;
        this.position = new TrackPos(x, 64, z);
    }

    public TrackPos position() { return position; }

    public void setPos(TrackPos p) { this.position = p; }

    public boolean broadcastTo(TrackMob player) { return !hidden; }
}
