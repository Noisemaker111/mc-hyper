// The running agent (bootstrap-loaded): parses options, registers the transformer, runs discovery on every class, applies verified patches, writes the manifest.
package mchyper.agent;

import java.io.*;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.lang.management.ManagementFactory;
import java.nio.charset.Charset;
import java.security.ProtectionDomain;
import java.text.SimpleDateFormat;
import java.util.*;
import mchyper.bridge.Bridge;
import mchyper.bridge.NativeLib;
import mchyper.bridge.Track;
import mchyper.bridge.Shadow;
import mchyper.bridge.Classes;
import mchyper.discovery.Discovery;
import mchyper.map.F1Patch;
import mchyper.map.ServerMap;
import mchyper.patch.TrackSweep;
import mchyper.patch.ZipSwap;

public final class Agent {
    public static final String VERSION = "0.2.0";

    /** Options: -javaagent:mc-hyper.jar=mode=discover,out=DIR,backend=native|java|off,native=PATH,fault=deflate+inflate+track+f1,shadow=all|WARMUP/EVERY,rules=FILE,map=FILE,mapMode=proven|fixed|all,mapVerifyJar=on|off,track=on|off,trackMin=N,trackPass=1|2,trackFastAdd=on|off,dump=CLASS+CLASS or dump=wanted, every class a family looks at, or dump=all, every class there is (fault also takes trackpos) */
    static String mode = "patch", backend = "native", nativePath, fault, rulesFile, mapFile, mapMode = "proven";
    static boolean mapVerifyJar = true;
    static ServerMap serverMap;
    static String serverMapStatus = "off (no map= option)";
    static File out = new File("mc-hyper");
    static long warmup = 16, every = 64;
    static boolean track = true;
    static int trackMin = -1;
    static int trackPass = 2;
    /** Classes (internal names) whose bytes, as the JVM is handed them after every loader transform and mixin, go to out/classes. */
    static final Set<String> dump = new HashSet<String>();
    /** Track (a hidden bridge class, defined only in patch mode) is configured; never touch it otherwise. */
    static volatile boolean tracking;
    /** Why entity tracking is or is not patched this run; null until decided. */
    static String trackStatus = "off (discover mode)";

    /** Ask Linux for huge pages. */
    static boolean pages = true;

    static Discovery discovery;
    static Instrumentation inst;
    static String args;
    static final long started = System.currentTimeMillis();
    static final List<Map<String, Object>> patches = Collections.synchronizedList(new ArrayList<Map<String, Object>>());
    private static volatile int written = -1;

    private Agent() {}

    /** Starts the agent in direct-transformer mode (Forge 1.12.2 LaunchWrapper IClassTransformer, no Instrumentation / -javaagent). */
    public static void startDirect(String a, File jar) throws Exception {
        start(a, null, jar);
    }

