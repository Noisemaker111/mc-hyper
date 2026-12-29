// Flattens a game's density graph into the tables terrain.blood runs, and proves every node against the game's own compute() before use. Anything not known by class stays stock.
package mchyper.bridge;

import java.lang.reflect.*;
import java.util.*;
import mchyper.bridge.TerrainNative.Mem;

final class TerrainGraph {
    /** A graph this cannot run, with the reason the game keeps its own code. */
    static final class Unsupported extends RuntimeException {
        Unsupported(String why) { super(why, null, false, false); }
    }

    static final int CONST = 1, ADD = 2, MUL = 3, MIN = 4, MAX = 5, ADDK = 6, MULK = 7, ABS = 8, SQUARE = 9, CUBE = 10, HALF_NEG = 11, QUARTER_NEG = 12, SQUEEZE = 13,
        CLAMP = 14, YGRAD = 15, NOISE = 16, WEIRD = 17, BLENDED = 18, CHOICE = 19, GATHER = 20, FLAT = 21, SHIFTED = 22, SPLINE = 23, SHIFT = 24, INTERP = 25, COLUMN = 26;

    static final class Node {
        int op, e0, e1, id;
        Node[] in = {};
        double[] k = {};
        Object spline;             // [coordinate index, float[] locations, float[] derivatives, Object[] values (Float or nested Object[])]
        boolean y;                 // may depend on y
        Object stock;              // a game object this node equals
        boolean eager;             // made of cheap things only: a range choice computes both sides at every point
        String once;               // non-null: holds a cache whose stock value depends on call order outside a cell corner
    }

    /** Field access by the game's Mojang names. */
    static Object get(Object o, String name) {
        for (Class<?> c = o.getClass(); c != null; c = c.getSuperclass()) {
            try {
                Field f = c.getDeclaredField(name);
                f.setAccessible(true);
                return f.get(o);
            } catch (NoSuchFieldException e) {
                continue;
            } catch (Exception e) {
                throw new Unsupported("cannot read " + c.getName() + "." + name + ": " + e);
            }
        }
        throw new Unsupported("no field " + name + " in " + o.getClass().getName());
    }

    static double num(Object o, String name) { return ((Number) get(o, name)).doubleValue(); }

    static Method method(Class<?> c, String name, int args) {
        for (Class<?> k = c; k != null; k = k.getSuperclass())
            for (Method m : k.getDeclaredMethods())
                if (m.getName().equals(name) && m.getParameterTypes().length == args && !m.isBridge()) { m.setAccessible(true); return m; }
        for (Class<?> i : c.getInterfaces()) { Method m = method(i, name, args); if (m != null) return m; }
        return null;
    }

    static Object call(Object o, String name) {
        Method m = method(o.getClass(), name, 0);
        if (m == null) throw new Unsupported("no method " + name + " in " + o.getClass().getName());
        try { return m.invoke(o); } catch (Exception e) { throw new Unsupported(name + " failed: " + e); }
    }

    // ------------------------------------------------------------------ reading

    private final Map<Object, Node> seen = new IdentityHashMap<Object, Node>();
    private final Map<String, Node> same = new HashMap<String, Node>();
    final List<Node> nodes = new ArrayList<Node>();
    private final Map<Object, Integer> noiseIds = new IdentityHashMap<Object, Integer>();
    private final Ints noise = new Ints();
    private final Doubles tab = new Doubles(), consts = new Doubles();
    private final java.io.ByteArrayOutputStream perm = new java.io.ByteArrayOutputStream();
    private int octaves;

    static final class Ints { int[] a = new int[64]; int n; void add(int v) { if (n == a.length) a = Arrays.copyOf(a, n * 2); a[n++] = v; } int[] out() { return Arrays.copyOf(a, n); } }
    static final class Doubles { double[] a = new double[64]; int n; void add(double v) { if (n == a.length) a = Arrays.copyOf(a, n * 2); a[n++] = v; } double[] out() { return Arrays.copyOf(a, n); } }

    private Node node(int op, Object stock, Node[] in, double[] k, int e0, int e1, boolean y) {
        StringBuilder key = new StringBuilder().append(op).append(':').append(e0).append(':').append(e1);
        for (Node n : in) key.append(',').append(n.id);
        for (double d : k) key.append(';').append(Double.doubleToRawLongBits(d));
        Node n = same.get(key.toString());
        if (n != null) return n;
        n = new Node();
        n.op = op; n.in = in; n.k = k; n.e0 = e0; n.e1 = e1; n.y = y; n.stock = stock; n.id = nodes.size();
        for (Node c : in) { n.y |= c.y && op != FLAT; if (op != FLAT && op != INTERP && c.once != null) n.once = c.once; }
        nodes.add(n);
        same.put(key.toString(), n);
        return n;
    }

    private static final Node[] NONE = {};
    private static final double[] NO = {};

    Node read(Object f) {
        Node n = seen.get(f);
        if (n == null) seen.put(f, n = make(f));
        return n;
    }

