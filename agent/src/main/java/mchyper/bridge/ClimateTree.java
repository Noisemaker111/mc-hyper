// The biome search (Climate.RTree.search) for patched game code: copies a proved tree off the heap once and asks the Blood kernel for the leaf
// stock would return. Anything it cannot vouch for returns null, and the patched method runs stock.
package mchyper.bridge;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import mchyper.agent.Log;

public final class ClimateTree {
    static final String ID = "worldgen-chunks.climate-search";
    private static final Shadow SHADOW = Shadow.of(ID);
    /** Every value below this in size keeps the kernel's double arithmetic exact (and stock's long arithmetic unwrapped). */
    private static final long LIMIT = 1L << 24;
    private static final Object UNUSABLE = new Object();
    public static volatile boolean fault;

    /** The game's own distance lambdas, seen where they are made, and the method each one calls. */
    private static volatile Object[] metrics = new Object[0];
    private static volatile String[] refs = new String[0];
    private static volatile Object lastMetric;
    private static volatile String lastRef;
    private static final Set<String> SQUARES = Collections.newSetFromMap(new ConcurrentHashMap<String, Boolean>());

    private ClimateTree() {}

    private static final class Flat {
        ByteBuffer bounds, next;
        long boundsAt, nextAt;
        ClimateNode[] nodes;
        String metric;
        volatile Object metricObj;
        int otherLeaf;
    }

    /** The patch saw a `static long square(long)` that returns its argument times itself. */
    public static void square(String method) { SQUARES.add(method); }

    /** Patched code passes every distance lambda it creates on a node method through here. */
    public static Object canon(Object metric, String method) {
        if (metric == lastMetric) return metric;
        Object[] seen = metrics;
        for (int i = 0; i < seen.length; i++) if (seen[i] == metric) return metric;
        register(metric, method);
        return metric;
    }

    private static synchronized void register(Object metric, String method) {
        // A lambda that is new on every call would grow this for ever; the game's capture nothing and are one object per place.
        if (metrics.length >= 16) return;
        Object[] m = Arrays.copyOf(metrics, metrics.length + 1);
        String[] r = Arrays.copyOf(refs, refs.length + 1);
        m[m.length - 1] = metric;
        r[r.length - 1] = method;
        refs = r;
        metrics = m;
        lastRef = method;
        lastMetric = metric;
    }

    private static String refOf(Object metric) {
        if (metric == lastMetric) return lastRef;
        Object[] seen = metrics;
        for (int i = 0; i < seen.length; i++) if (seen[i] == metric) return refs[i];
        return null;
    }

    public static boolean ready(Object metric) {
        return NativeLib.loaded() && !SHADOW.disabled() && (metric == lastMetric || refOf(metric) != null);
    }

    public static Object find(ClimateHolder tree, Object root, long[] q, Object hint, Object metric) {
        Object f = tree.mchyper$flat();
        if (f == null) f = flatten(tree, root);
        if (f == UNUSABLE || q.length != 7) return null;
        Flat flat = (Flat) f;
        if (flat.metricObj != metric) {
            if (!flat.metric.equals(refOf(metric))) return null;
            flat.metricObj = metric;
        }
        long q0 = q[0], q1 = q[1], q2 = q[2], q3 = q[3], q4 = q[4], q5 = q[5], q6 = q[6];
        if (q0 >= LIMIT || q0 <= -LIMIT || q1 >= LIMIT || q1 <= -LIMIT || q2 >= LIMIT || q2 <= -LIMIT
            || q3 >= LIMIT || q3 <= -LIMIT || q4 >= LIMIT || q4 <= -LIMIT || q5 >= LIMIT || q5 <= -LIMIT
            || q6 >= LIMIT || q6 <= -LIMIT) return null;
        int at = -1;
        if (hint != null) {
            if (!(hint instanceof ClimateNode)) return null;
            at = ((ClimateNode) hint).mchyper$id();
            if (at >= flat.nodes.length || flat.nodes[at] != hint) return null;
        }
        long leaf = ClimateTreeNative.search(flat.boundsAt, flat.nodes.length * 16L, flat.nextAt, flat.nodes.length,
            q0, q1, q2, q3, q4, q5, q6, at);
        if (leaf <= 0) return null;     // 0 is the root, never a leaf to answer with, and what a trap in Blood returns
        return flat.nodes[fault ? flat.otherLeaf : (int) leaf];
    }

