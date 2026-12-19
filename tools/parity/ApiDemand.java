import java.io.*;
import java.lang.classfile.*;
import java.lang.classfile.instruction.*;
import java.lang.constant.DirectMethodHandleDesc;
import java.nio.file.*;
import java.security.*;
import java.util.*;
import java.util.jar.*;
import java.util.zip.*;

// Read class files only. No class path, class initialization or mod code execution.
public final class ApiDemand {
    static String ownerOf(DirectMethodHandleDesc handle) {
        String descriptor = handle.owner().descriptorString();
        return descriptor.startsWith("L") ? descriptor.substring(1, descriptor.length()-1) : descriptor;
    }

    static String digest(Path file) throws Exception {
        var hash = MessageDigest.getInstance("SHA-256");
        try (var in = new DigestInputStream(Files.newInputStream(file), hash)) {
            in.transferTo(OutputStream.nullOutputStream());
        }
        return HexFormat.of().formatHex(hash.digest());
    }

    // Member names and descriptors are also TSV keys. Reject nonstandard
    // control characters instead of allowing a jar to inject extra rows.
    static String safe(String value) throws IOException {
        if (value.indexOf('\t') >= 0 || value.indexOf('\n') >= 0 || value.indexOf('\r') >= 0)
            throw new IOException("Invalid TSV identifier");
        return value;
    }

    // Compact facts are scoped to one immutable artifact. Resolution is always
    // redone across the selected set so a changed parent invalidates its children.
    static void extract(Path input, Path cache) throws Exception {
        Path tmp = Files.createTempFile(cache.getParent(), "index-", ".part");
        try {
            try (var jar = new JarFile(input.toFile(), false, JarFile.OPEN_READ, Runtime.version());
                 var out = new DataOutputStream(new BufferedOutputStream(new GZIPOutputStream(Files.newOutputStream(tmp))))) {
                var parser = ClassFile.of();
                for (var entry : (Iterable<JarEntry>)jar.versionedStream()::iterator) {
                    if (!entry.getName().endsWith(".class") || entry.getName().equals("module-info.class")) continue;
                    ClassModel c;
                    try (var in = jar.getInputStream(entry)) { c = parser.parse(in.readAllBytes()); }
                    out.writeUTF(c.thisClass().asInternalName());
                    out.writeUTF(c.superclass().map(t -> t.asInternalName()).orElse(""));
                    out.writeInt(c.interfaces().size());
                    for (var i : c.interfaces()) out.writeUTF(i.asInternalName());
                    out.writeInt(c.fields().size());
                    for (var f : c.fields()) {
                        out.writeUTF(f.fieldName().stringValue() + ":" + f.fieldType().stringValue());
                        out.writeInt(f.flags().flagsMask());
                    }
                    out.writeInt(c.methods().size());
                    for (var m : c.methods()) {
                        out.writeUTF(m.methodName().stringValue() + ":" + m.methodType().stringValue());
                        out.writeInt(m.flags().flagsMask());
                        if (m.code().isPresent()) for (var op : m.code().get()) {
                            if (op instanceof InvokeInstruction i) {
                                out.writeUTF(i.opcode().name());
                                out.writeUTF(i.owner().asInternalName() + "." + i.name().stringValue() + ":" + i.type().stringValue());
                            } else if (op instanceof FieldInstruction f) {
                                out.writeUTF("FIELD_" + f.opcode());
                                out.writeUTF(f.owner().asInternalName() + "." + f.name().stringValue() + ":" + f.type().stringValue());
                            } else if (op instanceof InvokeDynamicInstruction d) {
                                var b = d.bootstrapMethod();
                                String owner = b.owner().descriptorString();
                                boolean lambda = owner.equals("Ljava/lang/invoke/LambdaMetafactory;")
                                    && (b.methodName().equals("metafactory") || b.methodName().equals("altMetafactory"));
                                if (lambda && d.bootstrapArgs().size() > 1
                                        && d.bootstrapArgs().get(1) instanceof DirectMethodHandleDesc h) {
                                    out.writeUTF("HANDLE_" + h.kind());
                                    out.writeUTF(ownerOf(h) + "." + h.methodName() + ":" + h.lookupDescriptor());
                                }
                                out.writeUTF("BOOTSTRAP");
                                out.writeUTF(ownerOf(b) + "." + b.methodName() + ":" + b.lookupDescriptor());
                            }
                        }
                        out.writeUTF("");
                    }
                }
                out.writeUTF("");
            }
            if (!digest(input).equals(cache.getFileName().toString())) throw new IOException("Jar changed during scan");
            Files.move(tmp, cache, StandardCopyOption.ATOMIC_MOVE);
        } finally { Files.deleteIfExists(tmp); }
    }