    public static void start(String a, Instrumentation instrumentation, File jar) throws Exception {
        args = a == null ? "" : a;
        inst = instrumentation;
        Resources.jar = jar;
        for (String kv : args.split(",")) {
            int eq = kv.indexOf('=');
            if (eq < 0) continue;
            String k = kv.substring(0, eq).trim(), v = kv.substring(eq + 1).trim();
            if (k.equals("mode")) mode = v;
            else if (k.equals("out")) out = new File(v);
            else if (k.equals("backend")) backend = v;
            else if (k.equals("native")) nativePath = v;
            else if (k.equals("fault")) fault = v;
            else if (k.equals("rules")) rulesFile = v;
            else if (k.equals("map")) mapFile = v;
            else if (k.equals("mapMode")) mapMode = v;
            else if (k.equals("mapVerifyJar")) mapVerifyJar = !v.equals("off");
            else if (k.equals("deflateMin")) Bridge.minDeflate = Integer.parseInt(v);
            else if (k.equals("track")) track = !v.equals("off");
            else if (k.equals("trackMin")) trackMin = Integer.parseInt(v);
            else if (k.equals("pages")) pages = !v.equals("off");
            else if (k.equals("trackPass")) trackPass = Integer.parseInt(v);
            else if (k.equals("dump")) { for (String c : v.split("\\+")) if (!c.isEmpty()) dump.add(c.replace('.', '/')); }
            else if (k.equals("trackFastAdd")) mchyper.bridge.TrackStore.fastAddOff = v.equals("off");
            else if (k.equals("shadow")) {
                if (v.equals("all")) { warmup = Long.MAX_VALUE; every = 1; }
                else { String[] p = v.split("/"); warmup = Long.parseLong(p[0]); if (p.length > 1) every = Long.parseLong(p[1]); }
            }
        }
        if (!mode.equals("discover") && !mode.equals("patch")) throw new IllegalArgumentException("mode must be discover or patch, not " + mode);
        Log.open(out);
        Compiler.start();
        discovery = new Discovery(rulesFile != null ? read(new File(rulesFile)) : Discovery.builtinRules(), mode.equals("patch"));
        if (mode.equals("patch")) {
            if (backend.equals("native") && modular() && inst != null) {
                Log.info("native access: " + Class.forName("mchyper.agent.NativeAccess", true, null)
                    .getMethod("enable", Instrumentation.class).invoke(null, inst));
            }
            if (Bridge.defineHidden()) Bridge.configure(backend, nativePath, jar, fault, warmup, every);
            Log.info("bridge classes: " + Bridge.hiddenStatus());
            if (!Bridge.active() && !backend.equals("off")) Log.say("ENGINE OFF, the game runs at stock speed: " + Bridge.status() + "; bridge classes " + Bridge.hiddenStatus());
            if (Bridge.active() && fault == null) mchyper.bridge.Warm.start();
            mchyper.patch.Shared reads = new mchyper.patch.Shared();
            mchyper.bridge.Lanes.judge = reads;
            mchyper.bridge.Side.judge = reads;
            Log.info("huge pages: " + (pages ? mchyper.bridge.Pages.start() : "off (pages=off)"));
            if (!track) trackStatus = "off (track=off)";
            else if (!TrackSweep.supported()) trackStatus = "off: needs Java 15+ hidden classes, this is " + System.getProperty("java.version");
            else if (!Bridge.visibleFrom(null)) trackStatus = "off: bridge classes not defined (" + Bridge.hiddenStatus() + ")";
            else if (!NativeLib.loaded()) trackStatus = "off: no native kernel (" + NativeLib.status() + ")";
            else {
                Track.useNative();
                Track.armer = TrackSweep.ARMER;
                Track.ahead = true;
                Track.fault = fault != null && fault.contains("track");
                if (trackMin >= 0) Track.minEntries = trackMin;
                Track.pass2 = trackPass >= 2;
                if (Track.pass2) { mchyper.patch.TrackPass2.inst = inst; mchyper.patch.Writes.start(); }
                mchyper.bridge.TrackStore.faultPos(fault != null && fault.contains("trackpos"));
                tracking = true;
                trackStatus = "on: native trackXZ range mask" + (Track.pass2 ? ", pass 2 (persistent positions and watcher bits) where proved" : ", pass 1 only")
                    + (Track.fault ? "; FAULT INJECTION track (bound shrunk to a quarter)" : "") + (fault != null && fault.contains("trackpos") ? "; FAULT INJECTION trackpos (barrier drops writes)" : "");
            }
            if (track && !tracking) Log.say("entity tracking stays stock: " + trackStatus);
            Log.info("entity tracking: " + trackStatus);
            if (mapFile != null && !mapFile.isEmpty()) {
                try {
                    serverMap = ServerMap.load(new File(mapFile), mapMode, mapVerifyJar);
                    serverMapStatus = "on: " + serverMap.activeRows + " active of " + serverMap.loadedRows + " rows (" + mapFile + ", mode=" + mapMode + ", verifyJar=" + mapVerifyJar + ")";
                } catch (Throwable t) {
                    serverMap = null;
                    serverMapStatus = "failed to load " + mapFile + ": " + t;
                }
                Log.info("server map: " + serverMapStatus);
            }
        }
        if (inst != null) {
            ClassFileTransformer t = modular() ? (ClassFileTransformer) Class.forName("mchyper.agent.ModuleTransformer", true, null)
                .getConstructor().newInstance() : new Transformer();
            inst.addTransformer(t, false);
        }
        Thread writer = new Thread(new Runnable() {
            @Override public void run() {
                while (true) {
                    try {
                        Thread.sleep(5000);
                        mchyper.bridge.Pages.again();
                        if (mode.equals("patch") || written != discovery.version() + patches.size()) writeManifest("running");
                    } catch (InterruptedException e) {
                        return;
                    } catch (Throwable e) {
                        Log.info("manifest write failed: " + e);
                    }
                }
            }
        }, "mc-hyper manifest");
        writer.setDaemon(true);
        writer.start();
        Runtime.getRuntime().addShutdownHook(new Thread(new Runnable() {
            @Override public void run() { writeManifest("shutdown"); }
        }, "mc-hyper shutdown"));
        Log.say("v" + VERSION + " mode=" + mode + (mode.equals("patch") ? " compression=" + Bridge.status() : "") + "; " + discovery.rules.size()
            + " rules; manifest " + new File(out, "manifest.json").getAbsolutePath());
    }