    public static boolean sample() { return SHADOW.sample(); }

    /** A sampled call ran stock too: stock's leaf wins, and a difference turns the patch off. */
    public static Object check(Object ours, Object stock) {
        SHADOW.verified();
        if (ours != stock) SHADOW.mismatch("the search chose another leaf than stock");
        return stock;
    }

    private static synchronized Object flatten(ClimateHolder tree, Object root) {
        Object f = tree.mchyper$flat();
        if (f != null) return f;
        List<ClimateNode> nodes = new ArrayList<ClimateNode>();
        List<Integer> next = new ArrayList<Integer>();
        String why = !(root instanceof ClimateNode) ? "its node base class was not proved" : walk((ClimateNode) root, ((ClimateNode) root).mchyper$names().split("\\|"), nodes, next, 0);
        if (why != null) {
            Log.say("a biome search tree stays stock: " + why);
            tree.mchyper$flat(UNUSABLE);
            return UNUSABLE;
        }
        Flat flat = new Flat();
        int n = nodes.size();
        flat.bounds = ByteBuffer.allocateDirect(n * 128).order(ByteOrder.nativeOrder());
        flat.next = ByteBuffer.allocateDirect(n * 4).order(ByteOrder.nativeOrder());
        flat.nodes = nodes.toArray(new ClimateNode[0]);
        flat.metric = flat.nodes[0].mchyper$names().split("\\|")[0];
        for (int i = 0; i < n; i++) {
            Object[] p = flat.nodes[i].mchyper$params();
            for (int k = 0; k < 7; k++) {
                flat.bounds.putDouble(i * 128 + k * 8, ((ClimateParam) p[k]).mchyper$min());
                flat.bounds.putDouble(i * 128 + 64 + k * 8, ((ClimateParam) p[k]).mchyper$max());
            }
            flat.next.putInt(i * 4, next.get(i));
            flat.nodes[i].mchyper$id(i);
            if (flat.nodes[i].mchyper$children() == null) flat.otherLeaf = i;
        }
        flat.boundsAt = Native.address(flat.bounds);
        flat.nextAt = Native.address(flat.next);
        tree.mchyper$flat(flat);
        return flat;
    }

    /** Preorder copy; returns why the tree is not the proved one, or null. */
    private static String walk(ClimateNode node, String[] names, List<ClimateNode> nodes, List<Integer> next, int depth) {
        String kind = node.mchyper$kind();
        if (kind == null || !kind.substring(1).equals(names[1])) return "a node class was not proved";
        if (!SQUARES.contains(names[2])) return "the method that squares a distance was not proved";
        if (!node.mchyper$names().equals(names[0] + "|" + names[1] + "|" + names[2]) || depth > 64) return "its nodes do not agree";
        Object[] p = node.mchyper$params();
        if (p.length != 7) return "a node has " + p.length + " parameters";
        for (Object o : p) {
            if (!(o instanceof ClimateParam)) return "its parameter class was not proved";
            long min = ((ClimateParam) o).mchyper$min(), max = ((ClimateParam) o).mchyper$max();
            if (min > max || min <= -LIMIT || max >= LIMIT) return "a parameter range " + min + ".." + max + " is outside what the kernel does exactly";
        }
        int at = nodes.size();
        nodes.add(node);
        next.add(at + 1);
        if (kind.charAt(0) == 'S') {
            Object[] children = node.mchyper$children();
            if (children == null || children.length == 0) return "an inner node has no children";
            for (Object c : children) {
                if (!(c instanceof ClimateNode)) return "a node class was not proved";
                String why = walk((ClimateNode) c, names, nodes, next, depth + 1);
                if (why != null) return why;
            }
            next.set(at, nodes.size());
        }
        return null;
    }
}
