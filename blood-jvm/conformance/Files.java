import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.RandomAccessFile;
import java.nio.ByteBuffer;
import java.nio.channels.FileChannel;
import java.nio.charset.StandardCharsets;
import java.nio.file.NoSuchFileException;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.nio.file.StandardOpenOption;
import java.security.SecureRandom;
import java.util.Arrays;
import java.util.zip.Deflater;

/** `java.io`, `java.nio.file`, channels and compression on the platform's own natives, in the working directory. */
public class Files {
    static final StringBuilder out = new StringBuilder("R:");

    static void say(Object value) { out.append(value).append(' '); }

    // `Inflater` streams: input a few bytes at a time, output in small pieces, a gzip stream, a bad one.
    static void inflate(byte[] packed) throws Exception {
        var inflater = new java.util.zip.Inflater();
        byte[] chunk = new byte[100];
        int at = 0, total = 0, calls = 0;
        while (!inflater.finished()) {
            if (inflater.needsInput()) { int len = Math.min(7, packed.length - at); inflater.setInput(packed, at, len); at += len; }
            total += inflater.inflate(chunk);
            calls++;
        }
        say(total + "," + calls + "," + inflater.getAdler() + "," + inflater.getBytesRead() + "," + inflater.getRemaining());
        inflater.reset();
        inflater.setInput(packed);
        var direct = ByteBuffer.allocateDirect(2000);
        say(inflater.inflate(direct) + "," + inflater.finished() + "," + direct.get(1199));
        inflater.reset();
        inflater.setInput(new byte[] {1, 2, 3, 4});
        try { inflater.inflate(chunk); say("no error"); } catch (java.util.zip.DataFormatException e) { say("bad"); }
        inflater.end();
        var zipped = new java.io.ByteArrayOutputStream();
        try (var gz = new java.util.zip.GZIPOutputStream(zipped)) { for (int i = 0; i < 5000; i++) gz.write(i * 31); }
        byte[] plain = new java.util.zip.GZIPInputStream(new java.io.ByteArrayInputStream(zipped.toByteArray())).readAllBytes();
        say(plain.length + "," + Arrays.hashCode(plain));
    }

    // A watcher thread blocks on the directory while this one changes it, as config reloading does.
    /** Attributes a program gives a file, and a copy that takes them along. */
    static void attributes() throws Exception {
        Path from = Path.of("files-case/tagged.txt"), to = Path.of("files-case/copied.txt");
        java.nio.file.Files.writeString(from, "tagged");
        var view = java.nio.file.Files.getFileAttributeView(from, java.nio.file.attribute.UserDefinedFileAttributeView.class);
        try {
            view.write("colour", java.nio.ByteBuffer.wrap("green".getBytes()));
            view.write("gone", java.nio.ByteBuffer.wrap(new byte[3]));
            view.delete("gone");
            say(view.list() + "," + view.size("colour"));
        } catch (java.io.IOException | UnsupportedOperationException e) { say(e.getClass().getSimpleName()); }
        java.nio.file.Files.copy(from, to, java.nio.file.StandardCopyOption.REPLACE_EXISTING, java.nio.file.StandardCopyOption.COPY_ATTRIBUTES);
        say(java.nio.file.Files.readString(to));
        say(java.nio.file.Files.getFileAttributeView(to, java.nio.file.attribute.UserDefinedFileAttributeView.class).list());
    }

    static void watch() throws Exception {
        Path dir = java.nio.file.Files.createTempDirectory("watch");
        try (var watcher = java.nio.file.FileSystems.getDefault().newWatchService()) {
            dir.register(watcher, java.nio.file.StandardWatchEventKinds.ENTRY_CREATE);
            var seen = new StringBuilder();
            var thread = new Thread(() -> {
                try {
                    var key = watcher.take();
                    for (var event : key.pollEvents()) seen.append(event.kind().name()).append(':').append(event.context());
                } catch (InterruptedException e) { seen.append("interrupted"); }
            });
            thread.start();
            java.nio.file.Files.createFile(dir.resolve("a.toml"));
            thread.join(20000);
            say(seen);
        }
        java.nio.file.Files.delete(dir.resolve("a.toml"));
        java.nio.file.Files.delete(dir);
    }

