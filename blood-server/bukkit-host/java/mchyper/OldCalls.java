package mchyper;

import java.lang.reflect.Field;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;
import org.bukkit.craftbukkit.legacy.FieldRename;
import org.bukkit.craftbukkit.legacy.reroute.Reroute;
import org.bukkit.craftbukkit.util.ApiVersion;
import org.bukkit.craftbukkit.util.Commodore;

/**
 * Finds the classes Paper's rewrite (Commodore, ReflectionRemapper) has nothing to change in, by the names in their
 * constants. The rewrite takes every instruction of every class apart and puts it together again, and 98 classes in 100
 * come out meaning what they did. A class this is not sure of goes through Paper's own code.
 */
final class OldCalls {
    /** Texts that only a class to change has; the last is a whole one. */
    private static final byte[] TEXTS = """
        org/bukkit/craftbukkit/v1_21_R1/
        org/bukkit/entity/TextDisplay$TextAligment
        org/spigotmc/event/entity/EntityMountEvent
        org/spigotmc/event/entity/EntityDismountEvent
        org/bukkit/util/Consumer
        =com.mysql.jdbc.Driver""".getBytes(StandardCharsets.ISO_8859_1);
    /** Members the rewrite changes by name; `*`: whoever owns them. */
    private static final Map<String, Set<String>> CHANGED = Map.ofEntries(
        Map.entry("forName", Set.of("java/lang/Class")), Map.entry("getField", Set.of("java/lang/Class")),
        Map.entry("getDeclaredField", Set.of("java/lang/Class")), Map.entry("getMethod", Set.of("java/lang/Class")),
        Map.entry("getDeclaredMethod", Set.of("java/lang/Class")),
        Map.entry("findStatic", Set.of("java/lang/invoke/MethodHandles$Lookup")), Map.entry("findVirtual", Set.of("java/lang/invoke/MethodHandles$Lookup")),
        Map.entry("findClass", Set.of("java/lang/invoke/MethodHandles$Lookup")), Map.entry("findSpecial", Set.of("java/lang/invoke/MethodHandles$Lookup")),
        Map.entry("findGetter", Set.of("java/lang/invoke/MethodHandles$Lookup")), Map.entry("findSetter", Set.of("java/lang/invoke/MethodHandles$Lookup")),
        Map.entry("findStaticGetter", Set.of("java/lang/invoke/MethodHandles$Lookup")), Map.entry("findStaticSetter", Set.of("java/lang/invoke/MethodHandles$Lookup")),
        Map.entry("findVarHandle", Set.of("java/lang/invoke/MethodHandles$Lookup")), Map.entry("findStaticVarHandle", Set.of("java/lang/invoke/MethodHandles$Lookup")),
        Map.entry("bind", Set.of("java/lang/invoke/MethodHandles$Lookup")),
        Map.entry("fromMethodDescriptorString", Set.of("java/lang/invoke/MethodType")),
        Map.entry("defineClass", Set.of("*")),
        Map.entry("getId", Set.of("org/bukkit/map/MapView")), Map.entry("getMap", Set.of("org/bukkit/Bukkit", "org/bukkit/Server")),
        Map.entry("getPlayerProfile", Set.of("org/bukkit/OfflinePlayer", "org/bukkit/entity/Player")),
        Map.entry("getDisplay", Set.of("org/bukkit/advancement/Advancement")), Map.entry("keepSpawnLoaded", Set.of("org/bukkit/WorldCreator")),
        Map.entry("getSpawnEgg", Set.of("org/bukkit/inventory/ItemFactory")),
        // Of Material itself, or any owner when a method reference takes a Material.
        Map.entry("values", Set.of("org/bukkit/Material")), Map.entry("ordinal", Set.of("org/bukkit/Material")));
    private static final Set<String> MATERIALS = Set.of("CACTUS_GREEN", "DANDELION_YELLOW", "ROSE_RED", "SIGN", "WALL_SIGN",
        "ZOMBIE_PIGMAN_SPAWN_EGG", "GRASS_PATH", "GRASS", "SCUTE");
    /** Whose constants FieldRename.rename knows. */
    private static final Set<String> RENAMED = Set.of("org/bukkit/scoreboard/DisplaySlot", "org/bukkit/block/banner/PatternType",
        "org/bukkit/enchantments/Enchantment", "org/bukkit/block/Biome", "org/bukkit/entity/EntityType", "org/bukkit/potion/PotionEffectType",
        "org/bukkit/potion/PotionType", "org/bukkit/MusicInstrument", "org/bukkit/Particle", "org/bukkit/loot/LootTables",
        "org/bukkit/attribute/Attribute", "org/bukkit/map/MapCursor$Type", "org/bukkit/inventory/ItemFlag");

