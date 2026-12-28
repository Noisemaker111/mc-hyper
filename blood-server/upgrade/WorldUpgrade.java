package mchyper;

import com.mojang.datafixers.DSL;
import com.mojang.datafixers.DataFixer;
import com.mojang.serialization.Dynamic;
import com.mojang.serialization.DynamicOps;
import java.io.*;
import java.lang.reflect.*;
import java.nio.file.*;
import java.util.*;
import java.util.stream.Stream;

/**
 * Brings a world of an older release to 1.21.1 with Minecraft 1.21.1's own DataFixerUpper. Nothing here knows what
 * changed between releases: every file is handed to the game's fixer for its kind. The world is copied first, the copy
 * converted, and only then do the two change names; the old one is kept.
 *
 * <p>The server jar is obfuscated, so the game's classes are named as Mojang's mappings for 1.21.1 name them.
 *
 * <p>Arguments: the world folder, and optionally {@code part count} to convert only every count-th region file
 * of an already made copy.
 */
public final class WorldUpgrade {
    /** DataVersion of 1.21.1. */
    static final int CURRENT = 3955;

    static DataFixer fixer;
    static Object nbtOps;
    static Class<?> tagClass, compoundClass, nbtIo, accounter, regionFile, chunkPos, storageInfo, resourceKey;
    static long chunks, entities, players, files;
    static final List<String> failures = new ArrayList<>();

    public static void main(String[] args) throws Exception {
        Path world = Paths.get(args[0]).toAbsolutePath().normalize();
        Path next = world.resolveSibling(world.getFileName() + ".upgrading");
        start();
        int from = levelVersion(world);
        Path kept = world.resolveSibling(world.getFileName() + ".before-upgrade-" + (from < 0 ? "1.8" : from));
        if (Files.exists(kept)) throw new IllegalStateException(kept + " is in the way: it holds the world of an earlier upgrade");
        delete(next);
        copy(world, next);
        for (String[] dim : new String[][] { { "", "h" }, { "DIM-1", "i" }, { "DIM1", "j" } }) {
            Path dir = dim[0].isEmpty() ? next : next.resolve(dim[0]);
            Object key = field("dcw", dim[1]);
            regions(dir.resolve("region"), dir.resolve("entities"), "c", key);
            regions(dir.resolve("entities"), null, "r", key);
            regions(dir.resolve("poi"), null, "q", key);
            savedData(dir.resolve("data"));
        }
        level(next.resolve("level.dat"));
        Files.deleteIfExists(next.resolve("level.dat_old"));
        for (Path p : list(next.resolve("playerdata"), ".dat")) {
            attempt(p.toString(), () -> {
                write(p, update("b", read(p), versionOf(read(p), -1)));
                players++;
            });
        }
        if (!failures.isEmpty()) {
            for (String f : failures) System.out.println("UPGRADE_FAILED " + f);
            throw new IllegalStateException(failures.size() + " things could not be converted; the world is as it was");
        }
        Files.move(world, kept, StandardCopyOption.ATOMIC_MOVE);
        Files.move(next, world, StandardCopyOption.ATOMIC_MOVE);
        System.out.println("UPGRADE_DONE from=" + from + " chunks=" + chunks + " entity_chunks=" + entities
            + " players=" + players + " saved_data=" + files + " kept=" + kept);
    }

    static void start() throws Exception {
        Class.forName("ab").getMethod("a").invoke(null);
        fixer = (DataFixer) Class.forName("azx").getMethod("a").invoke(null);
        nbtOps = field("up", "a");
        tagClass = Class.forName("uy");
        compoundClass = Class.forName("ub");
        nbtIo = Class.forName("uo");
        accounter = Class.forName("uk");
        regionFile = Class.forName("dwp");
        chunkPos = Class.forName("dcd");
        storageInfo = Class.forName("dws");
        resourceKey = Class.forName("akq");
    }

    static Object field(String owner, String name) throws Exception {
        return Class.forName(owner).getField(name).get(null);
    }

    // ---- NBT, through the game's own classes ----

