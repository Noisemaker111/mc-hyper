// Test fixture: the same loop, but the range compare sits in a retry loop that can run it again with another bound, so neither skipping the pair nor running a copy with that compare fixed is exact; the patch must leave it stock.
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
            for (int k = 0; k < 2; k++) {
                TrackPos d = player.position().subtract(entity.position());
                double r = (double) ((player.requested * 16) << k);
                if (d.x * d.x + d.z * d.z <= r * r) {
                    seenBy.add(player.connection);
                    return;
                }
            }
            misses++;
            seenBy.remove(player.connection);
        }
    }
}
