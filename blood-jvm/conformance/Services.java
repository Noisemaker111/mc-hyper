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

    /** A class its own loader defined, asking for that loader's resources as `ResourceBundle` does: by module. */
    public static class Bundled implements java.util.function.Supplier<String> {
        public String get() {
            var module = getClass().getModule();
            return (module.getClassLoader() == getClass().getClassLoader()) + " " + module.isNamed()
                    + " " + java.util.ResourceBundle.getBundle("own", java.util.Locale.ROOT).getString("word");
        }
    }

    /** What a plugin's loader does with its own jar, which the class path does not hold. */
    static String ownResource() throws Exception {
        Path jar = Files.createTempFile("own", ".jar");
        try (var out = new java.util.jar.JarOutputStream(Files.newOutputStream(jar))) {
            out.putNextEntry(new java.util.zip.ZipEntry("own.txt"));
            out.write("own".getBytes());
            out.putNextEntry(new java.util.zip.ZipEntry("own.properties"));
            out.write("word=bundled".getBytes());
            out.putNextEntry(new java.util.zip.ZipEntry("Services$Bundled.class"));
            try (var bytes = Services.class.getResourceAsStream("Services$Bundled.class")) {
                out.write(bytes.readAllBytes());
            }
        }
        try (var loader = new URLClassLoader(new URL[] {jar.toUri().toURL()}, null); InputStream in = loader.getResourceAsStream("own.txt")) {
            var bundled = (java.util.function.Supplier<?>) loader.loadClass("Services$Bundled").getDeclaredConstructor().newInstance();
            return (in == null ? "missing" : new String(in.readAllBytes())) + " " + bundled.get();
        } finally {
            Files.delete(jar);
        }
    }

    /** A generic class local to a constructor, as injectors' type tokens are: its type resolves outwards. */
    public static class Scoped<T> {
        final String found;

        public Scoped(String name) {
            class Local extends java.util.ArrayList<T> {
            }
            found = Local.class.getGenericSuperclass().getTypeName() + " "
                    + Local.class.getEnclosingConstructor().getParameterCount();
        }
    }

    static <E extends Comparable<E>> java.util.List<E> sorted(E first) {
        return new java.util.ArrayList<>(java.util.List.of(first));
    }

    public static void main(String[] args) throws Exception {
        var sorted = Services.class.getDeclaredMethod("sorted", Comparable.class);
        LOG.append(sorted.getTypeParameters()[0].getBounds()[0].getTypeName()).append(' ')
                .append(sorted.getGenericReturnType().getTypeName()).append(' ')
                .append(sorted.getAnnotatedParameterTypes()[0].getType().getTypeName()).append(',');
        LOG.append(ownResource()).append(',').append(new Scoped<String>("x").found).append(',');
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