    static Object compound() throws Exception { return compoundClass.getConstructor().newInstance(); }
    static boolean has(Object c, String key) throws Exception { return (boolean) compoundClass.getMethod("e", String.class).invoke(c, key); }
    static Object get(Object c, String key) throws Exception { return compoundClass.getMethod("c", String.class).invoke(c, key); }
    static void put(Object c, String key, Object tag) throws Exception { compoundClass.getMethod("a", String.class, tagClass).invoke(c, key, tag); }
    static void remove(Object c, String key) throws Exception { compoundClass.getMethod("r", String.class).invoke(c, key); }
    static int intOf(Object c, String key) throws Exception { return (int) compoundClass.getMethod("h", String.class).invoke(c, key); }
    static void putInt(Object c, String key, int v) throws Exception { compoundClass.getMethod("a", String.class, int.class).invoke(c, key, v); }
    static void putString(Object c, String key, String v) throws Exception { compoundClass.getMethod("a", String.class, String.class).invoke(c, key, v); }
    static int versionOf(Object c, int missing) throws Exception { return has(c, "DataVersion") ? intOf(c, "DataVersion") : missing; }

    static Object read(Path file) throws Exception {
        Object all = accounter.getMethod("a").invoke(null);
        return nbtIo.getMethod("a", Path.class, accounter).invoke(null, file, all);
    }

    static void write(Path file, Object tag) throws Exception {
        nbtIo.getMethod("a", compoundClass, Path.class).invoke(null, tag, file);
    }

    /** The game's fixer for the kind named by `References.&lt;kind&gt;`. */
    @SuppressWarnings({ "unchecked", "rawtypes" })
    static Object fix(String kind, Object tag, int version) throws Exception {
        DSL.TypeReference type = (DSL.TypeReference) field("bgr", kind);
        return fixer.update(type, new Dynamic((DynamicOps) nbtOps, tag), version, CURRENT).getValue();
    }

    /** A whole file's tag, which also says it is now 1.21.1's. */
    static Object update(String kind, Object tag, int version) throws Exception {
        Object out = fix(kind, tag, version);
        if (compoundClass.isInstance(out)) putInt(out, "DataVersion", CURRENT);
        return out;
    }

    // ---- the files ----

    interface Step { void run() throws Exception; }

    static void attempt(String what, Step step) {
        try {
            step.run();
        } catch (Throwable e) {
            Throwable cause = e instanceof InvocationTargetException ? e.getCause() : e;
            failures.add(what + ": " + cause);
        }
    }

    /**
     * Every chunk of a folder of region files. A chunk from before 1.17 carries its entities with it; they move to
     * `entityDir`, where 1.21.1 puts them when it next saves the chunk.
     */
    static void regions(Path dir, Path entityDir, String kind, Object dim) throws Exception {
        for (Path file : list(dir, ".mca")) {
            String[] parts = file.getFileName().toString().split("\\.");
            int rx = Integer.parseInt(parts[1]), rz = Integer.parseInt(parts[2]);
            // Entities already moved here by the chunks' pass are 1.21.1's.
            Object region = open(file, dir);
            Object moved = null;
            for (int i = 0; i < 1024; i++) {
                Object pos = chunkPos.getConstructor(int.class, int.class).newInstance(rx * 32 + (i & 31), rz * 32 + (i >> 5));
                if (!(boolean) regionFile.getMethod("e", chunkPos).invoke(region, pos)) continue;
                DataInputStream in = (DataInputStream) regionFile.getMethod("a", chunkPos).invoke(region, pos);
                if (in == null) continue;
                Object tag;
                try (in) {
                    tag = nbtIo.getMethod("a", DataInput.class).invoke(null, in);
                }
                int version = versionOf(tag, -1);
                if (version == CURRENT) continue;
                String where = file + " chunk " + (rx * 32 + (i & 31)) + "," + (rz * 32 + (i >> 5));
                Object[] out = { null };
                attempt(where, () -> {
                    if (kind.equals("c")) {
                        Object context = compound();
                        putString(context, "dimension", resourceKey.getMethod("a").invoke(dim).toString());
                        put(tag, "__context", context);
                    }
                    out[0] = update(kind, tag, version);
                    remove(out[0], "__context");
                });
                if (out[0] == null) continue;
                if (kind.equals("c")) {
                    if (++chunks % 100 == 0) System.out.println("UPGRADE_AT chunks=" + chunks);
                    // A chunk whose terrain is whole is finished, as stock finishes it when it is first loaded: the
                    // Blood server grows an unfinished one anew. Before 1.13 every chunk with terrain had all of it.
                    String status = String.valueOf(get(out[0], "Status"));
                    boolean whole = status.contains(":features") || status.contains("light") || status.contains(":spawn")
                        || status.contains(":heightmaps") || status.contains(":full") || (version < 1451 && status.contains(":carvers"));
                    if (whole) putString(out[0], "Status", "minecraft:full");
                    if (entityDir != null && whole && has(out[0], "entities") && !((List<?>) get(out[0], "entities")).isEmpty()) {
                        if (moved == null) {
                            Files.createDirectories(entityDir);
                            moved = open(entityDir.resolve(file.getFileName()), entityDir);
                        }
                        Object holder = compound();
                        put(holder, "Entities", get(out[0], "entities"));
                        putInt(holder, "DataVersion", CURRENT);
                        Class<?> intArray = Class.forName("uf");
                        put(holder, "Position", intArray.getConstructor(int[].class).newInstance((Object) new int[] { rx * 32 + (i & 31), rz * 32 + (i >> 5) }));
                        save(moved, pos, holder);
                        remove(out[0], "entities");
                    }
                } else {
                    entities++;
                }
                save(region, pos, out[0]);
            }
            close(region);
            if (moved != null) close(moved);
        }
    }

