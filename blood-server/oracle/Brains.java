// Compile beside Goals.java with the same named 1.21.1 server and libraries. Run Brains <output.blood>.
// Read the behaviors a mob actually installs, including each weighted choice and its memory contract.
import java.nio.file.*;
import java.util.*;
import java.util.regex.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.ai.Brain;
import net.minecraft.world.entity.ai.behavior.*;
import net.minecraft.world.entity.ai.memory.*;
import net.minecraft.world.entity.schedule.Activity;

public class Brains {
    static String memory(Object key) {
        return BuiltInRegistries.MEMORY_MODULE_TYPE.getKey((MemoryModuleType<?>) key).getPath();
    }

    static final Pattern CONDITION = Pattern.compile("(Present|Absent|Registered)\\[memory=minecraft:([a-z_]+)\\]");
    static final Pattern ACTION = Pattern.compile("C\\[net.minecraft.world.entity.([\\w.$]+)\\]");
    static String action(BehaviorControl<?> b) {
        if (!(b instanceof OneShot<?>)) {
            Class<?> type = b.getClass();
            while (type.isAnonymousClass()) type = type.getSuperclass();
            return type.getSimpleName();
        }
        if (b.debugString().startsWith("OneShot[[BecomePassive ")) return "BecomePassive";
        var action = ACTION.matcher(AskList.plain(b.debugString()));
        if (!action.find()) return "OneShot";
        String name = action.group(1);
        return name.substring(name.lastIndexOf('.') + 1);
    }

    static String contract(BehaviorControl<?> b) throws Exception {
        var required = new TreeMap<String, String>();
        var base = b instanceof Behavior<?> ? Behavior.class : b instanceof GateBehavior<?> ? GateBehavior.class : null;
        if (base != null) {
            var needs = (Map<?, ?>) Goals.field(b, base, "entryCondition");
            needs.forEach((k,v) -> required.put(memory(k), v == MemoryStatus.VALUE_PRESENT ? "+" : v == MemoryStatus.VALUE_ABSENT ? "-" : "="));
        } else {
            var m = CONDITION.matcher(b.debugString());
            while (m.find()) required.put(m.group(2), m.group(1).equals("Present") ? "+" : m.group(1).equals("Absent") ? "-" : "=");
        }
        var out = new StringJoiner(",");
        required.forEach((key,value) -> out.add(value + key));
        return out.toString();
    }

    // BehaviorBuilder puts its constants in the captured arguments of the declarative trigger.
    // Keep just the actual constructor values, never VM-specific lambda names or object addresses.
    static void arguments(Object value, List<String> parameters, Set<Object> seen) throws Exception {
        if (value == null) return;
        if (value instanceof Number || value instanceof Boolean) { parameters.add(value.toString()); return; }
        if (value instanceof EntityType<?> type) { parameters.add(BuiltInRegistries.ENTITY_TYPE.getKey(type).getPath()); return; }
        if (value instanceof net.minecraft.util.valueproviders.UniformInt range) {
            parameters.add("" + range.getMinValue());
            parameters.add("" + range.getMaxValue());
            return;
        }
        Class<?> type = value.getClass();
        if (!type.getName().startsWith("net.minecraft.world.entity.") || !(type.isHidden()
                || value instanceof OneShot<?> || type.getName().contains("BehaviorBuilder$")
                || type.getName().endsWith("$Ticker")) || !seen.add(value)) return;
        for (var f : type.getDeclaredFields()) if (!java.lang.reflect.Modifier.isStatic(f.getModifiers())) {
            f.setAccessible(true);
            arguments(f.get(value), parameters, seen);
        }
    }

    static String plan(BehaviorControl<?> b, int weight) throws Exception {
        String action = action(b);
        Class<?> timed = b instanceof Behavior<?> ? Behavior.class : b instanceof DoNothing ? DoNothing.class : null;
        String duration = timed == null ? "0:0" : Goals.field(b, timed, "minDuration") + ":" + Goals.field(b, timed, "maxDuration");
        String parameter = "";
        if (b instanceof OneShot<?>) {
            var args = new ArrayList<String>();
            arguments(b, args, Collections.newSetFromMap(new IdentityHashMap<>()));
            parameter = String.join(",", args);
        }
        if (b instanceof CountDownCooldownTicks) parameter = memory(Goals.field(b, CountDownCooldownTicks.class, "cooldownTicks"));
        if (b instanceof RandomLookAround) {
            var interval = (net.minecraft.util.valueproviders.IntProvider) Goals.field(b, RandomLookAround.class, "interval");
            parameter = interval.getMinValue() + "," + interval.getMaxValue() + "," + Goals.field(b, RandomLookAround.class, "maxYaw")
                    + "," + Goals.field(b, RandomLookAround.class, "minPitch") + "," + Goals.field(b, RandomLookAround.class, "pitchRange");
        }
        if (b instanceof Swim) parameter = "" + Goals.field(b, Swim.class, "chance");
        if (b instanceof AnimalMakeLove) parameter = Goals.field(b, AnimalMakeLove.class, "speedModifier") + "," + Goals.field(b, AnimalMakeLove.class, "closeEnoughDistance");
        if (b instanceof GateBehavior<?>) {
            var erased = new TreeSet<String>();
            for (Object key : (Set<?>) Goals.field(b, GateBehavior.class, "exitErasedMemories")) erased.add(memory(key));
            parameter = Goals.field(b, GateBehavior.class, "orderPolicy") + "," + Goals.field(b, GateBehavior.class, "runningPolicy") + "," + String.join(",", erased);
        }
        return action + ":" + weight + ":" + duration + ":" + contract(b) + ":" + parameter;
    }

