// The game's own search for the entities in a box (EntitySectionStorage.getEntities, both forms), as creatures pushing, hunting and fleeing ask it:
// 1,300 creatures of several kinds in one crowd that move, cross sections, come and go, some of it while sections are hidden. See "Adding a family" in agent/README.md.
import java.util.*;
import net.minecraft.core.SectionPos;
import net.minecraft.util.AbortableIterationConsumer;
import net.minecraft.world.entity.*;
import net.minecraft.world.level.entity.*;
import net.minecraft.world.phys.*;

public class NearFamily {
  static final int MOBS = 1300, TICKS = 40, LAPS = 14;

  static class Walker extends Interaction { Walker() { super(null, null); } }
  static class Sheep extends Walker { }
  static class Wolf extends Walker { }
  static class Item extends Interaction { Item() { super(null, null); } }

  static long section(double x, double y, double z) { return SectionPos.asLong((int) Math.floor(x) >> 4, (int) Math.floor(y) >> 4, (int) Math.floor(z) >> 4); }

  static void put(Entity e, double x, double y, double z, double w, double h) {
    e.setPosRaw(x, y, z);
    e.setBoundingBox(new AABB(x - w / 2, y, z - w / 2, x + w / 2, y + h, z + w / 2));
  }

  public static void main(String[] a) throws Throwable {
    java.io.PrintStream out = System.out;
    MovementFamily.boot();
    Class<?>[] kinds = { Walker.class, Sheep.class, Wolf.class, Item.class };
    List<EntityTypeTest<Entity, ? extends Entity>> asked = List.of(EntityTypeTest.forClass(Walker.class), EntityTypeTest.forClass(Wolf.class), EntityTypeTest.forClass(Item.class), EntityTypeTest.forClass(LivingEntity.class), EntityTypeTest.forExactClass(Sheep.class));
    Entity[] mobs = new Entity[MOBS];
    for (int i = 0; i < MOBS; i++) mobs[i] = (Entity) TrackingFamily.entity((Class<? extends Entity>) kinds[i % 9 == 0 ? 3 : i % 3], EntityType.INTERACTION, i + 1);
    Meter m = null;
    Set<String> digests = new HashSet<>();
    long[] found = new long[3];
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      EntitySectionStorage<Entity> s = new EntitySectionStorage<>(Entity.class, k -> Visibility.TICKING);
      Random r = new Random(5);
      double[] x = new double[MOBS], y = new double[MOBS], z = new double[MOBS];
      long[] at = new long[MOBS];
      for (int i = 0; i < MOBS; i++) {
        put(mobs[i], x[i] = r.nextGaussian() * 18, y[i] = r.nextGaussian() * 6, z[i] = r.nextGaussian() * 18, 0.4 + i % 4 * 0.3, 0.9 + i % 3 * 0.5);
        s.getOrCreateSection(at[i] = section(x[i], y[i], z[i])).add(mobs[i]);
      }
      long[] seen = { 1 };
      Arrays.fill(found, 0);
      AbortableIterationConsumer<Entity> all = e -> { seen[0] = seen[0] * 31 + e.getId(); found[0]++; return AbortableIterationConsumer.Continuation.CONTINUE; };
      m.start();
      for (int t = 0; t < TICKS; t++) {
        for (int i = 0; i < MOBS; i++) {
          Entity e = mobs[i];
          put(e, x[i] += (r.nextDouble() - 0.5) * 0.6, y[i] += (r.nextDouble() - 0.5) * 0.2, z[i] += (r.nextDouble() - 0.5) * 0.6, 0.4 + i % 4 * 0.3, 0.9 + i % 3 * 0.5);
          long now = section(x[i], y[i], z[i]);
          if (now != at[i]) {
            s.getSection(at[i]).remove(e);
            s.getOrCreateSection(at[i] = now).add(e);
          }
          s.getEntities(e.getBoundingBox(), all); // who do I bump into
          if ((i + t) % 10 == 0) { // who is about: hunting, fleeing, picking up; every third wants only the first few
            int most = i % 3 == 0 ? 3 : Integer.MAX_VALUE;
            int[] n = { 0 };
            s.getEntities(asked.get((i + t) / 10 % asked.size()), e.getBoundingBox().inflate(6 + i % 11, 3, 6 + i % 11), o -> {
              seen[0] = seen[0] * 31 + o.getId();
              found[1]++;
              return ++n[0] >= most ? AbortableIterationConsumer.Continuation.ABORT : AbortableIterationConsumer.Continuation.CONTINUE;
            });
          }
        }
        for (int k = 0; k < 6; k++) { // a section goes out of sight or comes back, an entity leaves and joins again last
          int i = r.nextInt(MOBS);
          s.getSection(at[i]).updateChunkStatus(k % 3 == 0 ? Visibility.HIDDEN : Visibility.TICKING);
          s.getSection(at[i]).remove(mobs[i]);
          if (s.getSection(at[i]).isEmpty()) { s.remove(at[i]); found[2]++; }
          s.getOrCreateSection(at[i]).add(mobs[i]);
        }
      }
      m.stop();
      for (int i = 0; i < MOBS; i++) s.getSection(at[i]).remove(mobs[i]);
      digests.add(Long.toHexString(seen[0]));
    }
    System.setOut(out);
    for (long n : found) if (n == 0) throw new Error("a question never found anything: " + Arrays.toString(found));
    System.err.println("found: touching, about, sections emptied " + Arrays.toString(found));
    m.print("entity-tick.nearby-search", MOBS * TICKS, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
    System.exit(0);
  }
}
