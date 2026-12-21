// Accelerator bridge on the boot class path (JDK types only, so every class loader sees one copy): the switch, counters, and the cold path
// that compiles a model part into flat arrays by observing the stock cuboid compiler, then proves the fast path equal on random poses.
package hyperclient.boot;

import java.io.FileOutputStream;
import java.io.PrintStream;
import java.lang.reflect.Array;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.concurrent.ConcurrentHashMap;

public final class Bridge {
    private Bridge() {
    }

    /** Global switch: false = every part takes the stock path (A/B inside one JVM, and the headless parity test). */
    public static volatile boolean on = true;
    /** Parts emitted by the fast path / sent to the stock path (racy counters, render thread only). */
    public static long fastParts, stockParts;
    /** Parts compiled, and parts refused (shape not understood, or the self-check found a difference). */
    public static int compiled, refused, selfChecks;
    public static final Object STOCK = new Object();
    public static final List<String> notes = new ArrayList<>();

    /** What the agent found by structure for one model part class (internal names; method names as in the running game). */
    public static final class Shape {
        public String part, cubesField, compileName, compileDesc, cube, cubeCompile, poseStack, poseStackLast, addVertex;
    }

    public static final Map<String, Shape> shapes = new ConcurrentHashMap<>();
    private static PrintStream out;

    public static synchronized void note(String what) {
        if (notes.size() < 200) {
            notes.add(what);
        }
        if (out != null) {
            out.println("{\"note\":" + quote(what) + "}");
            out.flush();
        }
    }

    static String quote(String s) {
        return "\"" + s.replace("\\", "\\\\").replace("\"", "\\\"").replace("\n", " ") + "\"";
    }

    /** Stats file (JSONL): one line per note, and a counters line every second while the game runs. */
    public static synchronized void open(String file) {
        try {
            out = new PrintStream(new FileOutputStream(file, true), true, "UTF-8");
        } catch (Exception e) {
            return;
        }
        Thread t = new Thread(() -> {
            long last = -1;
            for (;;) {
                try {
                    Thread.sleep(1000);
                } catch (InterruptedException e) {
                    return;
                }
                long f = fastParts;
                if (f == last) {
                    continue;
                }
                last = f;
                synchronized (Bridge.class) {
                    out.println("{\"t\":" + System.currentTimeMillis() + ",\"fastParts\":" + f + ",\"stockParts\":" + stockParts + ",\"compiled\":" + compiled
                            + ",\"refused\":" + refused + ",\"selfChecks\":" + selfChecks + "}");
                }
            }
        }, "hyper-accel-stats");
        t.setDaemon(true);
        t.start();
    }

    // ---- cold path: compile a part ----------------------------------------------------------------------------------

    private static final Map<Class<?>, Resolved> resolved = new IdentityHashMap<>();

    /** Reflection handles for one part class, resolved once from the agent's Shape. */
    static final class Resolved {
        Field cubes, geo;
        Method cubeCompile, poseLast, poseMatrix, poseNormalMatrix, fast;
        Class<?> poseStack, consumer;
        String addVertex;
    }