    /** Rewrites per-player tracking sweeps in one class (TrackSweep) once their per-pair update is proved; null when nothing changes. */
    static byte[] track(ClassLoader loader, String name, byte[] bytes, Reads reads) {
        String cls = name.replace('/', '.');
        TrackSweep.Found f = TrackSweep.find(bytes, loader, TrackSweep.classes(loader));
        for (String r : f.rejected) patch("entity.tracking", cls, "skipped", "per-pair update not proved, stays stock: " + r);
        if (f.loops.isEmpty()) return null;
        if (!reads.ensure()) { patch("entity.tracking", cls, "skipped", "its module cannot read the bridge"); return null; }
        if (!visible(loader)) { patch("entity.tracking", cls, "skipped", "its class loader (" + loaderName(loader) + ") does not resolve the bridge classes to the agent's"); return null; }
        byte[] out = TrackSweep.rewrite(f);
        StringBuilder d = new StringBuilder();
        for (TrackSweep.Loop l : f.loops) d.append(d.length() > 0 ? "; " : "").append(l.where()).append(": ").append(l.summary)
            .append(l.provisional ? " (proved on the tracker's jar bytes; proved again on the bytes it is defined with, which decide)" : "");
        patch("entity.tracking", cls, "applied", d + "; stock update runs for masked or seen pairs only; shadow-verified at run time");
        return out;
    }

    static boolean modular() {
        try {
            Class.forName("java.lang.Module");
            return true;
        } catch (ClassNotFoundException e) {
            return false;
        }
    }

    /** Hook for the Java 9+ transformer: make a named module able to see mchyper.bridge before code in it is patched to use it. */
    public interface Reads { boolean ensure(); }

    public static final Reads ALWAYS = new Reads() { @Override public boolean ensure() { return true; } };

    static final class Transformer implements ClassFileTransformer {
        @Override public byte[] transform(ClassLoader loader, String name, Class<?> redefined, ProtectionDomain pd, byte[] bytes) {
            return Agent.transform(loader, name, pd, bytes, ALWAYS);
        }
    }

    /** Backwards-compatible overload for tests without a ProtectionDomain. */
    public static byte[] transform(ClassLoader loader, String name, byte[] bytes, Reads reads) {
        return transform(loader, name, null, bytes, reads);
    }