    static Object open(Path file, Path dir) throws Exception {
        Object info = storageInfo.getConstructor(String.class, resourceKey, String.class)
            .newInstance("upgrade", field("dcw", "h"), "chunk");
        return regionFile.getConstructor(storageInfo, Path.class, Path.class, boolean.class).newInstance(info, file, dir, false);
    }

    static void save(Object region, Object pos, Object tag) throws Exception {
        try (DataOutputStream out = (DataOutputStream) regionFile.getMethod("c", chunkPos).invoke(region, pos)) {
            nbtIo.getMethod("a", compoundClass, DataOutput.class).invoke(null, tag, out);
        }
    }

    static void close(Object region) throws Exception { regionFile.getMethod("close").invoke(region); }

    static int levelVersion(Path world) throws Exception {
        Object data = get(read(world.resolve("level.dat")), "Data");
        return versionOf(data, -1);
    }

    static void level(Path file) {
        attempt(file.toString(), () -> {
            Object root = read(file);
            Object data = get(root, "Data");
            int version = versionOf(data, -1);
            Object player = has(data, "Player") ? get(data, "Player") : null;
            Object out = update("a", data, version);
            if (player != null) put(out, "Player", update("b", player, versionOf(player, version)));
            // As `LevelStorageSource` reads them: the generator's settings have a fixer of their own.
            if (has(out, "WorldGenSettings")) put(out, "WorldGenSettings", fix("M", get(out, "WorldGenSettings"), version));
            // The server goes on behaving as the release the world was begun in.
            putInt(out, "mchyper_begun_in", version);
            put(root, "Data", out);
            write(file, root);
        });
    }

    /** The world's own files under `data/`, each by the fixer the game loads it through. */
    static void savedData(Path dir) throws Exception {
        for (Path p : list(dir, ".dat")) {
            String name = p.getFileName().toString();
            String kind = name.startsWith("map_") ? "j" : name.equals("idcounts.dat") ? "k" : name.startsWith("raids") ? "l"
                : name.equals("scoreboard.dat") ? "o" : name.startsWith("command_storage_") ? "h" : name.equals("chunks.dat") ? "i"
                : name.startsWith("random_sequences") ? "m" : null;
            if (kind == null) continue;
            attempt(p.toString(), () -> {
                Object tag = read(p);
                write(p, update(kind, tag, versionOf(tag, 1343)));
                files++;
            });
        }
    }

    static List<Path> list(Path dir, String ending) throws IOException {
        if (!Files.isDirectory(dir)) return List.of();
        try (Stream<Path> all = Files.list(dir)) {
            List<Path> out = new ArrayList<>();
            all.forEach(p -> {
                try {
                    if (p.getFileName().toString().endsWith(ending) && Files.size(p) > 0) out.add(p);
                } catch (IOException e) {
                    throw new UncheckedIOException(e);
                }
            });
            Collections.sort(out);
            return out;
        }
    }

    static void copy(Path from, Path to) throws IOException {
        try (Stream<Path> all = Files.walk(from)) {
            for (Path p : (Iterable<Path>) all::iterator) {
                Path target = to.resolve(from.relativize(p).toString());
                if (Files.isDirectory(p)) Files.createDirectories(target);
                else if (!p.getFileName().toString().equals("session.lock")) Files.copy(p, target);
            }
        }
    }

    static void delete(Path dir) throws IOException {
        if (!Files.exists(dir)) return;
        try (Stream<Path> all = Files.walk(dir)) {
            for (Path p : all.sorted(Comparator.reverseOrder()).toList()) Files.delete(p);
        }
    }
}
