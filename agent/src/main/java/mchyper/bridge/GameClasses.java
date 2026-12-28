// Defines the drop-in's classes that live in the game's own packages (src/game), beside the game's and in its loader.
package mchyper.bridge;

import java.io.*;
import java.lang.invoke.MethodHandles;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import java.util.regex.*;

final class GameClasses {
    private GameClasses() {}

    private static final Pattern OURS = Pattern.compile("net/minecraft/[\\w/]*/(Hyper\\w+)");
    /** Each class defined so far, with those of ours its code calls. */
    private static final Map<String, Set<String>> CALLS = new ConcurrentHashMap<String, Set<String>>();

    /** The first of ours this one calls, itself included, that is not in the game: its patch may have stood down, or its place in the game is not loaded yet. Null when all are there. */
    static String missing(String name) {
        Deque<String> todo = new ArrayDeque<String>(Collections.singleton(name));
        Set<String> seen = new HashSet<String>();
        while (!todo.isEmpty()) {
            String n = todo.pop();
            if (!seen.add(n)) continue;
            Set<String> calls = CALLS.get(n);
            if (calls == null) return n;
            todo.addAll(calls);
        }
        return null;
    }

    private static byte[] read(String file) throws IOException {
        InputStream s = mchyper.agent.Resources.open("mchyper/game/" + file);
        ByteArrayOutputStream o = new ByteArrayOutputStream();
        byte[] b = new byte[8192];
        try { for (int k; (k = s.read(b)) > 0; ) o.write(b, 0, k); } finally { s.close(); }
        return o.toByteArray();
    }

    private static void define(MethodHandles.Lookup in, String name) throws Exception {
        byte[] code = read(name + ".bin");
        MethodHandles.Lookup.class.getMethod("defineClass", byte[].class).invoke(in, (Object) code);
        Set<String> calls = new HashSet<String>();
        for (Matcher m = OURS.matcher(new String(code, "ISO-8859-1")); m.find(); ) calls.add(m.group(1));
        String outer = name.split("\\$")[0];
        calls.remove(outer);
        if (outer.equals(name)) { // those inside it came first
            for (Map.Entry<String, Set<String>> e : CALLS.entrySet()) if (e.getKey().startsWith(name + "$")) calls.addAll(e.getValue());
        }
        CALLS.put(name, calls);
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