    record Type(List<String> parents, Map<String, Integer> flags) {}
    static final class Demand {
        int jars, callers, sites, lastJar = -1;
        boolean virtual;
        String example;
    }
    final Map<String, Type> types = new HashMap<>();
    final Map<String, Demand> demand = new HashMap<>();
    final Map<String, List<String>> children = new HashMap<>();
    final Set<String> duplicates = new TreeSet<>();
    long handles, bootstraps, calls, fields;

    interface CallVisitor {
        void visit(String owner, String method, String op, String target);
    }

    void read(Path cache, int jar, Writer callbacks) throws IOException {
        read(cache, jar, callbacks, (owner, method, op, target) -> {});
    }

    void read(Path cache, int jar, Writer callbacks, CallVisitor visitor) throws IOException {
        try (var in = new DataInputStream(new BufferedInputStream(new GZIPInputStream(Files.newInputStream(cache))))) {
            for (String owner; !(owner = safe(in.readUTF())).isEmpty();) {
                var parents = new ArrayList<String>();
                String parent = in.readUTF();
                if (!parent.isEmpty()) parents.add(parent);
                for (int n = in.readInt(); n > 0; --n) parents.add(in.readUTF());
                var methods = new HashMap<String, Integer>();
                if (types.putIfAbsent(owner, new Type(parents, methods)) != null) duplicates.add(owner);
                for (String p : parents) children.computeIfAbsent(p, k -> new ArrayList<>()).add(owner);
                for (int n = in.readInt(); n > 0; --n) methods.put(in.readUTF(), in.readInt());
                for (int n = in.readInt(); n > 0; --n) {
                    String method = safe(in.readUTF());
                    methods.put(method, in.readInt());
                    var seen = new HashSet<String>();
                    for (String op; !(op = in.readUTF()).isEmpty();) {
                        String target = safe(in.readUTF());
                        visitor.visit(owner, method, op, target);
                        if (op.startsWith("HANDLE_") || op.equals("BOOTSTRAP")) {
                            callbacks.write(jar + "\t" + owner + "." + method + "\t" + op + "\t" + target + "\n");
                            if (op.equals("BOOTSTRAP")) bootstraps++; else handles++;
                        } else if (op.startsWith("FIELD_")) fields++;
                        else calls++;
                        var use = demand.computeIfAbsent(target, k -> new Demand());
                        if (use.lastJar != jar) { use.jars++; use.lastJar = jar; }
                        if (seen.add(target)) use.callers++;
                        use.sites++;
                        if (use.example == null) use.example = owner + "." + method;
                        use.virtual |= op.equals("INVOKEVIRTUAL") || op.equals("INVOKEINTERFACE")
                            || op.equals("HANDLE_VIRTUAL") || op.equals("HANDLE_INTERFACE_VIRTUAL");
                    }
                }
            }
            if (in.read() != -1) throw new IOException("Trailing cache data");
        }
    }

