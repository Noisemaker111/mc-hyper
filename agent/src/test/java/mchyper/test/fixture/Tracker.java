// Fixture: entity tracker entry shape (watcher set, squared-distance add/remove, broadcast loop).
package mchyper.test.fixture;

import java.util.*;

public class Tracker {
    private final Set<Object> seen = new HashSet<Object>();
    private double x, z;
    private int range = 64;

    public void update(Vec p) {
        double dx = p.x - x, dz = p.z - z;
        if (dx * dx + dz * dz <= (double) (range * range)) seen.add(p);
        else seen.remove(p);
    }

    public void broadcast(Object packet) {
        for (Iterator<Object> it = seen.iterator(); it.hasNext(); ) it.next().hashCode();
    }
}
