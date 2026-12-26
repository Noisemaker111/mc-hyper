import cpw.mods.jarhandling.SecureJar;
import java.net.URI;
import java.nio.file.*;
import java.security.MessageDigest;
import java.util.*;
import net.neoforged.fml.loading.moddiscovery.ModFile;
import net.neoforged.fml.loading.modscan.ModAnnotation;
import net.neoforged.neoforgespi.locating.*;

/** What NeoForge's own scanner finds in every jar of `MOD_SCAN_FOLDER`, and in the jars inside them: one line each, a digest of all of it in order. */
public class ModScan {
    static long took;

    static String text(Object v) {
        if (v instanceof Map<?, ?> m) { var t = new TreeMap<String, String>(); m.forEach((k, x) -> t.put(String.valueOf(k), text(x))); return t.toString(); }
        if (v instanceof List<?> l) { var b = new StringBuilder("["); for (Object o : l) b.append(text(o)).append(','); return b.append("]").toString(); }
        if (v instanceof ModAnnotation.EnumHolder e) return e.desc() + e.value();
        if (v != null && v.getClass().isArray()) { var b = new StringBuilder(v.getClass().getName()); for (int i = 0; i < java.lang.reflect.Array.getLength(v); i++) b.append(java.lang.reflect.Array.get(v, i)).append(','); return b.toString(); }
        return v == null ? "null" : v.getClass().getSimpleName() + ":" + v;
    }

    static void scan(String name, SecureJar jar, int depth) throws Exception {
        var file = new ModFile(jar, x -> null, IModFile.Type.LIBRARY, ModFileDiscoveryAttributes.DEFAULT);
        long t = System.nanoTime();
        var found = file.compileContent();
        took += System.nanoTime() - t;
        var status = ModFile.class.getDeclaredField("securityStatus");
        status.setAccessible(true);
        var b = new StringBuilder();
        for (var c : found.getClasses()) { var i = new TreeSet<String>(); c.interfaces().forEach(x -> i.add(x.toString())); b.append(c.clazz()).append('<').append(c.parent()).append(i).append('\n'); }
        for (var a : found.getAnnotations()) b.append(a.annotationType()).append(a.targetType()).append(a.clazz()).append(a.memberName()).append(text(a.annotationData())).append('\n');
        byte[] digest = MessageDigest.getInstance("SHA-1").digest(b.toString().getBytes("UTF-8"));
        System.out.println("SCAN " + name + " " + found.getClasses().size() + " " + found.getAnnotations().size() + " " + status.get(file) + " " + HexFormat.of().formatHex(digest));
        Path inside = jar.getPath("META-INF", "jarjar");
        if (depth > 2 || !Files.isDirectory(inside)) return;
        List<Path> jars;
        try (var s = Files.list(inside)) { jars = s.filter(p -> p.toString().endsWith(".jar")).toList(); }
        for (Path p : jars) {
            var files = FileSystems.newFileSystem(new URI("jij:" + p.toAbsolutePath().toUri().getRawSchemeSpecificPart()).normalize(), Map.of("packagePath", p));
            scan(name + "!" + p.getFileName(), SecureJar.from(files.getPath("/")), depth + 1);
        }
    }

    public static void main(String[] args) throws Exception {
        List<Path> jars;
        try (var s = Files.list(Path.of(System.getenv("MOD_SCAN_FOLDER")))) { jars = s.filter(p -> p.toString().endsWith(".jar")).sorted().toList(); }
        for (Path p : jars) scan(p.getFileName().toString(), SecureJar.from(p), 0);
        System.out.println("TOOK " + took / 1000000 + " ms");
        System.exit(0);
    }
}
