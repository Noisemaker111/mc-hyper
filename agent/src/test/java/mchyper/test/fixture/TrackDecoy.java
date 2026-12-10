// Test fixture: the same loop, but the out-of-range path has an unguarded side effect, so skipping it would change behaviour; the patch must leave it stock.
package mchyper.test.fixture;

import java.util.*;

public class TrackDecoy {
    public final List<Entry> entries = new ArrayList<Entry>();
    public int misses;

    public void move(TrackMob player) {
        for (Entry e : entries) e.updatePlayer(player);
    }

    public class Entry {
        final TrackMob entity;
        final Set<Object> seenBy = new HashSet<Object>();

        Entry(TrackMob entity) { this.entity = entity; }

        public void updatePlayer(TrackMob player) {
            TrackPos d = player.position().subtract(entity.position());
            double r = (double) (player.requested * 16);
            if (d.x * d.x + d.z * d.z <= r * r) seenBy.add(player.connection);
            else {
                misses++;
                seenBy.remove(player.connection);
            }
        }
    }
}
