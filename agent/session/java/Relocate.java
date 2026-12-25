// Writes the harness's agent.jar with its own copy of ASM under session/asm. The game's loaders use ASM too: a drop-in that makes theirs cheaper must not make the harness cheaper with it.
import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.jar.*;
import org.objectweb.asm.*;
import org.objectweb.asm.commons.*;

public final class Relocate {
    static final String FROM = "org/objectweb/asm/", TO = "session/asm/";
    static final Remapper MAP = new Remapper() { @Override public String map(String n) { return n.startsWith(FROM) ? TO + n.substring(FROM.length()) : n; } };

    /** jar, manifest, classes folder, ASM jars... */
    public static void main(String[] a) throws Exception {
        TreeMap<String, byte[]> out = new TreeMap<>();
        for (File f : new File(a[2]).listFiles()) if (f.getName().startsWith("SessionAgent")) out.put(f.getName(), moved(Files.readAllBytes(f.toPath())));
        for (int i = 3; i < a.length; i++) try (JarFile lib = new JarFile(a[i])) {
            for (JarEntry e : Collections.list(lib.entries())) if (e.getName().startsWith(FROM) && e.getName().endsWith(".class"))
                try (InputStream in = lib.getInputStream(e)) { out.put(MAP.map(e.getName()), moved(in.readAllBytes())); }
        }
        try (InputStream mf = new FileInputStream(a[1]); JarOutputStream jar = new JarOutputStream(new FileOutputStream(a[0]), new Manifest(mf))) {
            for (Map.Entry<String, byte[]> e : out.entrySet()) { jar.putNextEntry(new JarEntry(e.getKey())); jar.write(e.getValue()); jar.closeEntry(); }
        }
    }

    static byte[] moved(byte[] b) {
        ClassWriter w = new ClassWriter(0);
        new ClassReader(b).accept(new ClassRemapper(w, MAP), 0);
        return w.toByteArray();
    }
}
