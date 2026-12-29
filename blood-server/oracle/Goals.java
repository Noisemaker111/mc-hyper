// Writes ../mc-proto/goals_1211.blood: the goals every kind of mob registers, in the order it registers
// them, each with the numbers its constructor was given, read off the object vanilla itself made.
//   javac -d <dir> -cp <mojang-named 1.21.1 jar>:<its libraries> Goals.java ../../truth-pack/server-numbers/ask/*.java
//   java -cp <dir>:<the same> Goals <out.blood>
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.ai.goal.*;

public class Goals {
    static Object field(Object on, Class<?> in, String name) throws Exception {
        var f = in.getDeclaredField(name);
        f.setAccessible(true);
        return f.get(on);
    }

    static int environmental(net.minecraft.tags.TagKey<net.minecraft.world.damagesource.DamageType> tag) {
        return tag == net.minecraft.tags.DamageTypeTags.PANIC_ENVIRONMENTAL_CAUSES ? 1 : 0;
    }

    /** What tells one registration of a goal from another of the same class; empty where nothing does. */
    static String numbers(Goal g) throws Exception {
        var ownType = g.getClass();
        switch (ownType.getSimpleName()) {
            case "LongDistancePatrolGoal": return field(g, ownType, "speedModifier") + "," + field(g, ownType, "leaderSpeedModifier");
            case "RaiderMoveThroughVillageGoal": return field(g, ownType, "speedModifier") + "," + field(g, ownType, "distanceToPoi");
            case "HoldGroundAttackGoal": return "" + field(g, ownType, "hostileRadiusSqr");
        }
        if (g instanceof FollowOwnerGoal) return field(g, FollowOwnerGoal.class, "speedModifier") + "," +
            field(g, FollowOwnerGoal.class, "startDistance") + "," + field(g, FollowOwnerGoal.class, "stopDistance");
        if (g instanceof RangedAttackGoal) return field(g, RangedAttackGoal.class, "speedModifier") + "," +
            field(g, RangedAttackGoal.class, "attackRadius") + "," + field(g, RangedAttackGoal.class, "attackIntervalMin") + "," + field(g, RangedAttackGoal.class, "attackIntervalMax");
        if (g instanceof LeapAtTargetGoal) return "" + field(g, LeapAtTargetGoal.class, "yd");
        if (g instanceof RandomStandGoal) return "" + field(g, RandomStandGoal.class, "nextStand");
        if (g instanceof MoveTowardsRestrictionGoal) return "" + field(g, MoveTowardsRestrictionGoal.class, "speedModifier");
        if (g instanceof RunAroundLikeCrazyGoal) return "" + field(g, RunAroundLikeCrazyGoal.class, "speedModifier");
        if (g instanceof FleeSunGoal) return "" + field(g, FleeSunGoal.class, "speedModifier");
        if (g instanceof MeleeAttackGoal) return field(g, MeleeAttackGoal.class, "speedModifier") + "," +
            ((boolean) field(g, MeleeAttackGoal.class, "followingTargetEvenIfNotSeen") ? 1 : 0);
        if (g instanceof LookAtPlayerGoal l) {
            var whom = (Class<?>) field(l, LookAtPlayerGoal.class, "lookAtType");
            return whom.getSimpleName() + "," + field(l, LookAtPlayerGoal.class, "lookDistance") + "," + field(l, LookAtPlayerGoal.class, "probability")
                + "," + ((boolean) field(l, LookAtPlayerGoal.class, "onlyHorizontal") ? 1 : 0);
        }
        // How near is too near, the two paces, and every kind of those it keeps away from.
        if (g instanceof AvoidEntityGoal<?> avoid) {
            var base = AvoidEntityGoal.class;
            var whom = (Class<?>) field(avoid, base, "avoidClass");
            @SuppressWarnings("unchecked") var kind = (java.util.function.Predicate<LivingEntity>) field(avoid, base, "avoidPredicate");
            @SuppressWarnings("unchecked") var on = (java.util.function.Predicate<LivingEntity>) field(avoid, base, "predicateOnAvoidEntity");
            var shunned = new StringJoiner("+");
            if (whom.isAssignableFrom(net.minecraft.world.entity.player.Player.class)) shunned.add("player");
            for (EntityType<?> other : BuiltInRegistries.ENTITY_TYPE) {
                if (other == EntityType.PLAYER || !(other.create(Vanilla.level) instanceof LivingEntity it) || !whom.isInstance(it)) continue;
                if (kind.test(it) && on.test(it)) shunned.add(BuiltInRegistries.ENTITY_TYPE.getKey(other).getPath());
            }
            return field(avoid, base, "maxDist") + "," + field(avoid, base, "walkSpeedModifier") + "," + field(avoid, base, "sprintSpeedModifier") + "," + shunned;
        }
        // Speed, whether a sudden move scares it off, and everything that lures it.
        if (g instanceof TemptGoal tempt) {
            @SuppressWarnings("unchecked") var items = (java.util.function.Predicate<net.minecraft.world.item.ItemStack>) field(g, TemptGoal.class, "items");
            var lures = new StringJoiner("+");
            for (var item : BuiltInRegistries.ITEM) if (items.test(new net.minecraft.world.item.ItemStack(item))) lures.add(BuiltInRegistries.ITEM.getKey(item).getPath());
            return field(tempt, TemptGoal.class, "speedModifier") + "," + ((boolean) field(tempt, TemptGoal.class, "canScare") ? 1 : 0) + "," + lures;
        }
        if (g instanceof BreedGoal) return "" + field(g, BreedGoal.class, "speedModifier");
        if (g instanceof FollowParentGoal) return "" + field(g, FollowParentGoal.class, "speedModifier");
        // Speed, then whether only the world's own harm frightens it, grown and young.
        if (g instanceof PanicGoal panic) {
            @SuppressWarnings("unchecked") var causes = (java.util.function.Function<PathfinderMob, net.minecraft.tags.TagKey<net.minecraft.world.damagesource.DamageType>>) field(g, PanicGoal.class, "panicCausingDamageTypes");
            var mob = (PathfinderMob) field(g, PanicGoal.class, "mob");
            String told = field(g, PanicGoal.class, "speedModifier") + "," + environmental(causes.apply(mob));
            if (!(mob instanceof AgeableMob young)) return told + "," + environmental(causes.apply(mob));
            young.setAge(-24000);
            told += "," + environmental(causes.apply(mob));
            young.setAge(0);
            return told;
        }
        if (g instanceof RandomStrollGoal) {
            return field(g, RandomStrollGoal.class, "speedModifier") + "," + field(g, RandomStrollGoal.class, "interval") + ","
                + ((boolean) field(g, RandomStrollGoal.class, "checkNoActionTime") ? 1 : 0) + ","
                + (g instanceof WaterAvoidingRandomStrollGoal ? field(g, WaterAvoidingRandomStrollGoal.class, "probability") : "-1");
        }
        if (g instanceof net.minecraft.world.entity.ai.goal.target.TargetGoal t) {
            var base = net.minecraft.world.entity.ai.goal.target.TargetGoal.class;
            String told = ((boolean) field(t, base, "mustSee") ? 1 : 0) + "," + ((boolean) field(t, base, "mustReach") ? 1 : 0) + "," + field(t, base, "unseenMemoryTicks");
            if (g instanceof net.minecraft.world.entity.ai.goal.target.NearestAttackableTargetGoal<?> n) {
                var own = net.minecraft.world.entity.ai.goal.target.NearestAttackableTargetGoal.class;
                told += "," + ((Class<?>) field(n, own, "targetType")).getSimpleName() + "," + field(n, own, "randomInterval");
            }
            if (g instanceof net.minecraft.world.entity.ai.goal.target.HurtByTargetGoal h) {
                var own = net.minecraft.world.entity.ai.goal.target.HurtByTargetGoal.class;
                var skip = new StringJoiner("+");
                for (Class<?> c : (Class<?>[]) field(h, own, "toIgnoreDamage")) skip.add(c.getSimpleName());
                told += "," + ((boolean) field(h, own, "alertSameType") ? 1 : 0) + "," + skip;
            }
            return told;
        }
        return "";
    }

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        var rows = new ArrayList<String>();
        // What each walker's navigation can do: `kind floats,doors,fall,type:cost…`, the costs that are not the type's own.
        var walkers = new ArrayList<String>();
        var controls = new ArrayList<String>();
        for (EntityType<?> t : BuiltInRegistries.ENTITY_TYPE) {
            if (t == EntityType.PLAYER || !(t.create(Vanilla.level) instanceof Mob m)) continue;
            String name = BuiltInRegistries.ENTITY_TYPE.getKey(t).getPath();
            controls.add(name + " " + m.getHeadRotSpeed() + "," + m.getMaxHeadXRot() + "," + m.getMaxHeadYRot()
                + "," + (m instanceof NeutralMob ? 1 : 0) + "," + m.getNavigation().getClass().getSimpleName());
            if (m.getNavigation() instanceof net.minecraft.world.entity.ai.navigation.GroundPathNavigation ||
                m.getNavigation() instanceof net.minecraft.world.entity.ai.navigation.WaterBoundPathNavigation) {
                var told = new StringJoiner(",");
                told.add(m.getNavigation().canFloat() ? "1" : "0").add(m.getNavigation().getNodeEvaluator().canOpenDoors() ? "1" : "0").add("" + m.getMaxFallDistance());
                for (var kind : net.minecraft.world.level.pathfinder.PathType.values()) if (m.getPathfindingMalus(kind) != kind.getMalus()) told.add(kind.ordinal() + ":" + m.getPathfindingMalus(kind));
                walkers.add(name + " " + told);
            }
            for (String list : List.of("does", "targets")) {
                var selector = (GoalSelector) field(m, Mob.class, list.equals("does") ? "goalSelector" : "targetSelector");
                for (WrappedGoal g : selector.getAvailableGoals()) {
                    var goal = g.getGoal();
                    rows.add(name + " " + list + " " + g.getPriority() + " " + goal.getClass().getName().replaceAll(".*\\.", "") + " " + numbers(goal));
                }
            }
        }
        Files.writeString(Path.of(args[0]),
            "// Written by ../oracle/Goals.java from 1.21.1's own mobs: `kind selector priority class numbers`, one row\n"
            + "// a registration, in the order each mob registers them.\nnamespace mc_proto\n\n"
            + "priv const GOALS_1211: str = \"" + String.join("|", rows).replace("$", "$$") + "\"\n\n"
            + "/// @derived net/minecraft/world/entity/Mob.registerGoals\nfn goals_1211() -> str { GOALS_1211 }\n\n"
            + "// Head turn rate, pitch limit, yaw limit, persistent anger, navigation class.\n"
            + "priv const CONTROLS_1211: str = \"" + String.join("|", controls) + "\"\n\n"
            + "priv const WALKERS_1211: str = \"" + String.join("|", walkers) + "\"\n\n"
            + "/// Ground and water navigation capabilities and path costs.\n///\n/// @derived net/minecraft/world/entity/Mob.createNavigation\nfn walkers_1211() -> str { WALKERS_1211 }\n");
        System.out.println(rows.size() + " goals");
        System.exit(0);
    }
}