    private Node make(Object f) {
        String c = f.getClass().getName();
        c = c.substring(c.lastIndexOf('.') + 1);
        if (c.startsWith("DensityFunctions$")) c = c.substring(17);
        if (c.equals("HolderHolder")) return read(call(get(f, "function"), "value"));
        if (c.equals("BlendDensity")) return read(get(f, "input"));      // only chunks that blend nothing get here
        if (c.equals("BlendAlpha")) return node(CONST, f, NONE, new double[]{1.0}, 0, 0, false);
        if (c.equals("BlendOffset")) return node(CONST, f, NONE, new double[]{0.0}, 0, 0, false);
        if (c.equals("NoiseChunk$FlatCache")) return node(FLAT, f, new Node[]{read(call(f, "wrapped"))}, NO, 0, 0, false);
        if (c.equals("NoiseChunk$Cache2D")) {
            Node in = read(call(f, "wrapped"));
            if (in.y) throw new Unsupported("a 2D cache holds a value that depends on height");
            return in;
        }
        if (c.equals("NoiseChunk$CacheOnce") || c.equals("NoiseChunk$CacheAllInCell")) {
            Node n = node(MULK, f, new Node[]{read(call(f, "wrapped"))}, new double[]{1.0}, 1, 0, false);
            n.once = c;
            return n;
        }
        if (c.equals("NoiseChunk$BlendAlpha") || c.equals("NoiseChunk$BlendOffset") || c.equals("NoiseChunk$BlendDensity")) {
            Object nc = get(f, "this$0"), blender = get(nc, "blender");
            if (blender != Terrain.emptyBlender(blender.getClass())) throw new Unsupported("blends into older terrain");
            if (c.equals("NoiseChunk$BlendAlpha")) return node(CONST, f, NONE, new double[]{1.0}, 0, 0, false);
            if (c.equals("NoiseChunk$BlendOffset")) return node(CONST, f, NONE, new double[]{0.0}, 0, 0, false);
            return read(get(f, "input"));
        }
        if (c.equals("Constant")) return node(CONST, f, NONE, new double[]{num(f, "value")}, 0, 0, false);
        if (c.equals("Marker")) {
            String t = ((Enum<?>) get(f, "type")).name();
            Node in = read(get(f, "wrapped"));
            if (t.equals("FlatCache")) return node(FLAT, f, new Node[]{in}, NO, 0, 0, false);
            if (t.equals("Interpolated")) return node(INTERP, f, new Node[]{in}, NO, 0, 0, true);
            if (t.equals("Cache2D")) { if (in.y) throw new Unsupported("a 2D cache holds a value that depends on height"); return in; }
            if (t.equals("CacheOnce") || t.equals("CacheAllInCell")) {
                // same value inside a corner column; above the interpolators stock's answer depends on call order
                Node n = node(MULK, f, new Node[]{in}, new double[]{1.0}, 1, 0, false);
                n.once = t;
                return n;
            }
            throw new Unsupported("unknown cache " + t);
        }
        if (c.equals("Noise")) return node(NOISE, f, NONE, new double[]{num(f, "xzScale"), num(f, "yScale")}, holder(get(f, "noise")), 0, num(f, "yScale") != 0.0);
        if (c.equals("ShiftedNoise")) return node(SHIFTED, f, new Node[]{read(get(f, "shiftX")), read(get(f, "shiftY")), read(get(f, "shiftZ"))},
            new double[]{num(f, "xzScale"), num(f, "yScale")}, holder(get(f, "noise")), 0, num(f, "yScale") != 0.0);
        if (c.equals("ShiftA") || c.equals("ShiftB") || c.equals("Shift"))
            return node(SHIFT, f, NONE, NO, holder(get(f, "offsetNoise")), c.equals("ShiftA") ? 1 : c.equals("ShiftB") ? 2 : 0, c.equals("Shift"));
        if (c.equals("WeirdScaledSampler")) {
            String t = ((Enum<?>) get(f, "rarityValueMapper")).name();
            if (!t.equals("TYPE1") && !t.equals("TYPE2")) throw new Unsupported("unknown rarity mapper " + t);
            return node(WEIRD, f, new Node[]{read(get(f, "input"))}, NO, holder(get(f, "noise")), t.equals("TYPE1") ? 1 : 2, true);
        }
        if (c.equals("RangeChoice")) return node(CHOICE, f, new Node[]{read(get(f, "input")), read(get(f, "whenInRange")), read(get(f, "whenOutOfRange"))},
            new double[]{num(f, "minInclusive"), num(f, "maxExclusive")}, 0, 0, false);
        if (c.equals("Clamp")) return node(CLAMP, f, new Node[]{read(get(f, "input"))}, new double[]{num(f, "minValue"), num(f, "maxValue")}, 0, 0, false);
        if (c.equals("YClampedGradient")) return node(YGRAD, f, NONE, new double[]{num(f, "fromY"), num(f, "toY"), num(f, "fromValue"), num(f, "toValue")}, 0, 0, true);
        if (c.equals("Mapped")) {
            String t = ((Enum<?>) get(f, "type")).name();
            List<String> ops = Arrays.asList("ABS", "SQUARE", "CUBE", "HALF_NEGATIVE", "QUARTER_NEGATIVE", "SQUEEZE");
            if (!ops.contains(t)) throw new Unsupported("unknown mapping " + t);
            return node(ABS + ops.indexOf(t), f, new Node[]{read(get(f, "input"))}, NO, 0, 0, false);
        }
        if (c.equals("MulOrAdd")) {
            String t = ((Enum<?>) get(f, "specificType")).name();
            if (!t.equals("MUL") && !t.equals("ADD")) throw new Unsupported("unknown MulOrAdd " + t);
            return node(t.equals("MUL") ? MULK : ADDK, f, new Node[]{read(get(f, "input"))}, new double[]{num(f, "argument")}, 0, 0, false);
        }
        if (c.equals("Ap2")) {
            List<String> ops = Arrays.asList("ADD", "MUL", "MIN", "MAX");
            String t = ((Enum<?>) get(f, "type")).name();
            if (!ops.contains(t)) throw new Unsupported("unknown two-argument function " + t);
            Node a = read(get(f, "argument1")), b = read(get(f, "argument2"));
            // a constant that a pack keeps as a function of its own: the same bits as the game's shorter form, and seen through by all that follows
            if (t.equals("ADD") && (a.op == CONST || b.op == CONST)) return a.op == CONST ? node(ADDK, f, new Node[]{b}, a.k, 0, 0, false) : node(ADDK, f, new Node[]{a}, b.k, 0, 0, false);
            if (t.equals("MUL") && a.op == CONST && a.k[0] != 0) return node(MULK, f, new Node[]{b}, a.k, 0, 0, false);      // not with the constant second: there 0 times it is always +0
            return node(ADD + ops.indexOf(t), f, new Node[]{a, b}, NO, 0, 0, false);
        }
        if (c.equals("Spline")) {
            List<Node> coords = new ArrayList<Node>();
            Object s = spline(get(f, "spline"), coords);
            if (s instanceof Float) return node(CONST, f, NONE, new double[]{(Float) s}, 0, 0, false);
            Node n = node(SPLINE, f, coords.toArray(NONE), NO, nodes.size(), 0, false);    // never merged: e0 is unique
            n.spline = s;
            return n;
        }
        if (c.equals("BlendedNoise")) {
            Integer at = noiseIds.get(f);
            if (at == null) {
                noiseIds.put(f, at = noise.n);
                int[][] rows = {perlin(get(f, "mainNoise"), 1), perlin(get(f, "minLimitNoise"), 1), perlin(get(f, "maxLimitNoise"), 1)};
                int[] want = {8, 16, 16};
                for (int p = 0; p < 3; p++) {
                    if (rows[p].length < want[p]) throw new Unsupported("old blended noise has " + rows[p].length + " octaves");
                    for (int i = 0; i < want[p]; i++) noise.add(rows[p][rows[p].length - 1 - i]);
                }
            }
            return node(BLENDED, f, NONE, new double[]{num(f, "xzMultiplier"), num(f, "yMultiplier"), num(f, "xzFactor"), num(f, "yFactor"), num(f, "smearScaleMultiplier")}, at, 0, true);
        }
        throw new Unsupported("unknown density function " + f.getClass().getName());
    }

