// Defines the drop-in's classes that live in the game's own packages (src/game), beside the game's and in its loader.
package mchyper.bridge;

import java.io.*;
import java.lang.invoke.MethodHandles;

final class GameClasses {
    private GameClasses() {}

    private static byte[] read(String file) throws IOException {
        InputStream s = mchyper.agent.Resources.open("mchyper/game/" + file);
        ByteArrayOutputStream o = new ByteArrayOutputStream();
        byte[] b = new byte[8192];
        try { for (int k; (k = s.read(b)) > 0; ) o.write(b, 0, k); } finally { s.close(); }
        return o.toByteArray();
    }

    private static void define(MethodHandles.Lookup in, String name) throws Exception {
        MethodHandles.Lookup.class.getMethod("defineClass", byte[].class).invoke(in, (Object) read(name + ".bin"));
    }

    /** Defines each class after those inside it. Null when every one was defined, else why not. */
    static String all(MethodHandles.Lookup in, String... names) {
        try {
            String[] all = new String(read("index.txt"), "UTF-8").split("\n");
            for (String n : names) {
                for (String inner : all) if (inner.startsWith(n + "$")) define(in, inner);
                define(in, n);
            }
            return null;
        } catch (Throwable t) {
            return "defining " + names[0] + ": " + (t.getCause() != null ? t.getCause() : t);
        }
    }
}
