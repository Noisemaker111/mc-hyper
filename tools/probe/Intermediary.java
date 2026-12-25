import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.jar.*;
import java.util.zip.*;
import jdk.internal.org.objectweb.asm.*;
import jdk.internal.org.objectweb.asm.commons.*;

/** Renames a vanilla server jar to Fabric's intermediary names, the classes a Fabric mod's mixins are written for.
 *  Usage: java --add-exports java.base/jdk.internal.org.objectweb.asm=ALL-UNNAMED --add-exports
 *  java.base/jdk.internal.org.objectweb.asm.commons=ALL-UNNAMED Intermediary.java <server.jar> <mappings.tiny jar> <out.jar> */
public class Intermediary {
  static final Map<String, String> classes = new HashMap<>(), members = new HashMap<>();
  static final Map<String, List<String>> parents = new HashMap<>();

  static String member(String owner, String key) {
    String found = members.get(owner + " " + key);
    if (found != null) return found;
    for (String up : parents.getOrDefault(owner, List.of())) {
      found = member(up, key);
      if (found != null) return found;
    }
    return null;
  }

  /** The bundled server jar keeps the game in META-INF/versions. */
  static byte[] game(Path jar) throws IOException {
    try (var outer = new ZipFile(jar.toFile())) {
      var inner = outer.stream().filter(e -> e.getName().startsWith("META-INF/versions/") && e.getName().endsWith(".jar")).findFirst();
      return inner.isPresent() ? outer.getInputStream(inner.get()).readAllBytes() : Files.readAllBytes(jar);
    }
  }

  public static void main(String[] a) throws IOException {
    try (var zip = new ZipFile(a[1])) {
      var tiny = new BufferedReader(new InputStreamReader(zip.getInputStream(zip.getEntry("mappings/mappings.tiny")), StandardCharsets.UTF_8));
      String owner = null;
      for (String line; (line = tiny.readLine()) != null;) {
        String[] p = line.split("\t");
        if (p[0].equals("c")) classes.put(owner = p[1], p[2]);
        else if (p.length > 4 && (p[1].equals("m") || p[1].equals("f"))) members.put(owner + " " + p[3] + " " + p[2], p[4]);
      }
    }
    Map<String, byte[]> entries = new LinkedHashMap<>();
    try (var in = new ZipInputStream(new ByteArrayInputStream(game(Path.of(a[0]))))) {
      for (ZipEntry e; (e = in.getNextEntry()) != null;) if (!e.isDirectory()) entries.put(e.getName(), in.readAllBytes());
    }
    entries.forEach((name, bytes) -> {
      if (!name.endsWith(".class")) return;
      var r = new ClassReader(bytes);
      List<String> up = new ArrayList<>(List.of(r.getInterfaces()));
      if (r.getSuperName() != null) up.add(0, r.getSuperName());
      parents.put(r.getClassName(), up);
    });
    var remapper = new Remapper() {
      @Override public String map(String n) { return classes.getOrDefault(n, n); }
      @Override public String mapMethodName(String o, String n, String d) { String m = member(o, n + " " + d); return m == null ? n : m; }
      @Override public String mapFieldName(String o, String n, String d) { String m = member(o, n + " " + d); return m == null ? n : m; }
    };
    try (var out = new JarOutputStream(Files.newOutputStream(Path.of(a[2])))) {
      for (var e : entries.entrySet()) {
        String name = e.getKey();
        byte[] bytes = e.getValue();
        if (name.endsWith(".class")) {
          var w = new ClassWriter(0);
          new ClassReader(bytes).accept(new ClassRemapper(w, remapper), 0);
          bytes = w.toByteArray();
          name = remapper.map(name.substring(0, name.length() - 6)) + ".class";
        } else if (name.startsWith("META-INF/")) continue;
        out.putNextEntry(new ZipEntry(name));
        out.write(bytes);
      }
    }
  }
}
