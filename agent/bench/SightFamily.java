// What a player can see of the advancements after one is done or undone (PlayerAdvancements.flushDirty's look at a tree), over one tree of recipes as large as a modpack's and
// smaller ones with hidden ones in them. Criteria are granted and revoked through the player and behind its back. See "Adding a family" in agent/README.md.
import java.lang.invoke.*;
import java.lang.reflect.Method;
import java.util.*;
import net.minecraft.advancements.*;
import net.minecraft.core.HolderSet;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.PlayerAdvancements;
import net.minecraft.world.item.*;

public class SightFamily {
  static final int PLAYERS = 8, CHANGES = 60, LAPS = 14;

  static AdvancementHolder make(String id, AdvancementHolder parent, int look) {
    Optional<DisplayInfo> shown = look == 0 ? Optional.empty() : Optional.of(new DisplayInfo(ItemStack.EMPTY, Component.literal(id), Component.literal(id), Optional.empty(), AdvancementType.TASK, false, false, look == 1));
    Map<String, Criterion<?>> two = new LinkedHashMap<>();
    for (String c : new String[] { "has_the_recipe", "has_item" }) two.put(c, net.minecraft.advancements.critereon.InventoryChangeTrigger.TriggerInstance.hasItems(new net.minecraft.world.level.ItemLike[0]));
    return new AdvancementHolder(ResourceLocation.parse("bench:" + id), new Advancement(Optional.ofNullable(parent).map(AdvancementHolder::id), shown, AdvancementRewards.EMPTY, two, look == 3 ? AdvancementRequirements.allOf(two.keySet()) : AdvancementRequirements.anyOf(two.keySet()), false));
  }

  public static void main(String[] a) throws Throwable {
    java.io.PrintStream out = System.out;
    MovementFamily.boot();
    Random place = new Random(5);
    AdvancementTree tree = new AdvancementTree();
    List<AdvancementHolder> all = new ArrayList<>();
    for (int k = 0; k < 6; k++) { // the first: every recipe hangs from its root, and none is shown
      List<AdvancementHolder> own = new ArrayList<>();
      own.add(make("root" + k, null, k == 0 ? 0 : 2));
      for (int i = 0; i < (k == 0 ? 6000 : 80); i++) own.add(make("a" + k + "_" + i, own.get(k == 0 ? 0 : place.nextInt(own.size())), k == 0 ? 0 : 1 + place.nextInt(9) % 4 % 3 + (i % 5 == 0 ? 1 : 0)));
      all.addAll(own);
    }
    tree.addAll(all);
    MethodHandles.Lookup in = MethodHandles.privateLookupIn(PlayerAdvancements.class, MethodHandles.lookup());
    MethodHandle look = in.unreflect(MovementFamily.open(PlayerAdvancements.class.getDeclaredMethod("updateTreeVisibility", AdvancementNode.class, Set.class, Set.class)));
    Meter m = null;
    Set<String> digests = new HashSet<>();
    long[] found = new long[3];
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      Random r = new Random(5);
      PlayerAdvancements[] players = new PlayerAdvancements[PLAYERS];
      for (int i = 0; i < PLAYERS; i++) {
        PlayerAdvancements p = players[i] = TrackingFamily.blank(PlayerAdvancements.class);
        TrackingFamily.set(p, PlayerAdvancements.class, "progress", new LinkedHashMap<>());
        for (String f : new String[] { "visible", "progressChanged", "rootsToUpdate" }) TrackingFamily.set(p, PlayerAdvancements.class, f, new HashSet<>());
        TrackingFamily.set(p, PlayerAdvancements.class, "tree", tree);
        for (AdvancementNode root : tree.roots()) look.invokeExact(p, root, (Set<AdvancementHolder>) new HashSet<AdvancementHolder>(), (Set<ResourceLocation>) new HashSet<ResourceLocation>()); // as when it joins
      }
      long seen = 1;
      m.start();
      for (int t = 0; t < CHANGES; t++) for (PlayerAdvancements p : players) {
        AdvancementHolder h = all.get(t % 3 == 0 ? r.nextInt(6001) : 6001 + r.nextInt(all.size() - 6001));
        AdvancementProgress is = p.getOrStartProgress(h);
        String c = r.nextBoolean() ? "has_item" : "has_the_recipe";
        if (r.nextInt(3) == 0) { if (is.revokeProgress(c)) found[0]++; } else if (r.nextInt(8) == 0) is.getCriterion(c).grant(); else is.grantProgress(c);
        Set<AdvancementHolder> more = new HashSet<>();
        Set<ResourceLocation> less = new HashSet<>();
        look.invokeExact(p, tree.get(h).root(), more, less);
        long now = 0; // the order hangs on where Java put the tree; the drop-in's own check compares it
        for (AdvancementHolder n : more) { found[1]++; now += n.id().hashCode() * 31L; }
        for (ResourceLocation n : less) { found[2]++; now -= n.hashCode() * 7L; }
        seen = seen * 31 + now;
      }
      m.stop();
      digests.add(Long.toHexString(seen));
    }
    System.setOut(out);
    for (long n : found) if (n == 0) throw new Error("something never happened: " + Arrays.toString(found));
    System.err.println("undone, shown, hidden " + Arrays.toString(found));
    m.print("entity-tick.advancement-sight", PLAYERS * CHANGES, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
    System.exit(0);
  }
}
