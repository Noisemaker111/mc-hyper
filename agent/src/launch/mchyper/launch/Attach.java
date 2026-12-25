// Loads an agent jar into this JVM over HotSpot's own attach socket (the protocol `jcmd` speaks), so no launch argument and no second JVM is needed. Linux, Java 16+.
package mchyper.launch;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.net.URI;
import java.net.URL;
import java.net.UnixDomainSocketAddress;
import java.nio.ByteBuffer;
import java.nio.channels.SocketChannel;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;

final class Attach {
    private Attach() {}

    /** The jar file a class came from, whichever loader defined it (file:, jar:file:, or NeoForge's union:). */
    static String home(Class<?> c) throws Exception {
        URL u = c.getProtectionDomain().getCodeSource().getLocation();
        String s = u.toString();
        if (s.startsWith("jar:")) s = s.substring(4);
        int bang = s.indexOf('!');
        if (bang >= 0) s = s.substring(0, bang);
        int hash = s.indexOf("%23");
        if (s.startsWith("union:") && hash >= 0) s = s.substring(0, hash);
        if (s.startsWith("union:")) s = "file:" + s.substring(6);
        File f = new File(new URI(s));
        if (!f.isFile()) throw new IllegalStateException("cannot find my own jar from " + u);
        return f.getAbsolutePath();
    }

    static void self() throws Exception { load(new File(home(Attach.class))); }

    static void load(File jar) throws Exception {
        long pid = ProcessHandle.current().pid();
        Path socket = Path.of(System.getProperty("java.io.tmpdir"), ".java_pid" + pid);
        if (!Files.exists(socket)) socket = Path.of("/tmp/.java_pid" + pid);
        if (!Files.exists(socket)) {
            // SIGQUIT with this file present opens the socket instead of printing a thread dump.
            Path ask = Path.of("/proc/self/cwd/.attach_pid" + pid);
            Files.createFile(ask);
            try {
                new ProcessBuilder("kill", "-QUIT", Long.toString(pid)).start().waitFor();
                for (int i = 0; i < 500 && !Files.exists(socket); i++) Thread.sleep(10);
            } finally {
                Files.deleteIfExists(ask);
            }
            if (!Files.exists(socket)) throw new IllegalStateException("this JVM did not open its attach socket");
        }
        try (SocketChannel c = SocketChannel.open(UnixDomainSocketAddress.of(socket))) {
            c.write(ByteBuffer.wrap(("1\0load\0instrument\0false\0" + jar.getAbsolutePath() + "=\0").getBytes(StandardCharsets.UTF_8)));
            ByteArrayOutputStream reply = new ByteArrayOutputStream();
            ByteBuffer b = ByteBuffer.allocate(4096);
            while (c.read(b) >= 0) { reply.write(b.array(), 0, b.position()); b.clear(); }
            String r = reply.toString("UTF-8").trim();
            if (!r.startsWith("0")) throw new IllegalStateException("the JVM refused the agent: " + r);
        }
    }
}
