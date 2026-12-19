import java.io.*;
import java.lang.classfile.*;
import java.nio.file.*;
import java.util.jar.JarEntry;
import java.util.jar.JarFile;

// Inspect root classes only. Never load a class from an input into the JVM.
// Rust applies its normal dedicated-server annotation and constructor filters.
public final class ModConstructors {
    public static void main(String[] args) throws Exception {
        var parser = ClassFile.of();
        long last = System.nanoTime();
        try (var out = args.length == 1 ? Writer.nullWriter() : Files.newBufferedWriter(Path.of(args[1]))) {
            for (String line : Files.readAllLines(Path.of(args[0]))) {
                var row = line.split("\t", 3);
                if (!ApiDemand.digest(Path.of(row[2])).equals(row[1]))
                    throw new IOException("Changed archive " + row[2]);
                if (args.length == 1) continue;
                try (var jar = new JarFile(new File(row[2]), false, JarFile.OPEN_READ, Runtime.version())) {
                    for (var entry : (Iterable<JarEntry>)jar.versionedStream()::iterator) {
                        if (!entry.getName().endsWith(".class")) continue;
                        ClassModel c;
                        try (var in = jar.getInputStream(entry)) { c = parser.parse(in.readAllBytes()); }
                        var attrs = c.findAttribute(Attributes.runtimeVisibleAnnotations());
                        if (attrs.isEmpty()) continue;
                        for (var ann : attrs.get().annotations()) {
                            if (!ann.className().equalsString("Lnet/neoforged/fml/common/Mod;")) continue;
                            String name = ApiDemand.safe(c.thisClass().asInternalName());
                            out.write(row[0] + "\t" + name + "\n");
                            break;
                        }
                    }
                }
                if (System.nanoTime() - last > 10_000_000_000L) {
                    System.out.println("Inspected through archive " + row[0]);
                    last = System.nanoTime();
                }
            }
        }
    }
}
