// Which server API calls do published plugins make, and which of them does MC Hyper answer?
// Reads every JAR in the corpus, the real Paper API and MC Hyper's embedded host classes; runs nothing.
//   $JAVA_HOME/bin/java tools/PluginScan.java [--top N] [--plugin NAME]
// A call is answered when some class that can exist at runtime resolves it to a method that does not
// end, directly or through the calls it must make, in one MC Hyper has not built. It is a static count:
// an answered call can still behave differently from Paper. Fetch the corpus with tools/plugin-corpus.ts.
import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.regex.Pattern;
import java.util.stream.*;
import java.util.zip.*;

public class PluginScan {
    record Ref(int op, String owner, String name, String desc) {}
    static final class Method {
        int access;
        boolean stub, handler, host;
        final List<Ref> calls = new ArrayList<>();
        final List<String> news = new ArrayList<>();
    }
    static final class Type {
        String name, parent;
        int access;
        String[] interfaces;
        boolean host;
        final Map<String, Method> methods = new HashMap<>();
        final Set<String> fields = new HashSet<>();
    }

    // ---- class files ----

    static Type parse(byte[] bytes) throws IOException {
        var in = new DataInputStream(new ByteArrayInputStream(bytes));
        if (in.readInt() != 0xCAFEBABE) return null;
        in.readInt();
        int count = in.readUnsignedShort();
        var tag = new byte[count];
        var a = new int[count];
        var b = new int[count];
        var utf = new String[count];
        for (int i = 1; i < count; i++) {
            tag[i] = in.readByte();
            switch (tag[i]) {
                case 1 -> utf[i] = in.readUTF();
                case 3, 4 -> in.readInt();
                case 5, 6 -> { in.readLong(); i++; }
                case 7, 8, 16, 19, 20 -> a[i] = in.readUnsignedShort();
                case 15 -> { in.readByte(); a[i] = in.readUnsignedShort(); }
                default -> { a[i] = in.readUnsignedShort(); b[i] = in.readUnsignedShort(); }
            }
        }
        var t = new Type();
        t.access = in.readUnsignedShort();
        t.name = utf[a[in.readUnsignedShort()]];
        int parent = in.readUnsignedShort();
        t.parent = parent == 0 ? null : utf[a[parent]];
        t.interfaces = new String[in.readUnsignedShort()];
        for (int i = 0; i < t.interfaces.length; i++) t.interfaces[i] = utf[a[in.readUnsignedShort()]];
        for (int i = in.readUnsignedShort(); i > 0; i--) {
            in.readUnsignedShort();
            t.fields.add(utf[in.readUnsignedShort()]);
            in.readUnsignedShort();
            skipAttributes(in);
        }
        for (int i = in.readUnsignedShort(); i > 0; i--) {
            var m = new Method();
            m.access = in.readUnsignedShort();
            String key = utf[in.readUnsignedShort()] + utf[in.readUnsignedShort()];
            t.methods.put(key, m);
            for (int n = in.readUnsignedShort(); n > 0; n--) {
                String attribute = utf[in.readUnsignedShort()];
                var body = in.readNBytes(in.readInt());
                if (attribute.equals("RuntimeVisibleAnnotations")) {
                    for (int at = 2; at + 1 < body.length; at++) {
                        int index = (body[at] & 255) << 8 | body[at + 1] & 255;
                        if (index < count && "Lorg/bukkit/event/EventHandler;".equals(utf[index])) m.handler = true;
                    }
                } else if (attribute.equals("Code")) {
                    int length = (body[4] & 255) << 24 | (body[5] & 255) << 16 | (body[6] & 255) << 8 | body[7] & 255;
                    scan(Arrays.copyOfRange(body, 8, 8 + length), m, a, b, utf);
                }
            }
        }
        return t;
    }