    /** Octave rows of a PerlinNoise, one per level, -1 where the level is absent. */
    private int[] perlin(Object p, int all) {
        Object[] levels = (Object[]) get(p, "noiseLevels");
        List<?> amps = (List<?>) get(p, "amplitudes");
        double in = num(p, "lowestFreqInputFactor"), vf = num(p, "lowestFreqValueFactor");
        int[] rows = new int[levels.length];
        for (int i = 0; i < levels.length; i++) {
            rows[i] = -1;
            if (levels[i] != null) {
                rows[i] = octaves++;
                tab.add(in); tab.add(((Number) amps.get(i)).doubleValue()); tab.add(vf);
                tab.add(num(levels[i], "xo")); tab.add(num(levels[i], "yo")); tab.add(num(levels[i], "zo"));
                byte[] b = (byte[]) get(levels[i], "p");
                if (b.length != 256) throw new Unsupported("permutation of " + b.length);
                perm.write(b, 0, 256);
            }
            in *= 2.0;
            vf /= 2.0;
        }
        return rows;
    }

    private int holder(Object h) {
        Object nn = get(h, "noise");
        if (nn == null) throw new Unsupported("a noise without a sampler");
        Integer at = noiseIds.get(nn);
        if (at != null) return at;
        int a = octaves;
        perlin(get(nn, "first"), 0);
        int b = octaves;
        perlin(get(nn, "second"), 0);
        noiseIds.put(nn, at = noise.n);
        noise.add(a); noise.add(b - a); noise.add(b); noise.add(octaves - b); noise.add(consts.n);
        consts.add(num(nn, "valueFactor"));
        return at;
    }

    private Object spline(Object s, List<Node> coords) {
        String c = s.getClass().getName();
        if (c.endsWith("$Constant")) return (Float) get(s, "value");
        if (!c.endsWith("$Multipoint")) throw new Unsupported("unknown spline " + c);
        Object co = get(s, "coordinate");
        if (!co.getClass().getName().endsWith("$Coordinate")) throw new Unsupported("unknown spline coordinate " + co.getClass().getName());
        Node n = read(call(get(co, "function"), "value"));
        int at = coords.indexOf(n);
        if (at < 0) { at = coords.size(); coords.add(n); }
        List<?> vals = (List<?>) get(s, "values");
        Object[] v = new Object[vals.size()];
        for (int i = 0; i < v.length; i++) v[i] = spline(vals.get(i), coords);
        return new Object[]{at, get(s, "locations"), get(s, "derivatives"), v};
    }

    // ------------------------------------------------------------------ writing

    /** Code for one set of points. Nodes compute where first needed; a range choice's branch gets its own scope, run on the points that take it. */
    private final class Scope {
        final Scope up;
        final int id;
        final Ints code = new Ints();
        final Map<Node, Integer> regs = new IdentityHashMap<Node, Integer>();
        int count = 3;                  // x, y, z
        int visit;                      // 1: interpolate as the block loop does (y, x, z), 0: as a cached cell (x, y, z); they round differently

        Scope(Scope up) { this.up = up; id = scopes.size(); scopes.add(this); }

        /** Register as (scope, index); turned into an offset once every scope's size is known. */
        int reg(int i) { return (id << 16) | i; }

        int op(int op, int a, int b, int c, int k, int e0, int e1) {
            int d = reg(count++);
            for (int v : new int[]{op, d, a, b, c, k, e0, e1}) code.add(v);
            return d;
        }

        Scope root() { Scope s = this; while (s.up != null) s = s.up; return s; }

        boolean has(Node n) { return regs.containsKey(n); }

        /** Whether computing `n` here samples noise that is not computed yet. */
        boolean costly(Node n) {
            for (Scope s = this; s != null; s = s.up) if (s.has(n)) return false;
            if (n.op == FLAT || n.op == INTERP) return false;
            if (n.op == NOISE || n.op == WEIRD || n.op == BLENDED || n.op == SHIFTED || n.op == SHIFT) return true;
            for (Node c : n.in) if (costly(c)) return true;
            return false;
        }

