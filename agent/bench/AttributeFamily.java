// The questions a creature's tick asks of its attributes (AttributeMap.getInstance and getValue), over the game's own kinds of creature: gravity, step height, speed and breath
// each tick, by the game's names for them and by the second kind of name NeoForge gives mods. Now and then a modifier comes or goes. See "Adding a family" in agent/README.md.
import java.util.*;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.ai.attributes.*;

public class AttributeFamily {
  static final int MOBS = 1300, TICKS = 40, LAPS = 14;

  public static void main(String[] a) throws Throwable {
    java.io.PrintStream out = System.out;
    MovementFamily.boot();
    // NeoForge's own mod registers these; no mod runs here
    for (Object own : new Object[] { net.neoforged.neoforge.common.NeoForgeMod.SWIM_SPEED, net.neoforged.neoforge.common.NeoForgeMod.NAMETAG_DISTANCE, net.neoforged.neoforge.common.NeoForgeMod.CREATIVE_FLIGHT })
      TrackingFamily.set(own, net.neoforged.neoforge.registries.DeferredHolder.class, "holder", Holder.direct(new RangedAttribute("bench." + own, 1, 0, 1024)));
    List<AttributeSupplier> kinds = new ArrayList<>();
    for (EntityType<?> t : List.of(EntityType.ZOMBIE, EntityType.VILLAGER, EntityType.COW, EntityType.WOLF, EntityType.GOAT, EntityType.CREEPER, EntityType.HORSE, EntityType.DOLPHIN, EntityType.IRON_GOLEM, EntityType.PLAYER)) kinds.add(DefaultAttributes.getSupplier((EntityType<? extends LivingEntity>) t));
    List<Holder<Attribute>> values = new ArrayList<>(List.of(Attributes.GRAVITY, Attributes.STEP_HEIGHT, Attributes.MOVEMENT_SPEED, Attributes.MAX_HEALTH, Attributes.SCALE, Attributes.SAFE_FALL_DISTANCE)),
      instances = new ArrayList<>(List.of(Attributes.OXYGEN_BONUS, Attributes.MOVEMENT_SPEED, Attributes.ARMOR, Attributes.ATTACK_DAMAGE, Attributes.FLYING_SPEED));
    for (List<Holder<Attribute>> l : List.of(values, instances)) for (int i = 1; i < l.size(); i += 3) l.set(i, net.neoforged.neoforge.registries.DeferredHolder.create(l.get(i).unwrapKey().get()));
    if (BuiltInRegistries.ATTRIBUTE.size() < 20) throw new Error("no attributes");
    ResourceLocation id = ResourceLocation.parse("bench:quick");
    Meter m = null;
    Set<String> digests = new HashSet<>();
    long[] found = new long[3];
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      Random r = new Random(5);
      AttributeMap[] mobs = new AttributeMap[MOBS];
      for (int i = 0; i < MOBS; i++) mobs[i] = new AttributeMap(kinds.get(i % kinds.size()));
      long seen = 1;
      m.start();
      for (int t = 0; t < TICKS; t++) {
        for (int i = 0; i < MOBS; i++) {
          AttributeMap e = mobs[i];
          for (int k = 0; k < 5; k++) {
            Holder<Attribute> h = values.get((k + i) % values.size());
            seen = seen * 31 + Double.doubleToLongBits(e.getValue(h));
          }
          for (int k = 0; k < 5; k++) {
            AttributeInstance is = e.getInstance(instances.get(k));
            if (is == null) { found[0]++; seen = seen * 31 + 7; } else seen = seen * 31 + Double.doubleToLongBits(is.getValue());
          }
        }
        for (int i = 0; i < 60; i++) {
          AttributeInstance is = mobs[r.nextInt(MOBS)].getInstance(Attributes.MOVEMENT_SPEED);
          if (is.hasModifier(id)) { is.removeModifier(id); found[1]++; } else { is.addTransientModifier(new AttributeModifier(id, 0.1, AttributeModifier.Operation.ADD_MULTIPLIED_BASE)); found[2]++; }
        }
      }
      m.stop();
      for (AttributeMap e : mobs) for (net.minecraft.nbt.Tag made : e.save()) seen += made.hashCode(); // what was made of them; their order hangs on where Java put the names
      digests.add(Long.toHexString(seen));
    }
    System.setOut(out);
    for (long n : found) if (n == 0) throw new Error("something never happened: " + Arrays.toString(found));
    m.print("entity-tick.attribute-lookup", MOBS * TICKS, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
    System.exit(0);
  }
}
