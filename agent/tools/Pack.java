// Build-time packer for mc-hyper.jar: relocates ASM to mchyper/shaded/asm in our classes and ASM's, adds resources and the agent manifest.
import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.jar.*;
import java.util.stream.*;
import org.objectweb.asm.*;
import org.objectweb.asm.commons.*;

public final class Pack {
    static final String FROM = "org/objectweb/asm/", TO = "mchyper/shaded/asm/";
    static final Set<String> HIDDEN = new HashSet<>(Arrays.asList("mchyper/bridge/HyperDeflater.class", "mchyper/bridge/HyperInflater.class",
        "mchyper/bridge/TrackOps.class", "mchyper/bridge/TrackStore.class", "mchyper/bridge/Track.class",
        "mchyper/bridge/IndexedArrayList.class", "mchyper/bridge/IndexedLinkedList.class"));

    public static void main(String[] a) throws Exception {
        Path jar = Paths.get(a[0]), classes = Paths.get(a[1]), resources = Paths.get(a[2]);
        Remapper remapper = new Remapper() {
            @Override public String map(String name) { return name.startsWith(FROM) ? TO + name.substring(FROM.length()) : name; }
        };
        Manifest mf = new Manifest();
        Attributes at = mf.getMainAttributes();
        at.put(Attributes.Name.MANIFEST_VERSION, "1.0");
        at.putValue("Premain-Class", "mchyper.agent.Boot");
        at.putValue("Agent-Class", "mchyper.agent.Boot");
        at.putValue("Main-Class", "mchyper.agent.Cli");
        at.putValue("Can-Redefine-Classes", "false");
        at.putValue("Can-Retransform-Classes", "true"); // tracking pass 2 puts a write barrier on an already-loaded entity class
        at.putValue("Implementation-Title", "mc-hyper");
        TreeMap<String, byte[]> entries = new TreeMap<>();
        try (Stream<Path> s = Files.walk(classes)) {
            for (Path p : (Iterable<Path>) s.filter(Files::isRegularFile)::iterator) {
                String n = classes.relativize(p).toString().replace('\\', '/');
                byte[] b = n.endsWith(".class") ? relocate(Files.readAllBytes(p), remapper) : Files.readAllBytes(p);
                // Classes that patched game code references are stored as .bin and defined into the boot loader by
                // Bridge.defineHidden: a loader that refuses classes it finds as resources in unknown jars (Fabric's Knot)
                // then finds no resource and delegates to the platform/boot loader instead.
                if (HIDDEN.contains(n)) n = n.substring(0, n.length() - ".class".length()) + ".bin";
                entries.put(n, b);
            }
        }
        if (Files.isDirectory(resources)) try (Stream<Path> s = Files.walk(resources)) {
            for (Path p : (Iterable<Path>) s.filter(Files::isRegularFile)::iterator)
                entries.put(resources.relativize(p).toString().replace('\\', '/'), Files.readAllBytes(p));
        }
        for (int i = 3; i < a.length; i++) try (JarFile lib = new JarFile(a[i])) {
            for (JarEntry e : Collections.list(lib.entries())) {
                String n = e.getName();
                if (e.isDirectory() || !n.startsWith(FROM) || !n.endsWith(".class")) continue;
                try (InputStream in = lib.getInputStream(e)) {
                    entries.put(TO + n.substring(FROM.length()), relocate(readAll(in), remapper));
                }
            }
        }
        Files.createDirectories(jar.getParent());
        try (JarOutputStream out = new JarOutputStream(Files.newOutputStream(jar), mf)) {
            Set<String> dirs = new HashSet<>();
            for (Map.Entry<String, byte[]> e : entries.entrySet()) {
                String n = e.getKey();
                for (int i = n.indexOf('/'); i >= 0; i = n.indexOf('/', i + 1)) {
                    String d = n.substring(0, i + 1);
                    if (dirs.add(d)) { JarEntry de = new JarEntry(d); de.setTime(0); out.putNextEntry(de); out.closeEntry(); }
                }
                JarEntry je = new JarEntry(n);
                je.setTime(0); // reproducible jar
                out.putNextEntry(je);
                out.write(e.getValue());
                out.closeEntry();
            }
        }
    }

    static byte[] relocate(byte[] bytes, Remapper remapper) {
        ClassReader r = new ClassReader(bytes);
        ClassWriter w = new ClassWriter(0);
        r.accept(new ClassRemapper(w, remapper), 0);
        byte[] out = w.toByteArray();
        // Every class ships as Java 8 (major 52): old loaders (Forge 1.12.2's FML) scan every classpath jar with an ASM that
        // rejects newer class files. The src/java9 classes only load on 9+, where their Java 9 API references resolve fine.
        int major = ((out[6] & 0xFF) << 8) | (out[7] & 0xFF);
        if (major > 52) { out[6] = 0; out[7] = 52; }
        return out;
    }

    static byte[] readAll(InputStream in) throws IOException {
        ByteArrayOutputStream b = new ByteArrayOutputStream();
        byte[] buf = new byte[8192];
        for (int n; (n = in.read(buf)) > 0; ) b.write(buf, 0, n);
        return b.toByteArray();
    }
}
