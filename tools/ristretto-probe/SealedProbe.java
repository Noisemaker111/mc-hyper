import java.lang.module.ModuleFinder;
import java.net.URLClassLoader;
import java.nio.file.Path;
import java.util.List;
import java.util.Set;

public class SealedProbe {
    public static void main(String[] args) throws Exception {
        var jar = Path.of(args[0]);
        var boot = ModuleLayer.boot();
        var config = boot.configuration().resolve(ModuleFinder.of(jar), ModuleFinder.of(), Set.of("sample"));
        try (var loader = new URLClassLoader(new java.net.URL[]{jar.toUri().toURL()})) {
            var layer = ModuleLayer.defineModules(config, List.of(boot), name -> loader).layer();
            var module = layer.findModule("sample").orElseThrow();
            var base = loader.loadClass("sample.Base");
            var child = loader.loadClass("sample.Child");
            if (base.getModule() != module || child.getModule() != module || !base.isAssignableFrom(child))
                throw new AssertionError("Wrong module or hierarchy");
            System.out.println("SEALED_OK");
        }
    }
}
