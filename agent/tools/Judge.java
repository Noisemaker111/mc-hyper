// What the drop-in makes of a pack, in seconds and without starting it: the classes a real start saved (agent option dump=wanted), handed to the
// real agent again. `java -javaagent:mc-hyper.jar=out=DIR agent/tools/Judge.java SAVED/classes FOLDER`, then read DIR/mc-hyper.log.
// FOLDER is a server's (libraries/, mods/) or a client's (libraries/, game/mods/).
import java.io.*;
import java.net.*;
import java.nio.file.*;
import java.util.*;
import java.util.stream.*;

public class Judge {
    /** The jars a mod's jar carries, and theirs: Sodium's own classes are in one. */
    static void inside(Path jar, List<URL> jars) throws IOException {
        try (java.util.zip.ZipFile z = new java.util.zip.ZipFile(jar.toFile())) {
            for (java.util.zip.ZipEntry e : Collections.list(z.entries())) if (e.getName().startsWith("META-INF/jarjar/") && e.getName().endsWith(".jar")) {
                Path to = Files.createTempFile("judge", ".jar");
                to.toFile().deleteOnExit();
                try (InputStream in = z.getInputStream(e)) { Files.copy(in, to, StandardCopyOption.REPLACE_EXISTING); }
                jars.add(to.toUri().toURL());
                inside(to, jars);
            }
        }
    }

    public static void main(String[] a) throws Exception {
        Path saved = Paths.get(a[0]), server = Paths.get(a[1]);
        List<URL> jars = new ArrayList<>();
        for (String d : new String[] { "libraries", Files.exists(server.resolve("mods")) ? "mods" : "game/mods" }) try (Stream<Path> s = Files.walk(server.resolve(d))) {
            for (Path p : (Iterable<Path>) s.filter(p -> p.toString().endsWith(".jar")).sorted()::iterator) {
                boolean game = p.toString().contains("neoforge-") && (p.toString().endsWith("-server.jar") || p.toString().endsWith("-client.jar"));
                jars.add(game ? 0 : jars.size(), p.toUri().toURL()); // the game with NeoForge's changes before Mojang's own
                if (!d.equals("libraries")) inside(p, jars);
            }
        }
        List<String> names;
        try (Stream<Path> s = Files.walk(saved)) {
            names = s.filter(p -> p.toString().endsWith(".class") && !p.toString().contains("@")).sorted(Comparator.comparing((Path p) -> p.toFile().lastModified()))
                .map(p -> saved.relativize(p).toString().replace(".class", "").replace('/', '.')).collect(Collectors.toList());
        }
        URLClassLoader game = new URLClassLoader(jars.toArray(new URL[0]), Judge.class.getClassLoader()) {
            @Override protected Class<?> loadClass(String n, boolean link) throws ClassNotFoundException {
                Class<?> c = findLoadedClass(n);
                Path p = saved.resolve(n.replace('.', '/') + ".class");
                if (c != null || !Files.exists(p)) return c != null ? c : super.loadClass(n, link);
                try { byte[] b = Files.readAllBytes(p); return defineClass(n, b, 0, b.length); } catch (IOException e) { throw new ClassNotFoundException(n, e); }
            }
        };
        int seen = 0;
        for (String n : names) try { game.loadClass(n); seen++; } catch (Throwable t) { System.out.println("not judged: " + n + " (" + t + ")"); }
        System.out.println(seen + " of " + names.size() + " classes judged");
    }
}
