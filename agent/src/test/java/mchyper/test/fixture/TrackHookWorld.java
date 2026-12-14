// Test fixture: TrackWorld's tracker as mods leave it in ATM10: two hooks rewrite the in-range flag after the range compare (a camera view or a nearby watched block keeps a far pair tracked; some entities are always tracked), one with per-pair work over a list, as SecurityCraft's BlockEntityTracker and Ars Nouveau's camera hooks do. Every hook call is counted and hashed in order, so a test sees that each one ran for every pair stock ran it for.
package mchyper.test.fixture;

import java.util.*;

public class TrackHookWorld {
    public final Map<Integer, Entry> entries = new HashMap<Integer, Entry>();
    public final List<String> events = new ArrayList<String>();
    public int viewDistance = 8;
    /** Watched spots: an entity within the pair's range of one is tracked by every player (BlockEntityTracker-style). */
    public final List<TrackPos> frames = new ArrayList<TrackPos>();
    /** A player's camera: entities within the pair's range of it (a square) are tracked by that player at any distance. */
    public final Map<TrackMob, TrackPos> cameras = new IdentityHashMap<TrackMob, TrackPos>();
    /** Entities every player tracks wherever they are. */
    public final Set<Integer> always = new HashSet<Integer>();
    public long hookCalls, hookHash;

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
            in = cameraHook(in, player, r);
            in = alwaysHook(in, player, r);
            if (in) {
                if (seenBy.add(player.connection)) events.add("+" + entity.id + "/" + player.id);
            } else if (seenBy.remove(player.connection)) {
                events.add("-" + entity.id + "/" + player.id);
            }
        }

        private boolean cameraHook(boolean in, TrackMob player, double r) {
            hookCalls++;
            hookHash = hookHash * 31 + entity.id * 1009L + player.id;
            if (in) return true;
            TrackPos at = entity.position();
            int reach = (int) r;
            for (TrackPos f : frames) if (Math.abs(f.x - at.x) <= reach && Math.abs(f.z - at.z) <= reach) return true;
            TrackPos cam = cameras.get(player);
            if (cam == null) return false;
            TrackPos c = cam.subtract(at);
            return c.x >= -r && c.x <= r && c.z >= -r && c.z <= r;
        }

        public boolean alwaysHook(boolean in, TrackMob player, double r) {
            hookCalls++;
            hookHash = hookHash * 31 + 7;
            return always.contains(entity.id) || in;
        }
    }
}
