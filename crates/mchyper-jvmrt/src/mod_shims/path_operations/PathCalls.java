import java.io.IOException;
import java.nio.file.*;
import mezz.jei.common.config.legacy.LegacyConfigPaths;

class PathCalls {
    static String lexical() {
        StringBuilder out = new StringBuilder();
        for (String input : new String[]{"", ".", "a/..", "../..", "a/b/../../..",
                "C:/..", "C:./x", "C:a/..", "/../x", "//server/share/../x", "a.b/.../x"}) {
            Path p = Path.of(input);
            Path n = p.normalize();
            out.append(n.toString()).append(':').append(p == n).append(':')
                .append(n == n.normalize()).append('|');
        }
        return out.toString();
    }

    static String legacy() {
        return LegacyConfigPaths.get(Path.of("mods", "..", "./config"), null, "test.ini")
            .get(0).toString();
    }

    public static void main(String[] args) throws Exception {
        System.out.println(lexical());
        System.out.println(legacy());
        System.out.println(FileCalls.lookup());
        System.out.println(FileCalls.failures());
    }
}

class FileCalls {
    static String lookup() throws IOException {
        Path dir = Path.of("config");
        Path file = dir.resolve("Saved.txt");
        Files.writeString(file, "proof");
        Path p = Path.of("CONFIG/absent/.././saved.TXT");
        Path result = p.toRealPath();
        return new StringBuilder().append(result.toString()).append('|')
            .append(Files.readString(result)).append('|')
            .append(result == result.toRealPath()).append('|')
            .append(p.toRealPath(LinkOption.NOFOLLOW_LINKS).toString()).append('|')
            .append(file.resolve("..").toRealPath().toString()).append('|')
            .append(Path.of("").toRealPath().toString()).toString();
    }

    static String failures() throws IOException {
        StringBuilder out = new StringBuilder();
        for (String input : new String[]{"config/absent", "config/./absent/child",
                "config/saved.txt/child", "config/Saved.txt/child/leaf"}) {
            try {
                Path.of(input).toRealPath();
                throw new AssertionError(input);
            } catch (FileSystemException e) {
                out.append(e.getClass().getSimpleName()).append(':')
                    .append(e.getFile()).append(':').append(e.getReason()).append('|');
            }
        }
        try {
            Path.of("config").toRealPath((LinkOption[]) null);
            throw new AssertionError();
        } catch (NullPointerException expected) { out.append("null-array|"); }
        try {
            Path.of("absent").toRealPath((LinkOption) null);
            throw new AssertionError();
        } catch (NullPointerException expected) { out.append("null-option"); }
        return out.toString();
    }
}