    static void skipAttributes(DataInputStream in) throws IOException {
        for (int n = in.readUnsignedShort(); n > 0; n--) {
            in.readUnsignedShort();
            in.skipNBytes(in.readInt());
        }
    }

    static int u2(byte[] c, int at) { return (c[at] & 255) << 8 | c[at + 1] & 255; }
    static int s4(byte[] c, int at) { return u2(c, at) << 16 | u2(c, at + 2); }

    static void scan(byte[] c, Method m, int[] a, int[] b, String[] utf) {
        for (int at = 0; at < c.length; ) {
            int op = c[at] & 255;
            if (op >= 178 && op <= 185) {
                int index = u2(c, at + 1);
                int pair = b[index];
                m.calls.add(new Ref(op, utf[a[a[index]]], utf[a[pair]], utf[b[pair]]));
            } else if (op == 187) {
                m.news.add(utf[a[u2(c, at + 1)]]);
            }
            at += switch (op) {
                case 16, 18, 21, 22, 23, 24, 25, 54, 55, 56, 57, 58, 169, 188 -> 2;
                case 17, 19, 20, 132, 153, 154, 155, 156, 157, 158, 159, 160, 161, 162, 163, 164, 165, 166, 167, 168,
                        178, 179, 180, 181, 182, 183, 184, 187, 189, 192, 193, 198, 199 -> 3;
                case 197 -> 4;
                case 185, 186, 200, 201 -> 5;
                case 196 -> (c[at + 1] & 255) == 132 ? 6 : 4;
                case 170 -> {
                    int pad = (at + 4) & ~3;
                    yield pad - at + 12 + 4 * (s4(c, pad + 8) - s4(c, pad + 4) + 1);
                }
                case 171 -> {
                    int pad = (at + 4) & ~3;
                    yield pad - at + 8 + 8 * s4(c, pad + 4);
                }
                default -> 1;
            };
        }
    }

    static Map<String, Type> jar(Path path, java.util.function.Predicate<String> keep) throws IOException {
        var out = new HashMap<String, Type>();
        try (var zip = new ZipFile(path.toFile())) {
            for (var entry : Collections.list(zip.entries())) {
                String name = entry.getName();
                if (!name.endsWith(".class") || name.startsWith("META-INF/") || !keep.test(name)) continue;
                try (var in = zip.getInputStream(entry)) {
                    var t = parse(in.readAllBytes());
                    if (t != null) out.put(t.name, t);
                } catch (RuntimeException broken) {
                    // Obfuscators plant class files no JVM would load.
                }
            }
        }
        return out;
    }

    // ---- what MC Hyper answers ----

    static final Map<String, Type> server = new HashMap<>();
    static final Map<String, List<Type>> implementers = new HashMap<>();
    static final Map<Method, Boolean> broken = new IdentityHashMap<>();
    static final Set<String> raised = new HashSet<>();
    static final String[] API = {"org/bukkit/", "io/papermc/", "com/destroystokyo/", "org/spigotmc/", "net/kyori/",
            "net/md_5/", "com/mojang/brigadier/"};
    static final String[] INTERNAL = {"net/minecraft/", "com/mojang/", "org/bukkit/craftbukkit/"};

    static boolean starts(String name, String[] prefixes) {
        for (var p : prefixes) if (name.startsWith(p)) return true;
        return false;
    }

    static boolean server(String owner) { return starts(owner, API) || starts(owner, INTERNAL); }

    static void supertypes(Type t, Map<String, Type> world, Set<String> out) {
        if (t == null || !out.add(t.name)) return;
        if (t.parent != null) supertypes(world.get(t.parent), world, out);
        for (var i : t.interfaces) supertypes(world.get(i), world, out);
    }