        int emit(Node n) {
            Integer r = regs.get(n);
            if (r != null) return r;
            boolean above = n.op == INTERP && !flatten && up != null;    // an interpolator fills a whole cell, so it runs on the whole cell
            for (Scope s = up; s != null; s = s.up) above |= s.has(n);
            if (above) {
                r = op(GATHER, up.emit(n), 0, 0, 0, 0, 0);
                regs.put(n, r);
                return r;
            }
            if (n == blended && !flatten && root() == lazyIn) {
                regs.put(n, r = emit(lazy));
                return r;
            }
            if (columns != null && !n.y && n.op != CONST) {              // the same at every height of a column
                r = op(COLUMN, 0, 0, 0, 0, slot(columns, n), COLUMNS);
                regs.put(n, r);
                return r;
            }
            if (columns != null && n.op == FLAT) throw new Unsupported("a flat cache holds a value that depends on height");
            // The game skips the second side when the first settles it: a zero factor, or a minimum or maximum already past the other's bound.
            if (!flatten && (n.op == MUL || n.op == MIN || n.op == MAX) && costly(n.in[1]) && !costly(n.in[0])) {
                int a = emit(n.in[0]), k = consts.n, stop;
                if (n.op == MUL) {
                    stop = emit(node(CONST, null, NONE, new double[]{0.0}, 0, 0, false));
                    consts.add(0.0); consts.add(Double.MIN_VALUE);
                } else {
                    stop = a;
                    double bound = ((Number) call(n.in[1].stock, n.op == MIN ? "minValue" : "maxValue")).doubleValue();
                    consts.add(n.op == MIN ? bound : Double.NEGATIVE_INFINITY);
                    consts.add(n.op == MIN ? Double.POSITIVE_INFINITY : Math.nextUp(bound));
                }
                Scope s = new Scope(this);
                int b = s.emit(n.in[1]), v = s.op(n.op, s.emit(n.in[0]), b, 0, 0, 0, 0), side = -1 - s.id;
                r = n.op == MUL ? op(CHOICE, a, stop, side, k, 0, v) : op(CHOICE, a, side, stop, k, v, 0);
                regs.put(n, r);
                return r;
            }
            int k = consts.n;
            for (double d : n.k) consts.add(d);
            if (n.op == CHOICE && !flatten && !n.eager) {
                int a = emit(n.in[0]);
                int[] side = new int[2], out = new int[2];
                for (int i = 0; i < 2; i++) {
                    Node b = n.in[1 + i];
                    if (has(b) || b.op == CONST) side[i] = emit(b);
                    else {
                        Scope s = new Scope(this);
                        out[i] = s.emit(b);
                        side[i] = -1 - s.id;
                    }
                }
                r = op(CHOICE, a, side[0], side[1], k, out[0], out[1]);
            } else if (n.op == FLAT || n.op == INTERP) {
                r = flatten ? emit(n.in[0]) : op(n.op, 0, 0, 0, 0, n.op == FLAT ? slot(flats, n) : slot(interps, n), root().visit);
            } else {
                int[] in = new int[n.in.length];
                for (int i = 0; i < in.length; i++) in[i] = emit(n.in[i]);
                if (n.op == SPLINE) r = op(SPLINE, 0, 0, 0, 0, splineTable((Object[]) n.spline, in), 0);
                else r = op(n.op, in.length > 0 ? in[0] : 0, in.length > 1 ? in[1] : 0, in.length > 2 ? in[2] : 0, k, n.e0, n.e1);
            }
            regs.put(n, r);
            return r;
        }
    }

    // ------------------------------------------------------------------ what need not be computed

    /** Nothing an octave of the old blended noise gives is larger: 1.5353 is the most its eight corners can add up to with any gradients, found on a grid. */
    private static final double OCTAVE = 1.6;
    private static final double INF = Double.POSITIVE_INFINITY;
    private final Map<Node, Node> ups = new IdentityHashMap<Node, Node>(), downs = new IdentityHashMap<Node, Node>(), asks = new IdentityHashMap<Node, Node>();
    /** The one old blended noise of the corners, what stands in for it there, and that scope: it is by far the dearest, and counts only near the ground. */
    private Node blended, lazy;
    private Scope lazyIn;

    /** A node of a bound: worked out where it is a constant, left out where it changes nothing. */
    private Node cheap(int op, double[] k, Node... in) {
        Node a = in.length > 0 ? in[0] : null, b = in.length > 1 ? in[1] : null;
        double x = a != null && a.op == CONST ? a.k[0] : Double.NaN, y = b != null && b.op == CONST ? b.k[0] : Double.NaN;
        if (op == CHOICE && b == in[2]) return b;
        if (op == CHOICE && x == x) return x >= k[0] && x < k[1] ? b : in[2];
        if ((op == MIN || op == MAX) && a == b) return a;
        if (x == x && y == y) return constant(op == ADD ? x + y : op == MUL ? x * y : op == MIN ? Math.min(x, y) : Math.max(x, y));
        if (op == ADD && (x == x || y == y)) return cheap(ADDK, new double[]{x == x ? x : y}, x == x ? b : a);
        if (op == ADDK && a.op == ADDK) return cheap(ADDK, new double[]{k[0] + a.k[0]}, a.in[0]);
        if (op == MULK && a.op == MULK) return cheap(MULK, new double[]{k[0] * a.k[0]}, a.in[0]);
        if (op == MULK && k[0] == 1) return a;
        if (x == x && op == ADDK) return constant(x + k[0]);
        if (x == x && op == MULK) return constant(x * k[0]);
        if (x == x && op == CLAMP) return constant(Math.max(k[0], Math.min(k[1], x)));
        if (x == x && (op == ABS || op == SQUARE)) return constant(op == ABS ? Math.abs(x) : x * x);
        int had = nodes.size();
        Node n = node(op, null, in, k, 0, 0, false);
        if (nodes.size() > had) n.eager = true;
        return n;
    }

    private Node constant(double v) { return cheap(CONST, new double[]{v}); }

    private static boolean sampled(Node n) {
        if (n.op == FLAT) return false;
        if (n.op == NOISE || n.op == WEIRD || n.op == BLENDED || n.op == SHIFTED || n.op == SHIFT) return true;
        for (Node c : n.in) if (sampled(c)) return true;
        return false;
    }

    private static boolean holds(Node n, Node what) {
        if (n == what) return true;
        if (n.op != FLAT) for (Node c : n.in) if (holds(c, what)) return true;
        return false;
    }

    /** Room for what rounding can do to a bound next to {@code v}. */
    private static double slack(double v) { return 1e-6 * Math.max(1, Math.abs(v)); }

