// Build-time shader for the client accelerator agent: copies the agent classes and ASM into one dir with org/objectweb/asm moved to hyperclient/shaded/asm,
// so the agent never clashes with a loader's own ASM (Fabric refuses duplicate packages). Called by buildAccel in tools/client-accel.ts:
//   java -cp <this>;asm.jar;asm-tree.jar;asm-commons.jar Relocate <outDir> <agentClassesDir> <asm.jar> <asm-tree.jar> ...
// (Lives in relocate/, not build/: the repo .gitignore drops every build/ directory.)
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.Enumeration;
import java.util.stream.Stream;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.commons.ClassRemapper;
import org.objectweb.asm.commons.Remapper;

public class Relocate {
  static final String FROM = "org/objectweb/asm/";
  static final String TO = "hyperclient/shaded/asm/";

  static final Remapper MAP = new Remapper() {
    @Override
    public String map(String internalName) {
      return internalName.startsWith(FROM) ? TO + internalName.substring(FROM.length()) : internalName;
    }
  };

  static void write(Path out, byte[] cls) throws IOException {
    ClassReader r = new ClassReader(cls);
    ClassWriter w = new ClassWriter(0);
    r.accept(new ClassRemapper(w, MAP), 0);
    Path p = out.resolve(MAP.map(r.getClassName()) + ".class");
    Files.createDirectories(p.getParent());
    Files.write(p, w.toByteArray());
  }

  static byte[] readAll(InputStream in) throws IOException {
    ByteArrayOutputStream b = new ByteArrayOutputStream();
    byte[] buf = new byte[8192];
    for (int n; (n = in.read(buf)) > 0; ) b.write(buf, 0, n);
    return b.toByteArray();
  }

  public static void main(String[] a) throws IOException {
    Path out = Paths.get(a[0]);
    Path agent = Paths.get(a[1]);
    try (Stream<Path> s = Files.walk(agent)) {
      for (Path p : (Iterable<Path>) s.filter(x -> x.toString().endsWith(".class"))::iterator) write(out, Files.readAllBytes(p));
    }
    for (int i = 2; i < a.length; i++) {
      try (ZipFile z = new ZipFile(a[i])) {
        for (Enumeration<? extends ZipEntry> e = z.entries(); e.hasMoreElements(); ) {
          ZipEntry ze = e.nextElement();
          String n = ze.getName();
          if (!n.endsWith(".class") || n.startsWith("META-INF/") || n.endsWith("module-info.class")) continue;
          try (InputStream in = z.getInputStream(ze)) {
            write(out, readAll(in));
          }
        }
      }
    }
  }
}