    /** Class chain first, then interface defaults, as invokevirtual resolves. */
    static Method resolve(Type t, String key) {
        Method abstractOne = null;
        for (var c = t; c != null; c = server.get(c.parent)) {
            var m = c.methods.get(key);
            if (m != null) {
                if ((m.access & 0x0400) == 0) return m;
                abstractOne = m;
            }
        }
        var all = new LinkedHashSet<String>();
        supertypes(t, server, all);
        for (var name : all) {
            var c = server.get(name);
            var m = c.methods.get(key);
            if (m != null && (c.access & 0x0200) != 0 && (m.access & 0x0408) == 0) return m;
        }
        return abstractOne;
    }

    static boolean isBroken(Method m, int depth) {
        if (m.stub) return true;
        var known = broken.get(m);
        if (known != null) return known;
        if (depth > 5) return false;
        broken.put(m, false);
        boolean result = false;
        for (var r : m.calls) {
            // Our host classes are compiled against the server jar and run Minecraft's classes from it.
            if (m.host && starts(r.owner, INTERNAL) && !server.containsKey(r.owner)) continue;
            // Only calls the method cannot avoid choosing: static, constructors, and the server singletons.
            if (r.op == 184 || r.op == 183) {
                if (starts(r.owner, INTERNAL) && !server.containsKey(r.owner)) result = true;
                else if (server(r.owner)) result = !answered(r, depth + 1);
            } else if ((r.op == 185 || r.op == 182) && (r.owner.equals("org/bukkit/Server") || r.owner.equals("org/bukkit/UnsafeValues"))) {
                result = !answered(r, depth + 1);
            }
            if (result) break;
        }
        broken.put(m, result);
        return result;
    }

    static boolean answered(Ref r, int depth) {
        if (r.owner.startsWith("[")) return true;
        var owner = server.get(r.owner);
        if (owner == null) return false;
        // Paper finds its registries through a service the server jar provides; MC Hyper has none yet.
        if (r.owner.equals("io/papermc/paper/registry/RegistryAccess")) return false;
        if (r.op <= 181) {
            var clinit = owner.methods.get("<clinit>()V");
            return clinit == null || !isBroken(clinit, depth);
        }
        String key = r.name + r.desc;
        if (r.op == 184 || r.op == 183) {
            var m = resolve(owner, key);
            return m == null ? inherited(owner, key) : (m.access & 0x0400) == 0 && !isBroken(m, depth);
        }
        for (var t : implementers.getOrDefault(r.owner, List.of())) {
            var m = resolve(t, key);
            if (m == null ? inherited(t, key) : (m.access & 0x0400) == 0 && !isBroken(m, depth)) return true;
        }
        return false;
    }

    /** A method a JDK superclass or interface supplies (an enum's `name`, a record's `equals`). */
    static boolean inherited(Type t, String key) {
        var all = new LinkedHashSet<String>();
        supertypes(t, server, all);
        for (var name : all) {
            var c = server.get(name);
            if (c.parent != null && c.parent.startsWith("java/") && !c.parent.equals("java/lang/Object")) return true;
            for (var i : c.interfaces) if (i.startsWith("java/")) return true;
        }
        return key.equals("equals(Ljava/lang/Object;)Z") || key.equals("hashCode()I") || key.equals("toString()Ljava/lang/String;")
                || key.equals("getClass()Ljava/lang/Class;");
    }