    /** `then` where t is surely in [lo, hi), `other` where it surely is not, `unsure` elsewhere. */
    private Node sure(Node t, double lo, double hi, Node then, Node other, Node unsure) {
        Node low = edge(t, false), high = edge(t, true);
        if (t.stock != null) {
            // the game's own word for how far this can go
            if (((Number) call(t.stock, "minValue")).doubleValue() > lo + slack(lo)) lo = -INF;
            if (((Number) call(t.stock, "maxValue")).doubleValue() < hi - slack(hi)) hi = INF;
        }
        if (low == high) return cheap(CHOICE, new double[]{lo, hi}, t, then, other);
        Node in = hi == INF ? then : cheap(CHOICE, new double[]{-INF, hi - slack(hi)}, high, then, unsure);
        if (lo != -INF) in = cheap(CHOICE, new double[]{-INF, lo - slack(lo)}, high, other, cheap(CHOICE, new double[]{lo + slack(lo), INF}, low, in, unsure));
        return hi == INF ? in : cheap(CHOICE, new double[]{hi + slack(hi), INF}, low, other, in);
    }

    /** A cheap node that is nowhere below (up) or above (down) `n`, but for rounding: every noise is as large as it can get. */
    private Node edge(Node n, boolean up) {
        if (!sampled(n)) return n;
        Map<Node, Node> known = up ? ups : downs;
        Node r = known.get(n);
        if (r != null) return r;
        switch (n.op) {
            case NOISE: case WEIRD: case SHIFTED: r = constant(((Number) call(n.stock, up ? "maxValue" : "minValue")).doubleValue()); break;
            case BLENDED: {
                double most = 0;
                for (int p = 0; p < 2; p++) {
                    double sum = 0;
                    for (int i = 0; i < 16; i++) if (noise.a[n.e0 + 8 + p * 16 + i] >= 0) sum += Math.pow(2, i);
                    most = Math.max(most, sum * OCTAVE / 512 / 128);
                }
                double smear = n.k[1] * n.k[4];
                if (!(smear >= 0 && smear < 50000)) throw new Unsupported("a smear of " + smear);
                r = constant(up ? most : -most);
                break;
            }
            case ADD: case MIN: case MAX: r = cheap(n.op, NO, edge(n.in[0], up), edge(n.in[1], up)); break;
            case ADDK: case CUBE: case HALF_NEG: case QUARTER_NEG: case SQUEEZE: case CLAMP: r = cheap(n.op, n.k, edge(n.in[0], up)); break;
            case MULK: r = cheap(MULK, n.k, edge(n.in[0], up == n.k[0] >= 0)); break;
            case ABS: {
                Node far = cheap(MULK, new double[]{-1}, edge(n.in[0], !up));
                r = cheap(MAX, NO, edge(n.in[0], up), far);
                if (!up) r = cheap(MAX, NO, r, constant(0));
                break;
            }
            case SQUARE: r = cheap(SQUARE, NO, edge(cheap(ABS, NO, n.in[0]), up)); break;
            case MUL: {
                for (int i = 0; i < 4; i++) {
                    Node p = cheap(MUL, NO, edge(n.in[0], (i & 1) == 0), edge(n.in[1], (i & 2) == 0));
                    r = r == null ? p : cheap(up ? MAX : MIN, NO, r, p);
                }
                break;
            }
            case CHOICE: {
                Node in = edge(n.in[1], up), out = edge(n.in[2], up);
                r = sure(n.in[0], n.k[0], n.k[1], in, out, cheap(up ? MAX : MIN, NO, in, out));
                break;
            }
            default: throw new Unsupported("no bounds for op " + n.op);
        }
        known.put(n, r);
        return r;
    }

    /** The larger of two that are 0 or 1. */
    private Node either(Node a, Node b) {
        if (a.op == CONST) return a.k[0] == 1 ? a : b;
        if (b.op == CONST) return b.k[0] == 1 ? b : a;
        return cheap(MAX, NO, a, b);
    }

    /** A cheap node that is 1 wherever the value of `n` can depend on `what`, 0 where it surely does not. */
    private Node asks(Node n, Node what) {
        if (n == what) return constant(1);
        if (!holds(n, what)) return constant(0);
        Node r = asks.get(n);
        if (r != null) return r;
        Node a = n.in.length > 0 ? asks(n.in[0], what) : null, b = n.in.length > 1 ? asks(n.in[1], what) : null;
        switch (n.op) {
            case ADDK: case MULK: case ABS: case SQUARE: case CUBE: case HALF_NEG: case QUARTER_NEG: case SQUEEZE: r = a; break;
            case CLAMP: r = cheap(CHOICE, new double[]{n.k[1] + slack(n.k[1]), INF}, edge(n.in[0], false), constant(0),
                cheap(CHOICE, new double[]{-INF, n.k[0] - slack(n.k[0])}, edge(n.in[0], true), constant(0), a)); break;
            case ADD: case MUL: r = either(a, b); break;
            case MIN: case MAX: {
                boolean least = n.op == MIN;
                // how far one side surely is on the losing side of the other
                Node first = cheap(ADD, NO, edge(n.in[0], least), cheap(MULK, new double[]{-1}, edge(n.in[1], !least))), second = cheap(ADD, NO, edge(n.in[1], least), cheap(MULK, new double[]{-1}, edge(n.in[0], !least)));
                double[] wins = least ? new double[]{-INF, -1e-4} : new double[]{1e-4, INF};
                r = cheap(CHOICE, wins, first, a, cheap(CHOICE, wins, second, b, either(a, b)));
                break;
            }
            case CHOICE: {
                Node c = asks(n.in[2], what);
                r = sure(n.in[0], n.k[0], n.k[1], b, c, holds(n.in[0], what) ? constant(1) : either(b, c));
                break;
            }
            default: r = constant(1);
        }
        asks.put(n, r);
        return r;
    }

    /** Lets the corners do without the old blended noise wherever no corner value can depend on it. */
    private void spare(Scope corner) {
        blended = null;
        lazyIn = null;
        for (Node n : nodes) if (n.op == BLENDED) { if (blended != null) { blended = null; return; } blended = n; }
        if (blended == null) return;
        try {
            Node all = constant(0);
            for (Node i : interps) all = either(all, asks(i.in[0], blended));
            Node twin = node(BLENDED, null, NONE, blended.k, blended.e0, 1, true);
            lazy = node(CHOICE, null, new Node[]{all, twin, constant(0)}, new double[]{0.5, INF}, 0, 0, false);
            lazyIn = corner;
        } catch (Unsupported e) { mchyper.agent.Log.info("terrain computes the old noise at every corner: " + e.getMessage()); }
    }

