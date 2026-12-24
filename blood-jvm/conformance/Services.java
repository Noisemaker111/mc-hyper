import java.util.ServiceConfigurationError;
import java.util.ServiceLoader;

/** ServiceLoader creates providers lazily and wraps their failures; an unbound native throws to its handler. */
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

    public static void main(String[] args) {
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