    public static void main(String[] args) throws Exception {
        File dir = new File("files-case/nested");
        say(dir.mkdirs() || dir.isDirectory());
        File a = new File(dir, "a.txt");
        a.delete();
        attributes();
        say(a.createNewFile());
        say(a.createNewFile());
        try (FileOutputStream o = new FileOutputStream(a)) { o.write("hello".getBytes()); o.write('!'); }
        try (FileOutputStream o = new FileOutputStream(a, true)) { o.write("more".getBytes()); }
        say(a.exists() + "," + a.isFile() + "," + a.length() + "," + (a.lastModified() > 0) + "," + a.canRead() + "," + a.canWrite());
        try (FileInputStream i = new FileInputStream(a)) {
            say(i.available() + "," + i.read() + "," + i.skip(3) + "," + new String(i.readAllBytes()));
        }
        try (RandomAccessFile r = new RandomAccessFile(a, "rw")) {
            r.seek(2);
            r.write('L');
            r.setLength(8);
            say(r.length() + "," + r.getFilePointer());
        }
        say(a.getCanonicalPath().endsWith("nested" + File.separator + "a.txt"));
        say(new File("files-case/./nested/../nested/a.txt").getCanonicalPath().equals(a.getCanonicalPath()));
        File b = new File(dir, "b.txt");
        b.delete();
        say(a.renameTo(b) + "," + a.exists() + "," + String.join("+", dir.list()));
        say(b.setReadOnly() + "," + b.canWrite() + "," + b.setWritable(true) + "," + b.canWrite());
        say(dir.getUsableSpace() > 0);

        Path p = Path.of("files-case", "nio", "c.bin");
        java.nio.file.Files.createDirectories(p.getParent());
        java.nio.file.Files.write(p, "0123456789".getBytes(StandardCharsets.US_ASCII));
        say(java.nio.file.Files.isRegularFile(p) + "," + java.nio.file.Files.size(p) + "," + java.nio.file.Files.readString(p));
        say(java.nio.file.Files.isReadable(p) + "," + java.nio.file.Files.isWritable(p) + "," + java.nio.file.Files.exists(p.resolveSibling("none")));
        try (FileChannel c = FileChannel.open(p, StandardOpenOption.READ, StandardOpenOption.WRITE)) {
            var map = c.map(FileChannel.MapMode.READ_WRITE, 2, 5);
            map.put((byte) 'X');
            map.force();
            var lock = c.lock();
            say(lock.isValid());
            lock.release();
            ByteBuffer head = ByteBuffer.allocate(4);
            c.read(head, 1);
            c.position(c.size());
            c.write(ByteBuffer.wrap("ab".getBytes()));
            say(new String(head.array()) + "," + c.size());
        }
        try (FileChannel c = FileChannel.open(p, StandardOpenOption.APPEND)) { c.write(ByteBuffer.wrap("Z".getBytes())); }
        Path copy = p.resolveSibling("d.bin");
        java.nio.file.Files.copy(p, copy, StandardCopyOption.REPLACE_EXISTING);
        Path moved = p.resolveSibling("e.bin");
        java.nio.file.Files.move(copy, moved, StandardCopyOption.REPLACE_EXISTING);
        say(java.nio.file.Files.readString(moved));
        try (var list = java.nio.file.Files.list(p.getParent())) {
            say(String.join("+", list.map(x -> x.getFileName().toString()).sorted().toList()));
        }
        try (var walk = java.nio.file.Files.walk(Path.of("files-case"))) { say(walk.count() >= 5); }
        say(p.toRealPath().endsWith(p));
        say(java.nio.file.Files.getFileStore(p).getUsableSpace() > 0);
        try {
            java.nio.file.Files.readString(p.resolveSibling("none"));
        } catch (NoSuchFileException e) {
            say("missing");
        }
        java.nio.file.Files.delete(moved);
        java.nio.file.Files.delete(p);

        watch();

        byte[] text = "blood blood blood blood blood".repeat(40).getBytes();
        Deflater deflater = new Deflater(6);
        deflater.setInput(text);
        deflater.finish();
        byte[] packed = new byte[4096];
        int n = deflater.deflate(packed);
        say(n + "," + deflater.getAdler() + "," + Arrays.hashCode(Arrays.copyOf(packed, n)));
        deflater.end();
        inflate(Arrays.copyOf(packed, n));

        // A class-path resource opens through the zip file system, as the game reads its own assets.
        var self = Files.class.getResource("Files.class").toURI();
        try (var zip = java.nio.file.FileSystems.newFileSystem(self, java.util.Map.of())) {
            say(java.nio.file.Files.size(Path.of(self)) > 0);
        }

        // Bulk buffer copies move every primitive array, as vertex and uniform uploads do.
        var direct = ByteBuffer.allocateDirect(64).order(java.nio.ByteOrder.nativeOrder());
        float[] floats = {1.5f, -2.25f, 3f, 0f, 5f, 6f, 7f, 8f};
        direct.asFloatBuffer().put(floats);
        float[] back = new float[8];
        direct.asFloatBuffer().get(back);
        double[] doubles = {0.1, -7.5};
        direct.asDoubleBuffer().put(doubles);
        direct.asDoubleBuffer().get(doubles);
        say(Arrays.toString(back) + Arrays.toString(doubles));

        byte[] seed = new byte[32];
        new SecureRandom().nextBytes(seed);
        say(Arrays.hashCode(seed) != Arrays.hashCode(new byte[32]));
        say(ProcessHandle.current().pid() > 0);
        System.out.println(out.toString().trim());
        throw new RuntimeException(out.toString().trim());
    }
}