    static synchronized Resolved resolve(Class<?> partClass) throws Exception {
        Resolved r = resolved.get(partClass);
        if (r != null) {
            return r;
        }
        Shape s = shapes.get(partClass.getName().replace('.', '/'));
        if (s == null) {
            throw new IllegalStateException("no shape registered for " + partClass.getName());
        }
        ClassLoader l = partClass.getClassLoader();
        r = new Resolved();
        r.cubes = partClass.getDeclaredField(s.cubesField);
        r.cubes.setAccessible(true);
        r.geo = partClass.getDeclaredField("hyper$c");
        Class<?> cube = Class.forName(s.cube.replace('/', '.'), false, l);
        for (Method m : cube.getDeclaredMethods()) {
            if (m.getName().equals(s.cubeCompile) && m.getParameterCount() == 5 && !Modifier.isStatic(m.getModifiers())) {
                r.cubeCompile = m;
            }
        }
        r.cubeCompile.setAccessible(true);
        r.consumer = r.cubeCompile.getParameterTypes()[1];
        // The hot path calls the defaults the agent injects into the consumer interface; without them the part stays stock.
        r.consumer.getMethod("hyper$kind");
        Class<?> pose = r.cubeCompile.getParameterTypes()[0];
        r.poseStack = Class.forName(s.poseStack.replace('/', '.'), false, l);
        r.poseLast = r.poseStack.getDeclaredMethod(s.poseStackLast);
        r.poseLast.setAccessible(true);
        for (Method m : pose.getDeclaredMethods()) {
            if (m.getParameterCount() == 0 && !Modifier.isStatic(m.getModifiers())) {
                if (m.getReturnType().getName().equals("org.joml.Matrix4f")) {
                    r.poseMatrix = m;
                } else if (m.getReturnType().getName().equals("org.joml.Matrix3f")) {
                    r.poseNormalMatrix = m;
                }
            }
        }
        for (Method m : partClass.getDeclaredMethods()) {
            if (m.getName().equals("hyper$fast")) {
                r.fast = m;
            }
        }
        r.fast.setAccessible(true);
        r.addVertex = s.addVertex;
        resolved.put(partClass, r);
        return r;
    }

    /** Called from the hot path the first time a part is drawn: Object[] geometry, or STOCK (then the part always takes the stock path). */
    public static Object compile(Object part, Object pose, Object buffer) {
        try {
            Resolved r = resolve(part.getClass());
            Object g = build(part, r);
            if (g == null) {
                refused++;
                return STOCK;
            }
            r.geo.set(part, g);
            String diff = selfCheck(part, g, r);
            if (diff != null) {
                refused++;
                note("refused part (self-check): " + diff);
                return STOCK;
            }
            compiled++;
            return g;
        } catch (Throwable e) {
            refused++;
            note("compile failed: " + e);
            return STOCK;
        }
    }

    /** Records every addVertex call made on it; answers hyper$kind with `kind`, returns itself from builder-style calls. */
    static final class Recorder implements InvocationHandler {
        final List<float[]> calls = new ArrayList<>();
        final String addVertex;
        Object self;

        Recorder(String addVertex) {
            this.addVertex = addVertex;
        }

        @Override
        public Object invoke(Object proxy, Method m, Object[] a) {
            String n = m.getName();
            if (n.equals(addVertex) && a != null && a.length == 11) {
                float[] v = new float[11];
                for (int i = 0; i < 11; i++) {
                    v[i] = a[i] instanceof Integer ? Float.intBitsToFloat((Integer) a[i]) : (Float) a[i];
                }
                calls.add(v);
                return null;
            }
            if (n.equals("hyper$kind")) {
                return 0;
            }
            if (n.equals("hashCode")) {
                return System.identityHashCode(proxy);
            }
            if (n.equals("equals")) {
                return proxy == a[0];
            }
            if (n.equals("toString")) {
                return "hyper-recorder";
            }
            Class<?> rt = m.getReturnType();
            if (rt.isInstance(proxy)) {
                return proxy;
            }
            if (rt == boolean.class) {
                return false;
            }
            if (rt == int.class) {
                return 0;
            }
            if (rt == float.class) {
                return 0f;
            }
            if (rt == long.class) {
                return 0L;
            }
            if (rt == double.class) {
                return 0d;
            }
            return null;
        }
    }

    static Object recorder(Resolved r, Recorder h) {
        Object p = Proxy.newProxyInstance(r.consumer.getClassLoader(), new Class<?>[]{r.consumer}, h);
        h.self = p;
        return p;
    }