    /** Runs for every class any loader defines. Returns patched bytes or null (unchanged). Never throws. */
    public static byte[] transform(ClassLoader loader, String name, ProtectionDomain pd, byte[] bytes, Reads reads) {
        if (loader == null || name == null || bytes == null) return null;
        if (name.startsWith("java/") || name.startsWith("javax/") || name.startsWith("jdk/") || name.startsWith("sun/")
            || name.startsWith("com/sun/") || name.startsWith("mchyper/")
            || name.startsWith("org/objectweb/asm/") || name.startsWith("org/spongepowered/asm/")
            || name.startsWith("com/llamalad7/mixinextras/") || name.startsWith("org/apache/logging/")
            || name.startsWith("org/slf4j/") || name.startsWith("com/google/gson/")
            || name.startsWith("com/google/common/") || name.startsWith("com/electronwill/nightconfig/")
            || name.startsWith("it/unimi/dsi/fastutil/") || name.startsWith("com/mojang/datafixers/")
            || name.startsWith("com/mojang/brigadier/") || name.startsWith("com/fasterxml/jackson/")
            || name.startsWith("org/yaml/") || name.startsWith("org/jline/")
            || name.startsWith("joptsimple/") || name.startsWith("org/lwjgl/")) return null;
        try {
            mchyper.patch.VersionAdapter.observe(name);
            if (!dump.isEmpty() && (dump.contains(name) || dump.contains("all") || dump.contains("wanted") && wanted(name, bytes))) dumpClass(loader, name, bytes);
            boolean patching = mode.equals("patch");
            byte[] result = null;
            if (patching && TrackSweep.wanted(name)) {
                TrackSweep.capture(loader, name, bytes);
                String why = tracking ? TrackSweep.reprove(loader, name) : null;
                if (why != null) patch("entity.tracking", name.replace('/', '.'), "skipped", "per-pair update not proved on the defined class, its sweeps stay stock: " + why);
                else if (tracking && reads.ensure() && visible(loader)) result = TrackSweep.defined(loader, name, bytes);
            }
            long facts = patching ? Classes.facts(bytes) : 0;
            List<Discovery.Match> matches = Classes.may(facts, Classes.ZIP) ? discovery.observe(bytes, loaderName(loader)) : Collections.<Discovery.Match>emptyList();
            if (!patching) return null;
            for (Discovery.Match m : matches) {
                boolean streams = "stream-swap".equals(m.rule.patch);
                if (!streams && !"zip-swap".equals(m.rule.patch)) continue;
                String cls = name.replace('/', '.');
                if (!Bridge.active()) { patch(m.rule.id, cls, "skipped", "compression backend unavailable (" + Bridge.status() + ")"); continue; }
                if (discovery.matchedSoFar(m.rule.id) > m.rule.max) { patch(m.rule.id, cls, "skipped", "more classes match than the rule allows (" + m.rule.max + ")"); continue; }
                if (!reads.ensure()) { patch(m.rule.id, cls, "skipped", "its module cannot read the bridge"); continue; }
                if (!visible(loader)) { patch(m.rule.id, cls, "skipped", "its class loader (" + loaderName(loader) + ") does not resolve the bridge classes to the agent's"); continue; }
                byte[] now = result != null ? result : bytes;
                ZipSwap.Result r = streams ? mchyper.patch.StreamSwap.apply(now) : ZipSwap.apply(now);
                if (r.bytes == null) { patch(m.rule.id, cls, "skipped", r.detail); continue; }
                result = r.bytes;
                patch(m.rule.id, cls, "applied", r.detail + "; shadow-verified at run time");
            }
            for (mchyper.patch.FamilyPatch f : mchyper.patch.FamilyPatch.ALL) {
                byte[] now = result != null ? result : bytes;
                if (!Bridge.active() || !f.leansOn(name) && !(Classes.may(facts, f.needs()) && f.wants(name, now))) continue;
                String cls = name.replace('/', '.');
                if (!reads.ensure() || !visible(loader)) { patch(f.id(), cls, "skipped", "its class loader does not see the bridge"); continue; }
                ZipSwap.Result r = f.apply(loader, name, now);
                if (r == null) continue; // nothing of this family in it
                if (r.bytes != null) result = r.bytes;
                patch(f.id(), cls, r.bytes != null ? "applied" : "skipped", r.detail);
            }
            if (tracking && Classes.may(facts, Classes.SWEEP) && TrackSweep.prefilter(bytes)) {
                byte[] t = track(loader, name, result != null ? result : bytes, reads);
                if (t != null) result = t;
            }
            if (serverMap != null) {
                List<ServerMap.Entry> entries = serverMap.forClass(name);
                if (entries != null && !entries.isEmpty()) {
                    byte[] m = applyServerMap(loader, name, pd, result != null ? result : bytes, entries, reads);
                    if (m != null) result = m;
                }
            }
            if (tracking && Track.pass2) mchyper.patch.Writes.observe(name, result != null ? result : bytes, result != null ? 0 : facts); // facts hold places in the bytes they were read from
            return result;
        } catch (Throwable t) {
            Log.info("transform " + name + " failed, left stock: " + t);
            if (tracking && Track.pass2) mchyper.patch.Writes.observe(name, bytes, 0);
            return null;
        }
    }

    static byte[] applyServerMap(ClassLoader loader, String name, ProtectionDomain pd, byte[] bytes, List<ServerMap.Entry> entries, Reads reads) {
        String cls = name.replace('/', '.');
        List<ServerMap.Entry> matched = new ArrayList<ServerMap.Entry>();
        for (ServerMap.Entry e : entries) {
            if (!serverMap.jarMatches(e, pd)) patch("server-map.F1", cls, "skipped", e.id + ": jar sha256 mismatch or absent");
            else matched.add(e);
        }
        if (matched.isEmpty()) return null;
        if (!reads.ensure()) { patch("server-map.F1", cls, "skipped", "its module cannot read the bridge"); return null; }
        if (!visible(loader)) { patch("server-map.F1", cls, "skipped", "its class loader (" + loaderName(loader) + ") does not resolve the bridge classes to the agent's"); return null; }
        F1Patch.Outcome out = F1Patch.apply(bytes, matched);
        for (String s : out.skipped) patch("server-map.F1", cls, "skipped", s);
        for (String a : out.applied) patch("server-map.F1", cls, "applied", a + "; shadow-verified at run time");
        return out.bytes;
    }