    private final List<Scope> scopes = new ArrayList<Scope>();
    private boolean flatten;
    /** Columns per surface call, and while the rough density is written the nodes that are read per column. */
    static final int COLUMNS = 512;
    private List<Node> columns;
    final List<Node> flats = new ArrayList<Node>(), interps = new ArrayList<Node>();
    private final Ints sp = new Ints();
    private float[] sf = new float[256];
    private int sfn;
    private final Set<Integer> spRegs = new HashSet<Integer>();

    private static int slot(List<Node> l, Node n) { int i = l.indexOf(n); if (i < 0) { i = l.size(); l.add(n); } return i; }

    private int splineTable(Object[] s, int[] regs) {
        float[] loc = (float[]) s[1], der = (float[]) s[2];
        Object[] v = (Object[]) s[3];
        int at = sp.n, n = loc.length, f = sfn;
        while (sf.length < sfn + 3 * n) sf = Arrays.copyOf(sf, sf.length * 2);
        sfn += 3 * n;
        spRegs.add(at);
        sp.add(regs[(Integer) s[0]]); sp.add(n); sp.add(f);
        for (int i = 0; i < n; i++) sp.add(-1);
        for (int i = 0; i < n; i++) {
            sf[f + i] = loc[i];
            sf[f + n + i] = der[i];
            if (v[i] instanceof Float) sf[f + 2 * n + i] = (Float) v[i];
            else { int nested = splineTable((Object[]) v[i], regs); sp.a[at + 3 + i] = nested; }   // the call may move sp.a
        }
        return at;
    }

    /** The finished tables. Registers are offsets into one block of doubles. */
    static final class Program {
        Mem code, k, regions, noise, tab, perm, sp, sf, outs;
        int cap, doubles, ints, flatCount, cornerCount, instructions, nodeCount;
        int[] top;                          // region of each top scope
        int[] result;                       // register of each top scope's value (or of each probed node)
        boolean blockCoords;
        Mem surface, surfaceOuts;           // surface_levels' r and outs; null: the game computes its surface heights itself
        int surfaceValues;
        Mem sign, sure;                     // see fill_density
        int toggle;                         // the interpolator that is the vein toggle, or -1
    }

    private Program finish(int cap, int[] top, int[] result, int[] outs) {
        int[] base = new int[scopes.size()], work = new int[scopes.size()], start = new int[scopes.size()];
        Program p = new Program();
        p.cap = cap;
        Ints code = new Ints();
        int[] regions = new int[scopes.size() * 4];
        for (Scope s : scopes) {
            base[s.id] = p.doubles; p.doubles += s.count * cap;
            work[s.id] = p.ints; p.ints += 2 * cap + 8;
            start[s.id] = code.n / 8;
            for (int i = 0; i < s.code.n; i++) code.add(s.code.a[i]);
            regions[s.id * 4] = start[s.id]; regions[s.id * 4 + 1] = code.n / 8; regions[s.id * 4 + 2] = base[s.id]; regions[s.id * 4 + 3] = work[s.id];
        }
        // a region that looks at no coordinates says so, and is not given any; a branch comes after the scope it is in
        boolean[] placed = new boolean[scopes.size()];
        for (int i = scopes.size() - 1; i >= 0; i--) {
            Scope s = scopes.get(i);
            for (int k = 0; k < s.code.n; k += 8) {
                int op = s.code.a[k];
                placed[i] |= op == YGRAD || op >= NOISE && op <= BLENDED || op == FLAT || op == SHIFTED || op == SHIFT;
            }
            if (placed[i] && s.up != null) placed[s.up.id] = true;
            if (!placed[i]) regions[i * 4 + 1] |= 1 << 30;
        }
        for (int i = 0; i < code.n; i += 8) {
            int op = code.a[i];
            code.a[i + 1] = at(code.a[i + 1], base, cap);
            if (op == CHOICE) {
                code.a[i + 2] = at(code.a[i + 2], base, cap);
                for (int b = 0; b < 2; b++) {
                    if (code.a[i + 3 + b] >= 0) code.a[i + 3 + b] = at(code.a[i + 3 + b], base, cap);
                    else code.a[i + 6 + b] = at(code.a[i + 6 + b], base, cap);
                }
            } else {
                int in = op == GATHER || op >= ADDK && op <= CLAMP || op == WEIRD ? 1 : op >= ADD && op <= MAX ? 2 : op == SHIFTED ? 3 : 0;
                for (int b = 0; b < in; b++) code.a[i + 2 + b] = at(code.a[i + 2 + b], base, cap);
            }
        }
        for (int at : spRegs) sp.a[at] = at(sp.a[at], base, cap);
        for (int i = 0; i < result.length; i++) result[i] = result[i] < 0 ? -1 : at(result[i], base, cap);
        for (int i = 2; i < outs.length; i++) outs[i] = at(outs[i], base, cap);
        p.code = Mem.of(code.out()); p.k = Mem.of(consts.out()); p.regions = Mem.of(regions); p.noise = Mem.of(noise.out()); p.tab = Mem.of(tab.out());
        p.perm = Mem.of(perm.toByteArray()); p.sp = Mem.of(sp.out()); p.sf = Mem.of(Arrays.copyOf(sf, Math.max(1, sfn))); p.outs = Mem.of(outs);
        p.top = top; p.result = result; p.instructions = code.n / 8; p.nodeCount = nodes.size();
        return p;
    }

    private static int at(int reg, int[] base, int cap) { return base[reg >> 16] + (reg & 0xffff) * cap; }

    /** Every node at the same points, no caches or laziness: what {@link #prove} compares. */
    Program flat(int cap) {
        flatten = true;
        Scope s = new Scope(null);
        int[] r = new int[nodes.size()];
        for (int i = 0; i < r.length; i++) r[i] = s.emit(nodes.get(i));
        Program p = finish(cap, new int[]{0}, r, new int[0]);
        reset();
        flatten = false;
        return p;
    }

    private void reset() { scopes.clear(); sp.n = 0; sfn = 0; spRegs.clear(); }