    /**
     * Runs the stock cuboid compiler on every cube of the part with an identity pose and records what it emits: the floats it hands to
     * transformPosition (identity -> returned unchanged) and the UVs, in emission order. Face normals are the polygons' own normal objects
     * (the field of the polygon class that holds a Vector3fc), in the same order. Returns null if the shapes don't line up.
     */
    static Object build(Object part, Resolved r) throws Exception {
        List<?> cubes = (List<?>) r.cubes.get(part);
        Object identity = r.poseLast.invoke(r.poseStack.getConstructor().newInstance());
        Recorder rec = new Recorder(r.addVertex);
        Object proxy = recorder(r, rec);
        List<Object> normals = new ArrayList<>();
        List<Integer> vertexNormal = new ArrayList<>();
        Map<Object, Integer> normalIndex = new IdentityHashMap<>();
        for (Object cube : cubes) {
            r.cubeCompile.invoke(cube, identity, proxy, 0, 0, -1);
            Object[] polys = polygons(cube);
            if (polys == null) {
                note("refused part: cube " + cube.getClass().getName() + " has no polygon array with normals");
                return null;
            }
            for (Object poly : polys) {
                Object nrm = fieldOfType(poly, "org.joml.Vector3fc");
                Object verts = arrayField(poly);
                if (nrm == null || verts == null) {
                    note("refused part: polygon " + poly.getClass().getName() + " shape");
                    return null;
                }
                Integer ni = normalIndex.get(nrm);
                if (ni == null) {
                    ni = normals.size();
                    normals.add(nrm);
                    normalIndex.put(nrm, ni);
                }
                for (int k = Array.getLength(verts); k > 0; k--) {
                    vertexNormal.add(ni);
                }
            }
        }
        int nv = rec.calls.size();
        if (nv != vertexNormal.size()) {
            note("refused part: " + nv + " vertices emitted vs " + vertexNormal.size() + " in polygons");
            return null;
        }
        float[] uv = new float[nv * 2];
        int[] pi = new int[nv];
        int[] ni = new int[nv];
        List<float[]> unique = new ArrayList<>();
        for (int i = 0; i < nv; i++) {
            float[] c = rec.calls.get(i);
            // Same three float bit patterns -> same transformPosition result: share one transform.
            int idx = -1;
            for (int j = 0; j < unique.size(); j++) {
                float[] u = unique.get(j);
                if (Float.floatToRawIntBits(u[0]) == Float.floatToRawIntBits(c[0]) && Float.floatToRawIntBits(u[1]) == Float.floatToRawIntBits(c[1])
                        && Float.floatToRawIntBits(u[2]) == Float.floatToRawIntBits(c[2])) {
                    idx = j;
                    break;
                }
            }
            if (idx < 0) {
                idx = unique.size();
                unique.add(new float[]{c[0], c[1], c[2]});
            }
            pi[i] = idx;
            ni[i] = vertexNormal.get(i);
            uv[2 * i] = c[4];
            uv[2 * i + 1] = c[5];
        }
        float[] pos = new float[unique.size() * 3];
        for (int j = 0; j < unique.size(); j++) {
            System.arraycopy(unique.get(j), 0, pos, 3 * j, 3);
        }
        return new Object[]{pos, uv, pi, ni, normals.toArray()};
    }

    static Object[] polygons(Object cube) throws Exception {
        for (Class<?> k = cube.getClass(); k != null && k != Object.class; k = k.getSuperclass()) {
            for (Field f : k.getDeclaredFields()) {
                if (Modifier.isStatic(f.getModifiers()) || !f.getType().isArray() || f.getType().getComponentType().isPrimitive()) {
                    continue;
                }
                Class<?> comp = f.getType().getComponentType();
                boolean hasNormal = false;
                for (Field g : comp.getDeclaredFields()) {
                    if (!Modifier.isStatic(g.getModifiers()) && g.getType().getName().startsWith("org.joml.Vector3f")) {
                        hasNormal = true;
                    }
                }
                if (hasNormal) {
                    f.setAccessible(true);
                    return (Object[]) f.get(cube);
                }
            }
        }
        return null;
    }

