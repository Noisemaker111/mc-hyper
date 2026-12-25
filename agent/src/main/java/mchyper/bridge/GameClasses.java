// Defines the drop-in's classes that live in the game's own packages (src/game), beside the game's and in its loader.
package mchyper.bridge;

import java.io.*;
import java.lang.invoke.MethodHandles;

final class GameClasses {
    private GameClasses() {}

    /** Null when every class was defined, else why not. */
    static String define(MethodHandles.Lookup in, String... names) {
        try {
            for (String n : names) {
                InputStream s = mchyper.agent.Resources.open("mchyper/game/" + n + ".bin");
                ByteArrayOutputStream o = new ByteArrayOutputStream();
                byte[] b = new byte[8192];
                try { for (int k; (k = s.read(b)) > 0; ) o.write(b, 0, k); } finally { s.close(); }
                MethodHandles.Lookup.class.getMethod("defineClass", byte[].class).invoke(in, (Object) o.toByteArray());
            }
            return null;
        } catch (Throwable t) {
            return "defining " + names[0] + ": " + (t.getCause() != null ? t.getCause() : t);
        }
    }
}