    /**
     * Regions: 0 flat caches, 1 cell corners, 2 the block density, then one per entry of {@code extra} (null: absent).
     * An extra's value is also its region's first register, for single-block use.
     */
    Program compile(Node density, Node[] extra, int cap, Node rough, int top0, int step, int steps) {
        reset();
        Scope flat = new Scope(null), corner = new Scope(null);
        List<Scope> tops = new ArrayList<Scope>();
        int[] top = new int[1 + extra.length], result = new int[1 + extra.length];
        for (int i = 0; i <= extra.length; i++) {
            Node n = i == 0 ? density : extra[i - 1];
            if (n == null) { top[i] = -1; result[i] = -1; continue; }
            if (n.once != null) throw new Unsupported(n.once + " above the interpolators: stock's value depends on call order");
            Scope s = new Scope(null);
            top[i] = s.id;
            s.visit = i == 0 ? 0 : 1;
            s.count++;                       // first register: the value again
            result[i] = s.emit(n);
            int k = consts.n;
            consts.add(1.0);
            for (int v : new int[]{MULK, s.reg(3), result[i], 0, 0, k, 0, 0}) s.code.add(v);
        }
        List<Integer> outs = new ArrayList<Integer>();
        List<Integer> cornerRegs = new ArrayList<Integer>();
        int[] sign = {-1, -1, -1, -1, -1, -1};
        double[] sure = {0, 0};
        if (!follow(density, sign, sure)) sign[0] = sign[1] = -1;
        Scope bound = null;
        if (sign[0] >= 0) try {
            Node most = edge(interps.get(sign[0]).in[0], true);
            bound = new Scope(null);
            sign[2] = bound.id;
            sign[3] = bound.emit(most);
        } catch (Unsupported e) { mchyper.agent.Log.info("terrain computes every corner: " + e.getMessage()); sign[2] = -1; }
        if (sign[1] >= 0) {
            Node less = settled(density, interps.get(sign[1]), sure);
            if (less != density) {
                Scope s = new Scope(null);
                sign[4] = s.id;
                sign[5] = s.emit(less);
            }
        }
        spare(corner);
        for (int i = 0; i < interps.size(); i++) {
            int before = interps.size();
            cornerRegs.add(corner.emit(interps.get(i).in[0]));
            if (interps.size() != before) throw new Unsupported("an interpolator inside an interpolator");
        }
        // a flat cache inside a flat cache is the same point, so its value is the inner one
        for (int i = 0; i < flats.size(); i++) outs.add(flatEmit(flat, flats.get(i).in[0]));
        int[] o = new int[2 + outs.size() + cornerRegs.size() + 1];
        o[0] = outs.size(); o[1] = cornerRegs.size();
        int at = 2;
        for (int v : outs) o[at++] = v;
        for (int v : cornerRegs) o[at++] = v;
        o[at] = result[0];
        int[] sr = null, so = null;
        Scope perColumn = null, perHeight = null;
        if (rough != null && steps <= cap) {
            perHeight = new Scope(null); perColumn = new Scope(null);
            columns = new ArrayList<Node>();
            flatten = true;
            int v;
            try { v = perHeight.emit(rough); } finally { flatten = false; }
            List<Node> values = columns;
            columns = null;
            so = new int[Math.max(1, values.size())];
            for (int i = 0; i < values.size(); i++) so[i] = flatEmit(perColumn, values.get(i));
            sr = new int[]{perColumn.id, values.size(), perHeight.id, v, top0, step, steps, COLUMNS};
        }
        boolean coords = false;
        for (Scope s : scopes) {
            Scope root = s.root();
            if (root == flat || root == corner || root == bound || root.id == sign[4] || root == perColumn || root == perHeight) continue;
            for (int i = 0; i < s.code.n; i += 8) {
                int op = s.code.a[i];
                if (op == INTERP && (extra.length > 2 && root.id == top[3] || extra.length > 3 && root.id == top[4])) throw new Unsupported("an interpolator where single blocks are asked for");
                coords |= op == YGRAD || op >= NOISE && op <= BLENDED || op == FLAT || op == SHIFTED || op == SHIFT;
            }
        }
        Program p = finish(cap, top, result, o);
        if (sr != null) {
            int[] base = new int[scopes.size()];
            for (int i = 0; i < base.length; i++) base[i] = p.regions.b.getInt((i * 4 + 2) * 4);
            sr[3] = at(sr[3], base, cap);
            for (int i = 0; i < sr[1]; i++) so[i] = at(so[i], base, cap);
            p.surface = Mem.of(sr); p.surfaceOuts = Mem.of(so); p.surfaceValues = so.length * COLUMNS;
        }
        for (int i = 2; i < 6; i += 2) if (sign[i] >= 0) sign[i + 1] = p.regions.b.getInt((sign[i] * 4 + 2) * 4) + (sign[i + 1] & 0xffff) * cap;
        p.sign = Mem.of(sign); p.sure = Mem.of(sure);
        p.toggle = extra[0] != null && extra[0].op == INTERP ? interps.indexOf(extra[0]) : -1;
        p.flatCount = o[0]; p.cornerCount = o[1]; p.blockCoords = coords;
        return p;
    }

    /**
     * Finds the interpolator whose sign is the density's: through functions that keep the sign, and past a minimum with a range choice that is a
     * positive constant while its own interpolator stays in `sure`. False when the density has another shape.
     */
    private boolean follow(Node n, int[] sign, double[] sure) {
        if (n.op == INTERP) { sign[0] = interps.indexOf(n); return true; }
        if (n.op == SQUEEZE || n.op == MULK && n.k[0] >= 0.01) return follow(n.in[0], sign, sure);
        if (n.op == MUL && n.in[1].op == CONST && n.in[1].k[0] >= 0.01) return follow(n.in[0], sign, sure);
        if (n.op != MIN || sign[1] >= 0) return false;
        for (int i = 0; i < 2; i++) {
            Node c = n.in[i];
            if (c.op != CHOICE || c.in[0].op != INTERP || c.in[1].op != CONST || !(c.in[1].k[0] > 0)) continue;
            sign[1] = interps.indexOf(c.in[0]); sure[0] = c.k[0]; sure[1] = c.k[1];
            return follow(n.in[1 - i], sign, sure);
        }
        return false;
    }

