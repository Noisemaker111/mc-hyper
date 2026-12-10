// Test fixture: 1.18+'s tracking shape (ChunkMap.move over TrackedEntity.updatePlayer) in miniature; Tests runs it stock and patched and compares every add/remove.
package mchyper.test.fixture;

import java.util.*;

public class TrackWorld {
    public final Map<Integer, Entry> entries = new HashMap<Integer, Entry>();
    public final List<String> events = new ArrayList<String>();
    public int viewDistance = 8;

    int playerViewDistance(TrackMob player) { return Math.max(2, Math.min(player.requested, viewDistance)); }

    public Entry track(TrackMob m, int range) {
        Entry e = new Entry(m, range);
        entries.put(m.id, e);
        return e;
    }

    public void move(TrackMob player) {
        for (Entry e : entries.values()) {
            if (e.entity == player) continue;
            e.updatePlayer(player);
        }
    }

    public int seen(TrackMob player) {
        int n = 0;
        for (Entry e : entries.values()) if (e.seenBy.contains(player.connection)) n++;
        return n;
    }

    public class Entry {
        final TrackMob entity;
        final int range;
        private final Set<Object> seenBy = Collections.newSetFromMap(new IdentityHashMap<Object, Boolean>());

        Entry(TrackMob entity, int range) {
            this.entity = entity;
            this.range = range;
        }

        int effectiveRange() { return range; }

        public void updatePlayer(TrackMob player) {
            if (player == this.entity) return;
            TrackPos d = player.position().subtract(this.entity.position());
            int view = playerViewDistance(player);
            double r = (double) Math.min(effectiveRange(), view * 16);
            double d1 = d.x * d.x + d.z * d.z;
            double d2 = r * r;
            boolean in = d1 <= d2 && entity.broadcastTo(player);
            if (in) {
                if (seenBy.add(player.connection)) events.add("+" + entity.id + "/" + player.id);
            } else if (seenBy.remove(player.connection)) {
                events.add("-" + entity.id + "/" + player.id);
            }
        }
    }
}
