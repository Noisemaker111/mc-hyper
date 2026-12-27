// Sodium's own cache of chunk section copies, swept once a frame (ClonedChunkSectionCache.cleanup), full as it is while land loads. Entries are given stamps
// that let them run out during the run; after every sweep the ones left must be exactly those whose time is not up. See "Adding a family" in agent/README.md.
import it.unimi.dsi.fastutil.longs.*;
import java.lang.reflect.Field;
import java.util.*;
import net.caffeinemc.mods.sodium.client.world.cloned.*;
import net.minecraft.core.SectionPos;

public class CacheSweepFamily {
  static final int FULL = 512, FRAMES = 1500, EACH = 16, LAPS = 10, SPREAD = 64;
  static final long AGE = 5_000_000_000L;

  static Field open(String name) throws Exception {
    Field f = ClonedChunkSectionCache.class.getDeclaredField(name);
    f.setAccessible(true);
    return f;
  }

  /** Entries that are gone too early or there too late. */
  static int wrong(ClonedChunkSectionCache c, Long2ReferenceLinkedOpenHashMap<ClonedChunkSection> in, ClonedChunkSection[] copies, long now) {
    int n = 0;
    for (int i = 0; i < FULL; i++) if (now > copies[i].getLastUsedTimestamp() + AGE == (in.get(SectionPos.asLong(i & 15, i >> 4, 3)) == copies[i])) n++;
    return n;
  }

  @SuppressWarnings("unchecked")
  public static void main(String[] a) throws Throwable {
    java.io.PrintStream out = System.out;
    MovementFamily.boot();
    System.setOut(out);
    Field entries = open("positionToEntry"), time = open("time");
    ClonedChunkSection[] copies = new ClonedChunkSection[FULL];
    for (int i = 0; i < FULL; i++) copies[i] = TrackingFamily.blank(ClonedChunkSection.class);
    Meter m = null;
    long wrong = 0, ran = 0;
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      ClonedChunkSectionCache c = new ClonedChunkSectionCache(null);
      Long2ReferenceLinkedOpenHashMap<ClonedChunkSection> in = (Long2ReferenceLinkedOpenHashMap<ClonedChunkSection>) entries.get(c);
      long start = System.nanoTime();
      for (int i = 0; i < FULL; i++) {
        // most are fresh; the first ones run out one after another, a fifth of a millisecond apart
        copies[i].setLastUsedTimestamp(i < SPREAD ? start - AGE + 2_000_000 + i * 200_000L : start);
        in.put(SectionPos.asLong(i & 15, i >> 4, 3), copies[i]);
      }
      m.start0(true);
      m.pause();
      for (int f = 0; f < FRAMES; f++) {
        m.start();
        for (int k = 0; k < EACH; k++) c.cleanup(); // together, or the clock costs more than what it times
        m.pause();
        if (f % 5 == 0) c.acquire(f / 5 % 16, 10 + f % 7, 3); // a rebuild uses one again
        wrong += wrong(c, in, copies, time.getLong(c));
      }
      m.stop0();
      while (System.nanoTime() - start < 20_000_000) Thread.onSpinWait(); // the last of them run out
      c.cleanup();
      wrong += wrong(c, in, copies, time.getLong(c));
      ran += FULL - in.size();
    }
    if (ran != (long) LAPS * SPREAD) throw new Error(ran + " entries ran out, not " + LAPS * SPREAD);
    m.print("client-frame.cache-sweep", FRAMES * EACH, wrong == 0 ? "every-sweep-right" : wrong + "-wrong");
    System.exit(0);
  }
}