    static void choices(List<String> plans, BehaviorControl<?> b, int weight) throws Exception {
        int index = plans.size();
        plans.add("");
        int count = 0;
        if (b instanceof GateBehavior<?>) {
            Object list = Goals.field(b, GateBehavior.class, "behaviors");
            for (Object entry : (List<?>) Goals.field(list, ShufflingList.class, "entries")) {
                var choice = (BehaviorControl<?>) Goals.field(entry, entry.getClass(), "data");
                choices(plans, choice, (int) Goals.field(entry, entry.getClass(), "weight"));
                count++;
            }
        }
        plans.set(index, count + ":" + plan(b, weight));
    }

    // Read the conditions for entering each activity and the memories it clears on exit.
    @SuppressWarnings("unchecked")
    static String activities(Brain<?> brain) throws Exception {
        var needs = (Map<Activity, Set<com.mojang.datafixers.util.Pair<MemoryModuleType<?>, MemoryStatus>>>) Goals.field(brain, Brain.class, "activityRequirements");
        var exits = (Map<Activity, Set<MemoryModuleType<?>>>) Goals.field(brain, Brain.class, "activityMemoriesToEraseWhenStopped");
        var rows = new TreeSet<String>();
        for (var entry : needs.entrySet()) {
            var conditions = new TreeSet<String>();
            for (var pair : entry.getValue())
                conditions.add((pair.getSecond() == MemoryStatus.VALUE_PRESENT ? "+" : pair.getSecond() == MemoryStatus.VALUE_ABSENT ? "-" : "=") + memory(pair.getFirst()));
            var erase = new TreeSet<String>();
            for (var key : exits.getOrDefault(entry.getKey(), Set.of())) erase.add(memory(key));
            rows.add(entry.getKey().getName() + ":" + String.join(",", conditions) + ":" + String.join(",", erase));
        }
        return String.join("/", rows);
    }

    static String schedule(Brain<?> brain) {
        var times = new StringJoiner(",");
        Activity last = null;
        for (int i = 0; i < 24000; i++) {
            var activity = brain.getSchedule().getActivityAt(i);
            if (activity != last) times.add(i + ":" + activity.getName());
            last = activity;
        }
        return times.toString();
    }

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        var rows = new ArrayList<String>();
        var kinds = new ArrayList<String>();
        for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
            if (type == EntityType.PLAYER || !(type.create(Vanilla.level) instanceof Mob mob)) continue;
            String kind = BuiltInRegistries.ENTITY_TYPE.getKey(type).getPath();
            Brain<?> brain = mob.getBrain();
            @SuppressWarnings("unchecked") var entries = (Map<Integer, Map<Activity, Set<BehaviorControl<?>>>>) Goals.field(brain, Brain.class, "availableBehaviorsByPriority");
            if (entries.isEmpty()) continue;
            var memories = new TreeSet<String>();
            for (var key : brain.getMemories().keySet()) memories.add(memory(key));
            var active = new TreeSet<String>();
            for (var a : brain.getActiveActivities()) active.add(a.getName());
            kinds.add(kind + "|" + String.join(",", active) + "|" + String.join(",", memories) + "|" + activities(brain) + "|" + schedule(brain));
            var seen = new HashMap<String, Integer>();
            for (var priority : entries.entrySet()) for (var entry : priority.getValue().entrySet()) for (var b : entry.getValue()) {
                String key = kind + "|" + priority.getKey() + "|" + entry.getKey().getName() + "|" + AskList.plain(b.debugString());
                int occurrence = seen.merge(key, 1, Integer::sum);
                var plans = new ArrayList<String>();
                choices(plans, b, 1);
                rows.add(key + (occurrence == 1 ? "" : " (" + occurrence + ")") + "|" + String.join(";", plans));
            }
        }
        var persisted = new TreeSet<String>();
        for (var key : BuiltInRegistries.MEMORY_MODULE_TYPE) if (key.getCodec().isPresent()) persisted.add(memory(key));
        Files.writeString(Path.of(args[0]), "// Generated by oracle/Brains.java from the behavior trees registered in 1.21.1.\nnamespace mc_proto\n\n"
            + "priv const BRAIN_KINDS: str = \"" + String.join(";", kinds) + "\"\n"
            + "priv const SAVED_MEMORIES: str = \"" + String.join(" ", persisted) + "\"\n"
            + "priv const BRAIN_PLANS: str = \"" + String.join("\\n", rows).replace("$", "$$") + "\"\n");
        System.out.println(kinds.size() + " mobs, " + rows.size() + " behaviors");
        System.exit(0);
    }
}