    static Object fieldOfType(Object o, String prefix) throws Exception {
        Object found = null;
        for (Field f : o.getClass().getDeclaredFields()) {
            if (!Modifier.isStatic(f.getModifiers()) && f.getType().getName().startsWith("org.joml.Vector3f")) {
                if (found != null) {
                    return null;
                }
                f.setAccessible(true);
                found = f.get(o);
            }
        }
        return found;
    }

    static Object arrayField(Object o) throws Exception {
        Object found = null;
        for (Field f : o.getClass().getDeclaredFields()) {
            if (!Modifier.isStatic(f.getModifiers()) && f.getType().isArray() && !f.getType().getComponentType().isPrimitive()) {
                if (found != null) {
                    return null;
                }
                f.setAccessible(true);
                found = f.get(o);
            }
        }
        return found;
    }

    /**
     * The fast path against the stock compiler on the same part: identity pose and two random poses (rotation, translation, non-uniform and
     * negative scale, random light/overlay/colour), every addVertex argument compared bit for bit. Returns null when equal, else what differed.
     */
    static String selfCheck(Object part, Object g, Resolved r) throws Exception {
        selfChecks++;
        List<?> cubes = (List<?>) r.cubes.get(part);
        Random rnd = new Random(part.getClass().getName().hashCode() * 31L + cubes.size());
        for (int trial = 0; trial < 3; trial++) {
            Object pose = r.poseLast.invoke(r.poseStack.getConstructor().newInstance());
            if (trial > 0) {
                Object m4 = r.poseMatrix.invoke(pose);
                Object m3 = r.poseNormalMatrix == null ? null : r.poseNormalMatrix.invoke(pose);
                float ax = rnd.nextFloat() * 6.3f, ay = rnd.nextFloat() * 6.3f, az = rnd.nextFloat() * 6.3f;
                float sx = 0.3f + rnd.nextFloat() * 2, sy = trial == 2 ? -0.7f : 0.3f + rnd.nextFloat() * 2, sz = 0.3f + rnd.nextFloat() * 2;
                m4.getClass().getMethod("translate", float.class, float.class, float.class).invoke(m4, rnd.nextFloat() * 40 - 20, rnd.nextFloat() * 40 - 20, rnd.nextFloat() * 40 - 20);
                m4.getClass().getMethod("rotateXYZ", float.class, float.class, float.class).invoke(m4, ax, ay, az);
                m4.getClass().getMethod("scale", float.class, float.class, float.class).invoke(m4, sx, sy, sz);
                if (m3 != null) {
                    m3.getClass().getMethod("rotateXYZ", float.class, float.class, float.class).invoke(m3, ax, ay, az);
                    m3.getClass().getMethod("scale", float.class, float.class, float.class).invoke(m3, 1 / sx, 1 / sy, 1 / sz);
                }
            }
            int light = rnd.nextInt(), overlay = rnd.nextInt(), color = rnd.nextInt();
            Recorder a = new Recorder(r.addVertex), b = new Recorder(r.addVertex);
            Object pa = recorder(r, a), pb = recorder(r, b);
            for (Object cube : cubes) {
                r.cubeCompile.invoke(cube, pose, pa, light, overlay, color);
            }
            Object ok = r.fast.invoke(null, part, pose, pb, light, overlay, color);
            if (!Boolean.TRUE.equals(ok)) {
                return "fast path declined during self-check";
            }
            if (a.calls.size() != b.calls.size()) {
                return "vertex count " + b.calls.size() + " vs stock " + a.calls.size();
            }
            for (int i = 0; i < a.calls.size(); i++) {
                float[] x = a.calls.get(i), y = b.calls.get(i);
                for (int k = 0; k < 11; k++) {
                    if (Float.floatToRawIntBits(x[k]) != Float.floatToRawIntBits(y[k])) {
                        return "trial " + trial + " vertex " + i + " arg " + k + ": " + y[k] + " vs stock " + x[k];
                    }
                }
            }
        }
        return null;
    }
}
