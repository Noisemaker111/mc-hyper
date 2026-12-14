// Offline discovery: `java -jar mc-hyper.jar discover JAR|DIR... [--out FILE] [--rules FILE]` runs the same rules over every class in server jars (bundler and nested jars included); `track JAR` lists the tracking sweeps the patch would rewrite.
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
        if (a.length >= 2 && a[0].equals("track")) {
            track(new File(a[1]));
            return;
        }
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

    /** `track JAR`: the per-player tracking sweeps TrackSweep finds and proves in a server jar, with what each stays stock for. */
    static void track(File jar) throws Exception {
        final Map<String, byte[]> classes = new HashMap<String, byte[]>();
        InputStream in = new FileInputStream(jar);
        try { collect(new ZipInputStream(new BufferedInputStream(in)), classes); } finally { in.close(); }
        mchyper.patch.Sym.Classes from = new mchyper.patch.Sym.Classes() {
            final Map<String, org.objectweb.asm.tree.ClassNode> cache = new HashMap<String, org.objectweb.asm.tree.ClassNode>();
            @Override public org.objectweb.asm.tree.ClassNode get(String name) {
                if (cache.containsKey(name)) return cache.get(name);
                byte[] b = classes.get(name);
                org.objectweb.asm.tree.ClassNode cn = null;
                if (b != null) { cn = new org.objectweb.asm.tree.ClassNode(); new org.objectweb.asm.ClassReader(b).accept(cn, org.objectweb.asm.ClassReader.SKIP_FRAMES); }
                cache.put(name, cn);
                return cn;
            }
        };
        int scanned = 0, found = 0;
        for (Map.Entry<String, byte[]> e : new TreeMap<String, byte[]>(classes).entrySet()) {
            if (!mchyper.patch.TrackSweep.prefilter(e.getValue())) continue;
            scanned++;
            mchyper.patch.TrackSweep.Found f = mchyper.patch.TrackSweep.find(e.getValue(), null, from);
            for (mchyper.patch.TrackSweep.Loop l : f.loops) {
                found++;
                System.out.println("SWEEP " + l.where() + "\n  " + l.summary);
                mchyper.patch.TrackShape.Spec spec = mchyper.patch.TrackShape.analyze(from, l.tracker, l.update, l.desc);
                byte[] ops = mchyper.patch.TrackShape.generate(l.tracker, l.update, l.desc, spec, l.tracker.substring(0, l.tracker.lastIndexOf('/') + 1) + "MchyperTrackOps");
                System.out.println("  accessors " + ops.length + " bytes: ex=" + spec.ex + " ez=" + spec.ez + " px=" + spec.px + " pz=" + spec.pz + " seen=" + spec.seenSet + ".contains(" + spec.seenKey + ")");
                System.out.println("  mode: " + (spec.residual ? "residual: a skipped pair runs " + mchyper.patch.TrackShape.FAR + ", the update with its compare (instruction " + spec.cmpAt + ") fixed to out of range"
                    : "strict: a skipped pair does nothing"));
                System.out.println("  pass 2: " + mchyper.patch.TrackPass2.offline(from, spec));
            }
            for (String r : f.rejected) System.out.println("STOCK " + r);
        }
        System.out.println(scanned + " classes with loops scanned, " + found + " sweeps proved");
    }

    static void collect(ZipInputStream z, Map<String, byte[]> out) throws IOException {
        for (ZipEntry e; (e = z.getNextEntry()) != null; ) {
            String n = e.getName();
            if (n.endsWith(".class") && !n.endsWith("module-info.class") && !n.startsWith("META-INF/")) out.put(n.substring(0, n.length() - 6), readAll(z, false));
            else if (n.endsWith(".jar") && !n.startsWith("META-INF/libraries/")) collect(new ZipInputStream(new ByteArrayInputStream(readAll(z, false))), out);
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
