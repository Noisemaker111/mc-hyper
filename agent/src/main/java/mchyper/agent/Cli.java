// Offline discovery: `java -jar mc-hyper.jar discover JAR|DIR... [--out FILE] [--rules FILE]` runs the same rules over every class in server jars (bundler and nested jars included).
package mchyper.agent;

import java.io.*;
import java.nio.charset.Charset;
import java.util.*;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;
import mchyper.discovery.Discovery;

public final class Cli {
    private Cli() {}

    public static void main(String[] a) throws Exception {
        if (a.length >= 3 && a[0].equals("facts")) {
            facts(new File(a[1]), new HashSet<String>(Arrays.asList(a).subList(2, a.length)));
            return;
        }
        if (a.length < 2 || !a[0].equals("discover")) {
            System.out.println("usage: java -jar mc-hyper.jar discover JAR|DIR... [--out FILE] [--rules FILE]\n"
                + "as an agent: -javaagent:mc-hyper.jar[=mode=discover|patch,out=DIR,backend=native|java|off,native=PATH,fault=deflate|inflate,shadow=all|N/M]");
            System.exit(a.length == 0 ? 0 : 2);
        }
        String outFile = null, rules = null;
        List<File> inputs = new ArrayList<File>();
        for (int i = 1; i < a.length; i++) {
            if (a[i].equals("--out")) outFile = a[++i];
            else if (a[i].equals("--rules")) rules = a[++i];
            else inputs.add(new File(a[i]));
        }
        long t0 = System.nanoTime();
        Discovery d = new Discovery(rules != null ? Agent.read(new File(rules)) : Discovery.builtinRules());
        for (File f : inputs) {
            if (f.isDirectory()) walk(d, f, f);
            else {
                InputStream in = new FileInputStream(f);
                try { scanJar(d, new ZipInputStream(new BufferedInputStream(in)), f.getName()); } finally { in.close(); }
            }
        }
        Map<String, Object> m = new LinkedHashMap<String, Object>();
        List<String> names = new ArrayList<String>();
        for (File f : inputs) names.add(f.getPath());
        m.put("agent", Json.map("version", Agent.VERSION, "mode", "offline", "inputs", names, "millis", (System.nanoTime() - t0) / 1000000));
        m.put("subsystems", d.report());
        m.put("stats", d.stats());
        String json = Json.write(m);
        if (outFile == null) System.out.print(json);
        else {
            Writer w = new OutputStreamWriter(new FileOutputStream(outFile), Charset.forName("UTF-8"));
            try { w.write(json); } finally { w.close(); }
        }
    }

    /** `facts JAR CLASS...`: prints the bytecode facts rules see for the named classes (internal names, slashes), for writing rules. */
    static void facts(File jar, final Set<String> want) throws IOException {
        InputStream in = new FileInputStream(jar);
        try {
            factsIn(new ZipInputStream(new BufferedInputStream(in)), want);
        } finally {
            in.close();
        }
    }

    static void factsIn(ZipInputStream z, Set<String> want) throws IOException {
        for (ZipEntry e; (e = z.getNextEntry()) != null; ) {
            String n = e.getName();
            if (n.endsWith(".jar")) factsIn(new ZipInputStream(new ByteArrayInputStream(readAll(z, false))), want);
            if (!n.endsWith(".class") || !want.contains(n.substring(0, n.length() - 6))) continue;
            mchyper.discovery.Facts f = mchyper.discovery.Facts.of(readAll(z, false));
            System.out.println(f.name + " extends " + f.superName + " implements " + f.interfaces);
            for (mchyper.discovery.Facts.Field fd : f.fields) System.out.println("  field " + (fd.isStatic() ? "static " : "") + (fd.isFinal() ? "final " : "") + fd.desc + " " + fd.name);
            for (mchyper.discovery.Facts.Method m : f.methods) {
                System.out.println("  method " + m.id() + " insns=" + m.instructions + " loop=" + m.loop + " clock=" + m.clockCalls + " dcmp=" + m.dcmp
                    + " dmul=" + m.dmul + " darith=" + m.darith + " ownD=" + m.ownDoubleReads + " ints=" + m.ints + " longs=" + m.longs);
                Set<String> calls = new TreeSet<String>();
                for (String c : m.calls) if (c.indexOf('(') < 0) calls.add(c);
                if (!calls.isEmpty()) System.out.println("    calls " + calls);
                if (!m.news.isEmpty()) System.out.println("    news " + m.news);
            }
        }
    }

    static void walk(Discovery d, File root, File f) throws IOException {
        File[] kids = f.listFiles();
        if (kids == null) return;
        for (File k : kids) {
            if (k.isDirectory()) walk(d, root, k);
            else if (k.getName().endsWith(".class")) d.observe(readAll(new FileInputStream(k), true), "offline:" + root.getName());
        }
    }

    /** Reads every class, recursing into nested jars (Minecraft's bundler, Fabric jar-in-jar). */
    static void scanJar(Discovery d, ZipInputStream z, String origin) throws IOException {
        for (ZipEntry e; (e = z.getNextEntry()) != null; ) {
            String n = e.getName();
            if (n.endsWith(".class") && !n.endsWith("module-info.class") && !n.startsWith("META-INF/versions/")) {
                d.observe(readAll(z, false), "offline:" + origin);
            } else if (n.endsWith(".jar") && !n.startsWith("META-INF/libraries/")) {
                scanJar(d, new ZipInputStream(new ByteArrayInputStream(readAll(z, false))), n.substring(n.lastIndexOf('/') + 1));
            }
        }
    }

    static byte[] readAll(InputStream in, boolean close) throws IOException {
        try {
            ByteArrayOutputStream b = new ByteArrayOutputStream();
            byte[] buf = new byte[16384];
            for (int n; (n = in.read(buf)) > 0; ) b.write(buf, 0, n);
            return b.toByteArray();
        } finally {
            if (close) in.close();
        }
    }
}