    // Conservatively enumerate possible bodies. Keep ambiguous classes and
    // external targets explicit. These edges are never execution receipts.
    String classify(String target, Demand use, Writer possible, Set<String> shims) throws IOException {
        int dot = target.indexOf('.');
        String root = target.substring(0, dot), key = target.substring(dot + 1);
        var pending = new ArrayDeque<String>();
        var seen = new HashSet<String>();
        pending.add(root);
        boolean found = false, ambiguous = false, incomplete = false;
        while (!pending.isEmpty()) {
            String owner = pending.remove();
            if (!seen.add(owner)) continue;
            if (duplicates.contains(owner)) ambiguous = true;
            Type type = types.get(owner);
            if (type == null) { incomplete = true; continue; }
            Integer access = type.flags.get(key);
            if (access != null) {
                found = true;
                if (use.virtual && !owner.equals(root) && (access & (0x0002 | 0x0008 | 0x0400)) == 0)
                    possible.write(target + "\t" + owner + "." + key + "\n");
                continue;
            }
            if (!key.startsWith("<")) pending.addAll(type.parents);
        }
        if (use.virtual) {
            pending.add(root);
            seen.clear();
            while (!pending.isEmpty()) {
                String owner = pending.remove();
                if (!seen.add(owner)) continue;
                pending.addAll(children.getOrDefault(owner, List.of()));
                Type type = types.get(owner);
                if (type == null || duplicates.contains(owner)) continue;
                Integer flags = type.flags.get(key);
                if (flags != null && (flags & (0x0002 | 0x0008 | 0x0400)) == 0)
                    possible.write(target + "\t" + owner + "." + key + "\n");
            }
        }
        if (ambiguous) return "ambiguous";
        if (shims.contains(target)) return "registered";
        if (found) return "declared";
        return incomplete ? "external" : "unresolved";
    }

    void run(Path cache, Path output, Path inputs, Path registry) throws Exception {
        Files.createDirectories(cache);
        var shims = new HashSet<>(Files.readAllLines(registry));
        var files = new LinkedHashMap<String, Path>();
        int hits = 0;
        long start = System.nanoTime();
        try (var manifest = Files.newBufferedWriter(output.resolve("inputs.tsv"));
             var callbacks = Files.newBufferedWriter(output.resolve("dynamic.tsv"))) {
            for (String name : Files.readAllLines(inputs)) {
                var file = Path.of(name);
                String hash = digest(file);
                if (files.putIfAbsent(hash, file) != null) continue;
                Path index = cache.resolve(hash);
                if (!Files.exists(index)) extract(file, index); else hits++;
                manifest.write(files.size() + "\t" + hash + "\t" + file + "\n");
                read(index, files.size(), callbacks);
            }
        }
        if (types.isEmpty() || demand.isEmpty()) throw new IOException("No compiled callers");
        var keys = new ArrayList<>(demand.keySet());
        keys.sort(Comparator.<String>comparingInt(k -> -demand.get(k).jars)
            .thenComparingInt(k -> -demand.get(k).callers).thenComparing(Comparator.naturalOrder()));
        try (var out = Files.newBufferedWriter(output.resolve("demand.tsv"));
             var possible = Files.newBufferedWriter(output.resolve("possible.tsv"))) {
            out.write("jars\tcallers\tsites\tstatus\ttarget\texample\n");
            for (String target : keys) {
                var d = demand.get(target);
                String status = classify(target, d, possible, shims);
                out.write(d.jars + "\t" + d.callers + "\t" + d.sites + "\t" + status + "\t" + target + "\t" + d.example + "\n");
            }
        }
        Files.write(output.resolve("duplicates.txt"), duplicates);
        System.out.printf("jars=%d reused=%d classes=%d duplicates=%d targets=%d calls=%d handles=%d bootstraps=%d fields=%d ms=%d%n",
            files.size(), hits, types.size(), duplicates.size(), keys.size(), calls, handles, bootstraps, fields, (System.nanoTime()-start)/1_000_000);
    }
    public static void main(String[] args) throws Exception {
        new ApiDemand().run(Path.of(args[0]), Path.of(args[1]), Path.of(args[2]), Path.of(args[3]));
    }
}
