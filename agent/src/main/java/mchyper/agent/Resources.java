// Reads files packed in the engine jar. The boot loader finds classes in a jar appended at run time, but not its resources, so they come straight from the jar.
package mchyper.agent;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.util.jar.JarFile;
import java.util.zip.ZipEntry;

public final class Resources {
    private Resources() {}

    /** The engine jar, set by Agent.start; null when the classes run from a plain class path (Cli, tests). */
    static volatile File jar;

    /** The named file (no leading slash), or null when absent. */
    public static InputStream open(String name) throws IOException {
        File j = jar;
        if (j == null) return Resources.class.getResourceAsStream("/" + name);
        JarFile f = new JarFile(j);
        try {
            ZipEntry e = f.getEntry(name);
            if (e == null) return null;
            InputStream in = f.getInputStream(e);
            ByteArrayOutputStream b = new ByteArrayOutputStream();
            byte[] buf = new byte[8192];
            for (int n; (n = in.read(buf)) > 0; ) b.write(buf, 0, n);
            return new ByteArrayInputStream(b.toByteArray());
        } finally {
            f.close();
        }
    }
}
