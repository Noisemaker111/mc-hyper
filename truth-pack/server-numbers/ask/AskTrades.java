import java.nio.file.Path;
import java.util.*;
import java.util.stream.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.ai.gossip.*;
import net.minecraft.world.entity.npc.*;
import net.minecraft.world.item.trading.*;

/** What every villager and wandering trader offers: each entry of the game's own tables, rolled with set seeds by a villager of each land, and
 *  how word of a player grows, fades and is passed on. */
final class AskTrades {
    static String said(MerchantOffer o) {
        return o == null ? "none" : Watch.stack(o.getBaseCostA()) + (o.getCostB().isEmpty() ? "" : "," + Watch.stack(o.getCostB())) + ">" + Watch.stack(o.getResult()) + "|uses:" + o.getMaxUses() + "|xp:" + o.getXp() + "|dearer:" + Watch.number(o.getPriceMultiplier()) + "|pays-xp:" + o.shouldRewardExp();
    }
    static void offers(String of, VillagerTrades.ItemListing[] all, VillagerProfession job, int stage) throws Exception {
        for (int n = 0; n < all.length; n++) {
            var it = all[n];
            String thing = "trade/" + (of + " " + n + " " + it.getClass().getSimpleName()).replace(' ', '~');
            var had = new HashSet<String>();
            for (VillagerType land : BuiltInRegistries.VILLAGER_TYPE) for (int s = 0; s < 12; s++) {
                long seed = Scene.seed(s);
                String told = Watch.thrice("trade", () -> {
                    try {
                        Entity who = AskMobs.make(job == null ? EntityType.WANDERING_TRADER : EntityType.VILLAGER, seed, 0, 0);
                        if (who instanceof Villager v) v.setVillagerData(new VillagerData(land, job, stage));
                        AskMobs.dice(who, seed);
                        return new TreeMap<>(Map.of("offer", said(it.getOffer(who, who.getRandom()))));
                    } finally { AskMobs.clean(); }
                });
                // Another land is asked about where it makes a difference.
                if (told == null || !had.add(told)) continue;
                Scene.question(thing, "seed=" + seed + (job == null ? "" : " land=" + BuiltInRegistries.VILLAGER_TYPE.getKey(land).getPath()), told);
            }
        }
    }
    static String word(GossipContainer g, UUID of) {
        var by = g.getGossipEntries().getOrDefault(of, new it.unimi.dsi.fastutil.objects.Object2IntOpenHashMap<>());
        return Arrays.stream(GossipType.values()).filter(by::containsKey).map(t -> t.getSerializedName() + ":" + by.getInt(t)).collect(Collectors.joining(",", "[", "]"));
    }
    static void gossip() throws Exception {
        UUID me = new UUID(1, 1);
        for (GossipType t : GossipType.values()) {
            String thing = "gossip/" + t.getSerializedName();
            for (int amount : new int[] { 1, 5, 20, 25, 30, 100, 200 }) {
                var g = new GossipContainer(); var said = new ArrayList<String>();
                for (int n = 0; n < 4; n++) { g.add(me, t, amount); said.add(word(g, me)); }
                Scene.question(thing, "asked=add amount=" + amount + " times=4", String.join("+", said) + "=" + g.getReputation(me, x -> true));
                said.clear();
                for (int n = 0; n < 6; n++) { g.decay(); said.add(word(g, me)); }
                Scene.question(thing, "asked=fade amount=" + amount + " times=4 days=6", String.join("+", said));
                var from = new GossipContainer(); for (int n = 0; n < 4; n++) from.add(me, t, amount);
                var to = new GossipContainer(); to.transferFrom(from, net.minecraft.util.RandomSource.create(7), 10);
                Scene.question(thing, "asked=pass amount=" + amount + " times=4 seed=7 most=10", word(to, me));
            }
        }
    }
    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        AskMobs.level = Scene.level;
        Scene.open("trades", args[0]);
        new Scene().fill(-4, -1, -4, 4, -1, 4, net.minecraft.world.level.block.Blocks.STONE.defaultBlockState()).lay();
        VillagerTrades.TRADES.forEach((who, levels) -> levels.int2ObjectEntrySet().stream().sorted(Comparator.comparingInt(l -> l.getIntKey())).forEach(l -> { try { offers(who.name() + " " + l.getIntKey(), l.getValue(), who, l.getIntKey()); } catch (Exception e) { throw new RuntimeException(e); } }));
        for (var l : VillagerTrades.WANDERING_TRADER_TRADES.int2ObjectEntrySet()) offers("wandering_trader " + l.getIntKey(), l.getValue(), null, 0);
        gossip();
        Watch.refused.forEach((k, n) -> System.out.println("vanilla cannot: " + n + "x " + k));
        System.out.println(Watch.unsteady + " values hang on dice no seed reaches");
        Scene.close("trades");
        Runtime.getRuntime().halt(0);
    }
}
