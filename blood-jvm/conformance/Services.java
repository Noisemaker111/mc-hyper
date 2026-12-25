import java.io.InputStream;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ServiceConfigurationError;
import java.util.ServiceLoader;

/** ServiceLoader creates providers lazily and wraps their failures; an unbound native throws to its handler; a loader over its own
 * jar finds that jar's resources. */
public class Services {
    public interface Named { String name(); }

    static final StringBuilder LOG = new StringBuilder();

    public static class Broken implements Named {
        public Broken() { LOG.append("broken-ctor,"); throw new NoClassDefFoundError("absent/Type"); }
        public String name() { return "broken"; }
    }

    public static class Good implements Named {
        public Good() { LOG.append("good-ctor,"); }
        public String name() { return "good"; }
    }

    static native int unbound();

    static String probe() {
        try {
            return "bound " + unbound();
        } catch (UnsatisfiedLinkError e) {
            return "unbound";
        }
    }

    /** What a plugin's loader does with its own jar, which the class path does not hold. */
    static String ownResource() throws Exception {
        Path jar = Files.createTempFile("own", ".jar");
        try (var out = new java.util.jar.JarOutputStream(Files.newOutputStream(jar))) {
            out.putNextEntry(new java.util.zip.ZipEntry("own.txt"));
            out.write("own".getBytes());
        }
        try (var loader = new URLClassLoader(new URL[] {jar.toUri().toURL()}); InputStream in = loader.getResourceAsStream("own.txt")) {
            return in == null ? "missing" : new String(in.readAllBytes());
        } finally {
            Files.delete(jar);
        }
    }

    public static void main(String[] args) throws Exception {
        LOG.append(ownResource()).append(',');
        var providers = ServiceLoader.load(Named.class, Services.class.getClassLoader()).iterator();
        while (providers.hasNext()) {
            try {
                LOG.append(providers.next().name()).append(',');
            } catch (ServiceConfigurationError e) {
                LOG.append("error ").append(e.getCause().getMessage()).append(',');
            }
        }
        for (var provider : ServiceLoader.load(Named.class, Services.class.getClassLoader()).stream().toList()) {
            LOG.append(provider.type().getSimpleName()).append(',');
        }
        throw new RuntimeException("R:" + LOG + probe());
    }
}