    static String family(String owner) {
        if (starts(owner, INTERNAL) && !owner.startsWith("com/mojang/brigadier/")) return "server internals (NMS/CraftBukkit)";
        if (owner.contains("/event/")) return "events";
        if (owner.startsWith("net/kyori/") || owner.startsWith("net/md_5/") || owner.equals("org/bukkit/ChatColor")) return "chat text";
        if (owner.matches("org/bukkit/(Registry|Sound|Particle|Tag|NamespacedKey|Art|Instrument|Effect|Note).*|org/bukkit/(enchantments|potion|attribute|advancement|loot|damage)/.*|io/papermc/paper/registry/.*")) return "registries";
        if (owner.matches("org/bukkit/(inventory|map)/.*|org/bukkit/(Material|FireworkEffect|DyeColor|Color).*|io/papermc/paper/(inventory|datacomponent)/.*")) return "items and inventories";
        if (owner.startsWith("org/bukkit/persistence/")) return "persistent data";
        if (owner.matches("org/bukkit/(entity/(Player|HumanEntity)|OfflinePlayer|profile/|BanList|BanEntry).*|org/bukkit/ban/.*|com/destroystokyo/paper/profile/.*")) return "player";
        if (owner.startsWith("org/bukkit/entity/") || owner.startsWith("com/destroystokyo/paper/entity/") || owner.startsWith("io/papermc/paper/entity/")) return "entities";
        if (owner.matches("org/bukkit/(block|generator)/.*|org/bukkit/(World|Chunk|Location|Axis|HeightMap|GameRule|Difficulty|Rotation|TreeType|StructureType).*|org/bukkit/(util|structure|material)/.*|io/papermc/paper/(math|world|block)/.*")) return "world and blocks";
        if (owner.startsWith("org/bukkit/command/") || owner.startsWith("org/bukkit/permissions/") || owner.startsWith("com/mojang/brigadier/") || owner.startsWith("io/papermc/paper/command/")) return "commands and permissions";
        if (owner.startsWith("org/bukkit/scheduler/") || owner.startsWith("io/papermc/paper/threadedregions/")) return "scheduler";
        if (owner.startsWith("org/bukkit/configuration/")) return "configuration";
        if (owner.startsWith("org/bukkit/plugin/")) return "plugin services and messaging";
        if (owner.startsWith("org/bukkit/scoreboard/") || owner.startsWith("org/bukkit/boss/")) return "scoreboard and boss bar";
        if (owner.equals("org/bukkit/Server") || owner.equals("org/bukkit/Bukkit")) return "server";
        return "other";
    }

    static final class Gap {
        int sites;
        final Set<String> plugins = new TreeSet<>();
        void add(String plugin) { sites++; plugins.add(plugin); }
    }

    static List<Map.Entry<String, Gap>> ranked(Map<String, Gap> gaps) {
        return gaps.entrySet().stream()
                .sorted(Comparator.<Map.Entry<String, Gap>>comparingInt(e -> -e.getValue().plugins.size())
                        .thenComparingInt(e -> -e.getValue().sites).thenComparing(Map.Entry::getKey))
                .toList();
    }