    /** The density where the range choice on `by` that {@link #follow} went past is its constant. */
    private Node settled(Node n, Node by, double[] sure) {
        if (n.op == CHOICE && n.in[0] == by && n.k[0] == sure[0] && n.k[1] == sure[1]) return n.in[1];
        if (n.op == INTERP || n.op == FLAT || n.in.length == 0) return n;
        Node[] in = n.in.clone();
        boolean other = false;
        for (int i = 0; i < in.length; i++) { in[i] = settled(in[i], by, sure); other |= in[i] != n.in[i]; }
        return other && n.op != SPLINE ? node(n.op, n.stock, in, n.k, n.e0, n.e1, false) : n;
    }

    private int flatEmit(Scope s, Node n) {
        flatten = true;
        try { return s.emit(n); } finally { flatten = false; }
    }

    /** Structural cache key for a set of roots: identical whenever the graph topology, constants, splines and noise instances match. */
    Signature signature(Node[] roots) {
        StringBuilder sb = new StringBuilder(512);
        for (Node r : roots) sb.append(r.id).append(',');
        sb.append('|');
        for (Node n : nodes) {
            sb.append(n.op).append(':').append(n.e0).append(':').append(n.e1);
            for (Node c : n.in) sb.append(',').append(c.id);
            for (double d : n.k) sb.append(';').append(Double.doubleToRawLongBits(d));
            if (n.spline != null) appendSpline(sb, n.spline);
            sb.append('|');
        }
        Object[] noises = new Object[noiseIds.size()];
        int idx = 0;
        for (Object no : noiseIds.keySet()) noises[idx++] = no;
        return new Signature(sb.toString(), noises);
    }

    private static void appendSpline(StringBuilder sb, Object s) {
        if (s instanceof Float) { sb.append('F').append(Float.floatToRawIntBits((Float) s)); return; }
        Object[] a = (Object[]) s;
        sb.append('S').append(a[0]).append('[');
        for (float f : (float[]) a[1]) sb.append(Float.floatToRawIntBits(f)).append(',');
        sb.append(';');
        for (float f : (float[]) a[2]) sb.append(Float.floatToRawIntBits(f)).append(',');
        sb.append(';');
        for (Object v : (Object[]) a[3]) { appendSpline(sb, v); sb.append(','); }
        sb.append(']');
    }

    static final class Signature {
        final String structure;
        final Object[] noises;
        final int hash;

        Signature(String structure, Object[] noises) {
            this.structure = structure;
            this.noises = noises;
            int h = structure.hashCode();
            for (Object o : noises) h = h * 31 + System.identityHashCode(o);
            this.hash = h;
        }

        @Override public int hashCode() { return hash; }

        @Override public boolean equals(Object o) {
            if (this == o) return true;
            if (!(o instanceof Signature)) return false;
            Signature s = (Signature) o;
            if (hash != s.hash || noises.length != s.noises.length || !structure.equals(s.structure)) return false;
            for (int i = 0; i < noises.length; i++) if (noises[i] != s.noises[i]) return false;
            return true;
        }
    }

    /** Runs every node natively and through the game's compute() at 512 points; any bit that differs stops the graph from being used. */
    void prove() throws Exception { prove(nodes, 512, false); }

    /** Proves only the given root nodes at `n` quart-aligned random points (matches Climate.Sampler.sample(qx, qy, qz)). */
    void proveQuartRoots(Node[] roots, int n) throws Exception { prove(Arrays.asList(roots), n, true); }

    private void prove(List<Node> check, int n, boolean quartAligned) throws Exception {
        Program p = flat(n);
        Mem m = new Mem(p.doubles, 8), w = new Mem(p.ints, 4), g = Mem.of(new int[]{n, 0, 0, 0, 4, 8, 0, 0});
        Random rnd = new Random(20261225);
        int[][] at = new int[n][3];
        for (int i = 0; i < n; i++) {
            int far = i % 4 == 3 ? 30000000 : 20000;
            at[i][0] = rnd.nextInt(2 * far) - far; at[i][1] = i % 8 == 7 ? rnd.nextInt(4000) - 2000 : rnd.nextInt(420) - 80; at[i][2] = rnd.nextInt(2 * far) - far;
            if (quartAligned) { at[i][0] &= ~3; at[i][1] &= ~3; at[i][2] &= ~3; }
            for (int c = 0; c < 3; c++) m.b.putDouble((c * n + i) * 8, at[i][c]);
        }
        TerrainNative.done(TerrainNative.probe(g.at, g.n, p.code.at, p.code.n, p.k.at, p.k.n, p.regions.at, p.regions.n, p.noise.at, p.noise.n, p.tab.at, p.tab.n, p.perm.at, p.perm.n,
            p.sp.at, p.sp.n, p.sf.at, p.sf.n, n, m.at, m.n, w.at, w.n));
        ClassLoader l = nodes.get(0).stock.getClass().getClassLoader();
        Class<?> df = Class.forName("net.minecraft.world.level.levelgen.DensityFunction", false, l);
        Constructor<?> point = Class.forName("net.minecraft.world.level.levelgen.DensityFunction$SinglePointContext", false, l).getDeclaredConstructor(int.class, int.class, int.class);
        point.setAccessible(true);
        Method compute = method(df, "compute", 1);
        Object[] ctx = new Object[n];
        for (int i = 0; i < n; i++) ctx[i] = point.newInstance(at[i][0], at[i][1], at[i][2]);
        // a sum, a product or the like is read wrong everywhere or nowhere, and the game works out all that is under it again at each point
        for (Node node : check) for (int i = 0; i < (check == nodes && node.op >= ADD && node.op <= SQUEEZE ? n / 8 : n); i++) {
            double want = (Double) compute.invoke(node.stock, ctx[i]), got = m.b.getDouble((p.result[node.id] + i) * 8);
            if (Double.doubleToRawLongBits(want) != Double.doubleToRawLongBits(got))
                throw new Unsupported(node.stock.getClass().getName() + " (op " + node.op + ") at " + Arrays.toString(at[i]) + ": game " + want + ", Blood " + got);
        }
    }
}
