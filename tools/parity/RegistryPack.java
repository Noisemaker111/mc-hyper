import java.nio.file.*;
import java.util.zip.ZipFile;

// Use MMT's own Fabric packaging path, independent of the Rust runtime reader.
public class RegistryPack {
    public static void main(String[] args) throws Exception {
        String version = args[0];
        var back = new ModNames.Back(version, new GameDiff.Snap(version));
        Files.createDirectories(Path.of("intermediary"));
        for (String file : new String[]{"full.jar", "reduced.jar", "broken.jar", "placeable.jar"}) {
            Files.write(Path.of("intermediary", file), back.jar(Files.readAllBytes(Path.of(file))));
        }
        Files.copy(Path.of("oracle.txt"), Path.of("intermediary/oracle.txt"), StandardCopyOption.REPLACE_EXISTING);
        var names = new ModNames(Exposure.Intermediary.of(version));
        try (var api = new ZipFile(args[1])) {
            for (String module : new String[]{"fabric-registry-sync-v0", "fabric-networking-api-v1"}) {
                var entry = api.getEntry("META-INF/jars/" + module + "-0.116.18.jar");
                try (var stream = api.getInputStream(entry)) {
                    Files.write(Path.of(module + ".jar"), names.jar(stream.readAllBytes(), new ModNames.Counts()));
                }
            }
        }
    }
}