    private static boolean wanted(String name, byte[] bytes) {
        for (mchyper.patch.FamilyPatch f : mchyper.patch.FamilyPatch.ALL) if (f.leansOn(name) || f.needs() < 0 && f.wants(name, bytes)) return true;
        return false;
    }

    /** Writes a class's defined bytes (out/classes/NAME.class; a second loader's copy gets @loader appended) for offline facts and tests. */
    static void dumpClass(ClassLoader loader, String name, byte[] bytes) {
        try {
            File f = new File(out, "classes/" + name + ".class");
            if (f.exists()) f = new File(out, "classes/" + name + "@" + Integer.toHexString(System.identityHashCode(loader)) + ".class");
            f.getParentFile().mkdirs();
            FileOutputStream o = new FileOutputStream(f);
            try { o.write(bytes); } finally { o.close(); }
            Log.info("dumped " + name + " (" + bytes.length + " bytes, " + loaderName(loader) + ") to " + f);
        } catch (Throwable t) {
            Log.info("dump of " + name + " failed: " + t);
        }
    }

    private static final Map<ClassLoader, Boolean> VISIBLE = new WeakHashMap<ClassLoader, Boolean>();

    /** Fail closed per loader: patched code must resolve HyperDeflater/HyperInflater to exactly the agent's classes. */
    static boolean visible(ClassLoader loader) {
        synchronized (VISIBLE) {
            Boolean v = VISIBLE.get(loader);
            if (v != null) return v;
        }
        boolean v = Bridge.visibleFrom(loader);
        synchronized (VISIBLE) { VISIBLE.put(loader, v); }
        Log.info("bridge " + (v ? "visible" : "NOT visible") + " from " + loader);
        return v;
    }

    static void patch(String rule, String cls, String status, String detail) {
        patches.add(Json.map("rule", rule, "class", cls, "status", status, "detail", detail));
        Log.info("patch " + status + ": " + rule + " in " + cls + " (" + detail + ")");
    }

    static String loaderName(ClassLoader l) {
        String n = l.getClass().getName();
        return n.substring(n.lastIndexOf('.') + 1);
    }

    static synchronized void writeManifest(String phase) {
        try {
            int v = discovery.version() + patches.size();
            Map<String, Object> m = new LinkedHashMap<String, Object>();
            SimpleDateFormat iso = new SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss.SSSXXX");
            m.put("agent", Json.map("version", VERSION, "mode", mode, "args", args, "phase", phase,
                "java", System.getProperty("java.version"), "vm", System.getProperty("java.vm.name"),
                "pid", ManagementFactory.getRuntimeMXBean().getName(), "started", iso.format(new Date(started)),
                "written", iso.format(new Date()), "uptimeSeconds", (System.currentTimeMillis() - started) / 1000));
            if (mode.equals("patch")) {
                m.put("compressionBackend", Bridge.status());
                m.put("hugePages", mchyper.bridge.Pages.status());
                m.put("entityTracking", Json.map("status", trackStatus, "sweeps", tracking ? Track.report() : new ArrayList<Object>(),
                    "writeIndex", tracking && Track.pass2 ? mchyper.patch.Writes.report() : "off"));
                m.put("serverMap", Json.map("status", serverMapStatus));
            }
            m.put("subsystems", discovery.report());
            synchronized (patches) { m.put("patches", new ArrayList<Object>(patches)); }
            m.put("shadow", Shadow.report());
            m.put("stats", discovery.stats());
            out.mkdirs();
            File tmp = new File(out, "manifest.json.tmp"), dst = new File(out, "manifest.json");
            Writer w = new OutputStreamWriter(new FileOutputStream(tmp), Charset.forName("UTF-8"));
            try { w.write(Json.write(m)); } finally { w.close(); }
            if (!tmp.renameTo(dst)) { dst.delete(); tmp.renameTo(dst); }
            written = v;
        } catch (Throwable t) {
            Log.info("manifest write failed: " + t);
        }
    }

    static String read(File f) throws IOException {
        InputStream in = new FileInputStream(f);
        try {
            ByteArrayOutputStream b = new ByteArrayOutputStream();
            byte[] buf = new byte[8192];
            for (int n; (n = in.read(buf)) > 0; ) b.write(buf, 0, n);
            return new String(b.toByteArray(), Charset.forName("UTF-8"));
        } finally {
            in.close();
        }
    }
}