    public static void main(String[] args) throws Exception {
        long started = System.nanoTime();
        int top = 40;
        String only = null;
        for (int i = 0; i + 1 < args.length; i += 2) {
            if (args[i].equals("--top")) top = Integer.parseInt(args[i + 1]);
            if (args[i].equals("--plugin")) only = args[i + 1];
        }
        var home = Path.of(System.getProperty("user.home"));
        var paper = Path.of(System.getenv().getOrDefault("MC_PAPER_1211_DIR", home.resolve(".mmt/mc-hyper/paper/1.21.1").toString()));
        List<Path> libraries;
        try (var walk = Stream.concat(Files.walk(paper.resolve("libraries")), Files.walk(paper.resolve("versions")))) {
            libraries = walk.filter(p -> p.toString().endsWith(".jar")).sorted().toList();
        }
        // Of the server jar's own classes only CraftBukkit's inventories and items run here (`mchyper/Game`).
        for (var lib : libraries.parallelStream().map(p -> {
            try {
                return jar(p, n -> n.startsWith("org/bukkit/") && !n.startsWith("org/bukkit/craftbukkit/")
                        || n.startsWith("org/bukkit/craftbukkit/inventory/") || n.startsWith("org/bukkit/craftbukkit/persistence/")
                        || n.startsWith("org/bukkit/craftbukkit/scoreboard/")
                        || starts(n, API) && !n.startsWith("org/bukkit/"));
            } catch (IOException e) {
                throw new UncheckedIOException(e);
            }
        }).toList()) lib.forEach(server::putIfAbsent);
        // They run against the server jar itself, so nothing they reach is missing.
        for (var t : server.values()) {
            if (t.name.startsWith("org/bukkit/craftbukkit/inventory/") || t.name.startsWith("org/bukkit/craftbukkit/persistence/")
                    || t.name.startsWith("org/bukkit/craftbukkit/scoreboard/")) t.methods.values().forEach(m -> broken.put(m, false));
        }
        var embedded = Pattern.compile("\\(\"([^\"]+)\", \"([0-9a-f]+)\"\\)");
        var source = Files.readString(Path.of("blood-server/mc-proto/bukkit_host_classes.blood"));
        var match = embedded.matcher(source);
        while (match.find()) {
            var t = parse(HexFormat.of().parseHex(match.group(2)));
            t.host = true;
            // What Stubs.java generates for a member MC Hyper has not built.
            for (var m : t.methods.values()) {
                m.host = true;
                if (m.calls.size() == 1 && m.calls.get(0).owner.equals("mchyper/Log") && m.calls.get(0).name.equals("missing")) m.stub = true;
            }
            server.put(t.name, t);
            for (var m : t.methods.values()) raised.addAll(m.news);
        }
        raised.add("org/bukkit/event/server/PluginEnableEvent");
        raised.add("org/bukkit/event/server/PluginDisableEvent");
        for (var t : server.values()) {
            // Plugins subclass abstract API classes (JavaPlugin, BukkitRunnable), so those hold objects too.
            if ((t.access & 0x0200) != 0) continue;
            var all = new LinkedHashSet<String>();
            supertypes(t, server, all);
            for (var name : all) implementers.computeIfAbsent(name, k -> new ArrayList<>()).add(t);
        }

        var corpus = Path.of(System.getenv().getOrDefault("MC_PLUGIN_CORPUS", home.resolve(".cache/mc-hyper/corpus").toString()));
        List<Path> plugins;
        try (var list = Files.list(corpus)) {
            plugins = list.filter(p -> p.toString().endsWith(".jar")).sorted().toList();
        }
        var missing = new HashMap<String, Gap>();
        var families = new HashMap<String, Gap>();
        var familyTotals = new HashMap<String, Integer>();
        var events = new HashMap<String, Gap>();
        var coverage = new LinkedHashMap<String, int[]>();
        var answers = new HashMap<Ref, Boolean>();
        var methods = new HashSet<Ref>();
        int sites = 0, served = 0, handlers = 0, heard = 0, internalSites = 0;
        var internalPlugins = new HashSet<String>();
        for (var path : plugins) {
            String plugin = path.getFileName().toString().replaceAll("\\.jar$", "");
            var classes = jar(path, n -> !starts(n, API) || n.startsWith("org/bukkit/craftbukkit/"));
            // A mod jar that also lists Paper carries no plugin.
            try (var zip = new ZipFile(path.toFile())) {
                if (zip.getEntry("plugin.yml") == null && zip.getEntry("paper-plugin.yml") == null) continue;
            }
            var mine = coverage.computeIfAbsent(plugin, k -> new int[2]);
            for (var t : classes.values()) {
                for (var m : t.methods.values()) {
                    if (m.handler) {
                        for (var key : t.methods.keySet()) {
                            if (t.methods.get(key) != m) continue;
                            int from = key.indexOf("(L"), to = key.indexOf(';');
                            if (from < 0 || to < 0) continue;
                            String event = key.substring(from + 2, to);
                            handlers++;
                            boolean ok = raised.stream().anyMatch(r -> {
                                var all = new LinkedHashSet<String>();
                                supertypes(server.get(r), server, all);
                                return all.contains(event);
                            });
                            if (ok) heard++;
                            else events.computeIfAbsent(event, k -> new Gap()).add(plugin);
                        }
                    }
                    for (var r : m.calls) {
                        String owner = r.owner;
                        // A call through the plugin's own subclass (`this.getConfig()`) is an API call.
                        var seen = classes.get(owner);
                        while (seen != null && !seen.methods.containsKey(r.name + r.desc) && !seen.fields.contains(r.name)) {
                            String next = seen.parent != null && server(seen.parent) ? seen.parent : null;
                            if (next == null) {
                                for (var i : seen.interfaces) if (server(i)) next = i;
                            }
                            if (next != null) {
                                owner = next;
                                break;
                            }
                            seen = classes.get(seen.parent);
                        }
                        if (!server(owner) || classes.containsKey(owner)) continue;
                        var ref = owner.equals(r.owner) ? r : new Ref(r.op, owner, r.name, r.desc);
                        boolean ok = answers.computeIfAbsent(ref, x -> answered(x, 0));
                        String family = family(owner);
                        // Server internals are counted apart: a few bridge plugins hold most of those sites.
                        if (!ok && family.startsWith("server internals")) {
                            internalSites++;
                            internalPlugins.add(plugin);
                            missing.computeIfAbsent("internals " + owner.substring(owner.lastIndexOf('/') + 1) + "." + r.name, k -> new Gap()).add(plugin);
                            continue;
                        }
                        methods.add(ref);
                        sites++;
                        mine[0]++;
                        familyTotals.merge(family, 1, Integer::sum);
                        if (ok) {
                            served++;
                            mine[1]++;
                        } else {
                            families.computeIfAbsent(family, k -> new Gap()).add(plugin);
                            String label = owner.substring(owner.lastIndexOf('/') + 1) + "." + r.name
                                    + (r.op <= 181 ? "" : "(" + r.desc.substring(1, r.desc.indexOf(')')).replaceAll("L(?:[\\w$]+/)*", "") + ")");
                            missing.computeIfAbsent(label, k -> new Gap()).add(plugin);
                        }
                    }
                }
            }
        }

        if (only != null) {
            String wanted = only;
            ranked(missing).stream().filter(e -> e.getValue().plugins.contains(wanted))
                    .forEach(e -> System.out.println(e.getKey()));
            return;
        }
        long distinct = methods.stream().filter(answers::get).count();
        long complete = coverage.values().stream().filter(c -> c[0] == c[1]).count();
        System.out.printf("%d plugins: %d of %d API call sites answered (%.1f%%), %d of %d distinct members (%.1f%%)%n",
                coverage.size(), served, sites, 100.0 * served / sites, distinct, methods.size(), 100.0 * distinct / methods.size());
        System.out.printf("%d of %d event listeners can fire (%.1f%%); %d plugins have every call site answered%n",
                heard, handlers, 100.0 * heard / handlers, complete);
        System.out.printf("apart from those, %d call sites in %d plugins reach server internals (NMS/CraftBukkit), which MC Hyper has none of%n",
                internalSites, internalPlugins.size());
        System.out.println("\nfamily: unanswered sites / all sites, plugins affected");
        for (var e : ranked(families)) {
            System.out.printf("  %-36s %6d / %6d  %3d%n", e.getKey(), e.getValue().sites, familyTotals.get(e.getKey()), e.getValue().plugins.size());
        }
        System.out.println("\nmost wanted unanswered members: plugins, sites");
        ranked(missing).stream().limit(top).forEach(e -> System.out.printf("  %3d %5d  %s%n", e.getValue().plugins.size(), e.getValue().sites, e.getKey()));
        System.out.println("\nmost listened events never raised: plugins, listeners");
        ranked(events).stream().limit(top).forEach(e -> System.out.printf("  %3d %5d  %s%n", e.getValue().plugins.size(), e.getValue().sites,
                e.getKey().substring(e.getKey().lastIndexOf('/') + 1)));
        System.out.printf("%n%.1f s%n", (System.nanoTime() - started) / 1e9);
    }
}
