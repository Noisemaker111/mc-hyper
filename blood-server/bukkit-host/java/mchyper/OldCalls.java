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
    private static final String OLD_CRAFTBUKKIT = "org/bukkit/craftbukkit/v1_21_R1/";
    private static final String[] MOVED = {
        OLD_CRAFTBUKKIT, "org/bukkit/entity/TextDisplay$TextAligment", "org/spigotmc/event/entity/EntityMountEvent",
        "org/spigotmc/event/entity/EntityDismountEvent", "org/bukkit/util/Consumer",
    };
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
    /** Hashes of the method names worth a look: a bit for each of their low 12 bits. */
    private final long[] names = new long[64];
    private final int metafactory = "java/lang/invoke/LambdaMetafactory".hashCode(), bootstraps = "java/lang/invoke/ConstantBootstraps".hashCode();
    private final int driver = "com.mysql.jdbc.Driver".hashCode();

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
    }

    private void note(String name) {
        int hash = name.hashCode();
        names[(hash >>> 6) & 63] |= 1L << (hash & 63);
    }

    private static int u2(byte[] b, int at) { return (b[at] & 255) << 8 | b[at + 1] & 255; }

    /** The text of constant {@code index}; enough for names of ASCII, and no other is looked for. */
    private static String text(byte[] b, int[] at, int index) {
        return new String(b, at[index] + 3, u2(b, at[index] + 1), StandardCharsets.ISO_8859_1);
    }

    /** Whether Paper's rewrite leaves this class of a plugin for {@code version} as it is. */
    boolean none(byte[] b, ApiVersion version) {
        if (!version.isNewerThanOrSameAs(ApiVersion.FLATTENING) || b.length < 24 || u2(b, 6) > 65) return false;
        int count = u2(b, 8), p = 10;
        int[] at = new int[count], hash = new int[count];
        boolean[] bukkit = new boolean[count];
        boolean notes = false, renamed = false, ofMaterial = false;
        for (int i = 1; i < count; i++) {
            at[i] = p;
            switch (b[p]) {
                case 1 -> {
                    int end = p + 3 + u2(b, p + 1), h = 0;
                    boolean ours = false;
                    for (int k = p + 3; k < end; k++) {
                        int c = b[k];
                        h = 31 * h + c;
                        // org/bukkit/, org/spigotmc/
                        if (c == '/' && k >= p + 6 && b[k - 1] == 'g' && b[k - 2] == 'r' && b[k - 3] == 'o' && k + 1 < end && (b[k + 1] == 'b' || b[k + 1] == 's')) ours = true;
                    }
                    hash[i] = h;
                    if (h == driver) return false;
                    if (ours) {
                        bukkit[i] = true;
                        String text = text(b, at, i);
                        for (String moved : MOVED) if (text.contains(moved)) return false;
                        if (text.startsWith("(Lorg/bukkit/Material;)")) ofMaterial = true;
                        if (text.startsWith("Lorg/bukkit/") && RENAMED.contains(text.substring(1, text.length() - 1))) renamed = true;
                    } else if (end - p > 14 && (b[p + 3] == 'R' && b[p + 4] == 'u' && b[p + 5] == 'n' && b[p + 6] == 't' || b[p + 3] == 'A' && b[p + 4] == 'n' && b[p + 5] == 'n')) {
                        notes |= text(b, at, i).contains("Annotation");
                    }
                    p = end;
                }
                case 3, 4, 9, 10, 11, 12, 17, 18 -> p += 5;
                case 5, 6 -> { p += 9; i++; }
                case 7, 8, 16, 19, 20 -> p += 3;
                case 15 -> p += 4;
                default -> { return false; }
            }
        }
        int upper = u2(b, p + 4);
        if (upper != 0 && bukkit[u2(b, at[upper] + 1)] && interfaces.contains(text(b, at, u2(b, at[upper] + 1)))) return false;
        for (int i = 1; i < count; i++) {
            int kind = at[i] == 0 ? 0 : b[at[i]];
            if (kind == 5 || kind == 6) { i++; continue; }
            // An annotation may name a constant that has another name now.
            if (kind == 1 && notes && renamed && constant(b, at[i])) {
                String name = text(b, at, i);
                for (String owner : RENAMED) if (renames(version, owner, name)) return false;
            }
            if (kind < 9 || kind > 11) continue;
            int owner = u2(b, at[u2(b, at[i] + 1)] + 1), member = at[u2(b, at[i] + 3)], name = u2(b, member + 1);
            if (kind == 9) {
                if (bukkit[owner] && renames(version, text(b, at, owner), text(b, at, name))) return false;
                continue;
            }
            if (bukkit[owner] && interfaces.contains(text(b, at, owner))) return false;
            int h = hash[name];
            if ((names[(h >>> 6) & 63] >>> (h & 63) & 1) != 0) {
                String said = text(b, at, name);
                Set<String> owners = CHANGED.get(said);
                if (owners != null && (owners.contains("*") || owners.contains(text(b, at, owner)))) return false;
                if (ofMaterial && (said.equals("values") || said.equals("ordinal"))) return false;
                if (rerouted.contains(text(b, at, u2(b, member + 3)) + said)) return false;
            }
            // Every lambda names these as its bootstrap, which stays; a plain call of one does not.
            if ((hash[owner] == metafactory || hash[owner] == bootstraps) && calls(b, p, i)) return false;
        }
        return true;
    }

    /** Whether the text at {@code at} reads as an enum constant's name. */
    private static boolean constant(byte[] b, int at) {
        int end = at + 3 + u2(b, at + 1);
        for (int k = at + 3; k < end; k++) if (!(b[k] >= 'A' && b[k] <= 'Z' || b[k] == '_' || b[k] >= '0' && b[k] <= '9')) return false;
        return end > at + 3;
    }

    /** Whether the bytes of an {@code invokestatic} of constant {@code index} are anywhere behind the constants. */
    private static boolean calls(byte[] b, int from, int index) {
        byte high = (byte) (index >> 8), low = (byte) index;
        for (int k = from; k + 2 < b.length; k++) if (b[k] == (byte) 184 && b[k + 1] == high && b[k + 2] == low) return true;
        return false;
    }

    private boolean renames(ApiVersion version, String owner, String name) {
        if (owner.equals("org/bukkit/Material")) return MATERIALS.contains(name);
        if (!RENAMED.contains(owner)) return false;
        return asked.computeIfAbsent(version.getVersionString() + " " + name + " " + owner, key -> !FieldRename.rename(version, owner, name).equals(name));
    }
}
