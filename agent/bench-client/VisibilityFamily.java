// The game's own question "is this entity on screen?" (EntityRenderDispatcher.shouldRender), asked of every entity once a frame: cows, zombies and dropped
// things walk about a camera that turns and moves; some are on a lead, some wear a dragon's head, some are drawn from anywhere, one kind has a renderer with a
// rule of its own. Entities, renderers and view are the game's classes. See "Adding a family" in agent/README.md.
import java.util.*;
import net.minecraft.client.renderer.culling.Frustum;
import net.minecraft.client.renderer.entity.*;
import net.minecraft.core.*;
import net.minecraft.util.AbortableIterationConsumer;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.animal.*;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.entity.monster.Zombie;
import net.minecraft.world.item.*;
import net.minecraft.world.level.entity.*;
import net.minecraft.world.phys.*;
import org.joml.*;

public class VisibilityFamily {
  static final int ALL = 240, FRAMES = 1500, LAPS = 14; // the recorded frame of ATM10 judges about as many

  /** A beam is drawn for as long as its other end is in sight. */
  static class Beam extends NoopRenderer<Entity> {
    Beam() { super(null); }
    @Override public boolean shouldRender(Entity e, Frustum f, double x, double y, double z) { return super.shouldRender(e, f, x, y, z) || f.isVisible(e.getBoundingBox().move(0, 0, 30)); }
  }

  static void put(Entity e, double x, double y, double z) {
    e.setPosRaw(x, y, z);
    double w = e instanceof ItemEntity ? 0.125 : e instanceof Cow ? 0.45 : 0.3, h = e instanceof ItemEntity ? 0.25 : e instanceof Cow ? 1.4 : 1.95;
    e.setBoundingBox(new AABB(x - w, y, z - w, x + w, y + h, z + w));
  }

  static long section(Entity e) { return SectionPos.asLong(e.getBlockX() >> 4, e.getBlockY() >> 4, e.getBlockZ() >> 4); }

  public static void main(String[] a) throws Throwable {
    java.io.PrintStream out = System.out;
    MovementFamily.boot();
    EntityRenderDispatcher d = TrackingFamily.blank(EntityRenderDispatcher.class);
    Map<EntityType<?>, EntityRenderer<?>> renderers = new HashMap<>();
    for (EntityType<?> t : List.of(EntityType.COW, EntityType.ZOMBIE, EntityType.ITEM)) renderers.put(t, TrackingFamily.blank(NoopRenderer.class));
    renderers.put(EntityType.PIG, TrackingFamily.blank(Beam.class));
    TrackingFamily.set(d, EntityRenderDispatcher.class, "renderers", com.google.common.collect.ImmutableMap.copyOf(renderers));
    Entity[] all = new Entity[ALL];
    for (int i = 0; i < ALL; i++) {
      Entity e = all[i] = i % 4 == 0 ? TrackingFamily.entity(ItemEntity.class, EntityType.ITEM, i + 1) : i % 4 == 1 ? TrackingFamily.entity(Zombie.class, EntityType.ZOMBIE, i + 1)
        : i % 12 == 2 ? TrackingFamily.entity(Pig.class, EntityType.PIG, i + 1) : TrackingFamily.entity(Cow.class, EntityType.COW, i + 1);
      if (e instanceof Mob) {
        NonNullList<ItemStack> worn = NonNullList.withSize(4, ItemStack.EMPTY);
        if (i % 20 == 1) worn.set(3, new ItemStack(Items.DRAGON_HEAD));
        TrackingFamily.set(e, Mob.class, "armorItems", worn);
      }
      e.noCulling = i % 40 == 3;
    }
    for (int i = 11; i < ALL; i += 24) if (all[i] instanceof Cow) { // led by another, which may be on screen when it is not
      var by = Leashable.LeashData.class.getDeclaredConstructor(Entity.class);
      by.setAccessible(true);
      TrackingFamily.set(all[i], Mob.class, "leashData", by.newInstance(all[i - 10]));
    }
    Entity.setViewScale(1);
    Meter m = null;
    Set<String> digests = new HashSet<>();
    long shown = 0, led = 0;
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      EntitySectionStorage<Entity> s = new EntitySectionStorage<>(Entity.class, k -> Visibility.TICKING);
      java.util.Random r = new java.util.Random(5);
      long[] at = new long[ALL];
      for (int i = 0; i < ALL; i++) {
        put(all[i], r.nextGaussian() * 30, 64 + r.nextGaussian() * 5, r.nextGaussian() * 30);
        s.getOrCreateSection(at[i] = section(all[i])).add(all[i]);
      }
      long seen = 1;
      shown = led = 0;
      m.start0(true);
      m.pause();
      for (int f = 0; f < FRAMES; f++) {
        if (f % 10 == 0) for (int i = 0; i < ALL; i++) { // a tick: everything moves, and somebody looks around
          Entity e = all[i];
          put(e, e.getX() + r.nextGaussian() * 0.1, e.getY(), e.getZ() + r.nextGaussian() * 0.1);
          long now = section(e);
          if (now != at[i]) { s.getSection(at[i]).remove(e); s.getOrCreateSection(at[i] = now).add(e); }
        }
        if (f % 10 == 0) s.getEntities(new AABB(-1, 63, -1, 1, 66, 1), e -> AbortableIterationConsumer.Continuation.CONTINUE);
        double cx = 8 * java.lang.Math.sin(f * 0.01), cy = 66, cz = 8 * java.lang.Math.cos(f * 0.013);
        Matrix4f view = new Matrix4f().rotation(new Quaternionf().rotationYXZ(f * 0.02f, 0.3f * (float) java.lang.Math.sin(f * 0.05), 0).conjugate());
        Frustum eye = new Frustum(view, new Matrix4f().perspective(1.22f, 16f / 9, 0.05f, 768));
        eye.prepare(cx, cy, cz);
        m.start();
        for (int i = 0; i < ALL; i++) {
          boolean on = d.shouldRender(all[i], eye, cx, cy, cz);
          seen = seen * 31 + (on ? i + 1 : 0);
          if (on) shown++;
        }
        m.pause();
      }
      m.stop0();
      for (int i = 0; i < ALL; i++) s.getSection(at[i]).remove(all[i]);
      digests.add(Long.toHexString(seen));
    }
    System.setOut(out);
    System.err.println("on screen: " + shown + " of " + (long) ALL * FRAMES);
    m.print("client-frame.entity-visibility", FRAMES, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
    System.exit(0);
  }
}