    /** What of `name + " " + owner` was asked before, and whether it changes. */
    private final Map<String, Boolean> asked = new HashMap<>();
    /** Descriptors and names of the methods Paper sends elsewhere, and the owners it makes interfaces of. */
    private final Set<String> rerouted = new HashSet<>();
    private final Set<String> interfaces;
    /** Hashes of the names worth a look: a bit for each of their low 12 bits. */
    private final long[] names = new long[64];

    @SuppressWarnings("unchecked")
    OldCalls(Commodore commodore) throws ReflectiveOperationException {
        Field table = Reroute.class.getDeclaredField("rerouteDataMap");
        table.setAccessible(true);
        // The first is for plugins older than 1.13, which all go through Paper's code.
        for (Reroute reroute : commodore.getReroutes().subList(1, commodore.getReroutes().size())) {
            for (String key : ((Map<String, ?>) table.get(reroute)).keySet()) {
                rerouted.add(key);
                int end = key.lastIndexOf(')') + 1;
                while (key.charAt(end) == '[') end++;
                note(key.substring(key.charAt(end) == 'L' ? key.indexOf(';', end) + 1 : end + 1));
            }
        }
        Field owners = Commodore.class.getDeclaredField("CLASS_TO_INTERFACE");
        owners.setAccessible(true);
        interfaces = Set.copyOf(((Map<String, String>) owners.get(null)).keySet());
        CHANGED.keySet().forEach(this::note);
        note("com.mysql.jdbc.Driver");
    }

    private void note(String name) {
        int hash = name.hashCode();
        names[(hash >>> 6) & 63] |= 1L << (hash & 63);
    }

    /**
     * What there is to judge in a class (blood-jvm/class_look.blood): null when its constants do not read as a class's,
     * else flags (1 annotations, 2 one of {@code texts} or a plain call of a lambda's bootstrap, 4 a method type that
     * starts with a Material), then a kind and the places of three texts for each: 1 a Bukkit type, 2 a Bukkit field,
     * 3 a method, 4 what may be an enum constant's name, 5 a Bukkit superclass.
     */
    private static native int[] look(byte[] code, long[] names, byte[] texts);

    /** The text constant at {@code at}; enough for names of ASCII, and no other is looked for. */
    private static String text(byte[] b, int at) {
        return new String(b, at + 3, (b[at + 1] & 255) << 8 | b[at + 2] & 255, StandardCharsets.ISO_8859_1);
    }

    /** Whether Paper's rewrite leaves this class of a plugin for {@code version} as it is. */
    boolean none(byte[] b, ApiVersion version) {
        if (!version.isNewerThanOrSameAs(ApiVersion.FLATTENING) || b.length < 24 || ((b[6] & 255) << 8 | b[7] & 255) > 65) return false;
        int[] seen = look(b, names, TEXTS);
        if (seen == null || (seen[0] & 2) != 0) return false;
        boolean notes = (seen[0] & 1) != 0, ofMaterial = (seen[0] & 4) != 0, renamed = false;
        for (int i = 1; i < seen.length; i += 4) {
            switch (seen[i]) {
                case 1 -> {
                    if (notes && !renamed) {
                        String type = text(b, seen[i + 1]);
                        renamed = RENAMED.contains(type.substring(1, type.length() - 1));
                    }
                }
                case 2 -> {
                    if (renames(version, text(b, seen[i + 1]), text(b, seen[i + 2]))) return false;
                }
                case 3 -> {
                    String owner = text(b, seen[i + 1]);
                    if (interfaces.contains(owner)) return false;
                    String name = text(b, seen[i + 2]);
                    Set<String> owners = CHANGED.get(name);
                    if (owners != null && (owners.contains("*") || owners.contains(owner))) return false;
                    if (ofMaterial && (name.equals("values") || name.equals("ordinal"))) return false;
                    if (rerouted.contains(text(b, seen[i + 3]).concat(name))) return false;
                }
                case 4 -> {
                    // An annotation may name a constant that has another name now.
                    if (renamed) {
                        String name = text(b, seen[i + 1]);
                        for (String owner : RENAMED) if (renames(version, owner, name)) return false;
                    }
                }
                default -> {
                    if (interfaces.contains(text(b, seen[i + 1]))) return false;
                }
            }
        }
        return true;
    }

    private boolean renames(ApiVersion version, String owner, String name) {
        if (owner.equals("org/bukkit/Material")) return MATERIALS.contains(name);
        if (!RENAMED.contains(owner)) return false;
        return asked.computeIfAbsent(version.getVersionString() + " " + name + " " + owner, key -> !FieldRename.rename(version, owner, name).equals(name));
    }
}
