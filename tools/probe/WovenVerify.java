import java.io.*; import java.nio.file.*; import java.util.*; import java.util.jar.*; import java.util.zip.*;
/** Links every class in a woven folder, so HotSpot's bytecode verifier judges it. Nothing is initialized or run.
 *  Usage: java WovenVerify.java <woven folder> <file listing classpath jars, first wins> [report] */
public class WovenVerify {
  static void nest(byte[] jar, Map<String, byte[]> into) throws IOException {
    try (var in = new ZipInputStream(new ByteArrayInputStream(jar))) {
      for (ZipEntry e; (e = in.getNextEntry()) != null;) {
        if (e.getName().endsWith(".class")) into.putIfAbsent(e.getName(), in.readAllBytes());
        else if (e.getName().endsWith(".jar")) nest(in.readAllBytes(), into);
      }
    }
  }
  public static void main(String[] a) throws Exception {
    Path woven = Path.of(a[0]);
    Map<String, JarFile> at = new HashMap<>(); Map<String, byte[]> nested = new HashMap<>();
    for (String p : Files.readAllLines(Path.of(a[1]))) {
      JarFile j; try { j = new JarFile(p); } catch (IOException e) { continue; }
      for (JarEntry e : Collections.list(j.entries())) if (e.getName().endsWith(".class")) at.putIfAbsent(e.getName(), j);
      for (JarEntry e : Collections.list(j.entries())) if (e.getName().endsWith(".jar")) nest(j.getInputStream(e).readAllBytes(), nested);
    }
    ClassLoader loader = new ClassLoader(ClassLoader.getPlatformClassLoader()) {
      protected Class<?> findClass(String n) throws ClassNotFoundException {
        String f = n.replace('.', '/') + ".class";
        try {
          Path w = woven.resolve(f); byte[] b;
          if (Files.exists(w)) b = Files.readAllBytes(w);
          else { JarFile j = at.get(f); if (j != null) b = j.getInputStream(j.getEntry(f)).readAllBytes(); else if ((b = nested.get(f)) == null) throw new ClassNotFoundException(n); }
          return defineClass(n, b, 0, b.length);
        } catch (IOException e) { throw new ClassNotFoundException(n, e); }
      }
    };
    List<String> names; try (var w = Files.walk(woven)) { names = w.filter(p -> p.toString().endsWith(".class")).map(p -> woven.relativize(p).toString().replace(".class", "").replace('/', '.')).sorted().toList(); }
    int ok = 0, bad = 0, skip = 0; Map<String, Integer> kinds = new HashMap<>(); Map<String, Integer> why = new HashMap<>();
    PrintWriter detail = new PrintWriter(a.length > 2 ? a[2] : "/dev/null");
    for (String n : names) {
      try { Class.forName(n, false, loader).getDeclaredMethods(); ok++; }
      catch (VerifyError | ClassFormatError e) { bad++; String m = String.valueOf(e.getMessage());
        detail.println("=== " + n + "\n" + m);
        var r = java.util.regex.Pattern.compile("Reason:\\s*\\n\\s*(.*)").matcher(m);
        String k = (r.find() ? r.group(1) : m.split("\n")[0]).replaceAll("'[^']*'", "X").replaceAll("\\d+", "N");
        kinds.merge(k.length() > 130 ? k.substring(0, 130) : k, 1, Integer::sum); }
      catch (Throwable e) { skip++; String m = e.getClass().getSimpleName() + " " + e.getMessage(); why.merge(m.length() > 90 ? m.substring(0, 90) : m, 1, Integer::sum); }
    }
    detail.close();
    System.out.println("verified=" + ok + " rejected=" + bad + " unloadable=" + skip);
    kinds.entrySet().stream().sorted((x, y) -> y.getValue() - x.getValue()).limit(14).forEach(e -> System.out.println("  " + e.getValue() + "  " + e.getKey()));
    why.entrySet().stream().sorted((x, y) -> y.getValue() - x.getValue()).limit(6).forEach(e -> System.out.println("  skip " + e.getValue() + "  " + e.getKey()));
  }
}
