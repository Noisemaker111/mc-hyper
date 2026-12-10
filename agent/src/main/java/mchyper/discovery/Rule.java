// One discovery rule from rules.json: an anchor (class-local, cheap) plus requirements over bytecode facts; no Minecraft names, only JDK/library APIs and shapes.
package mchyper.discovery;

import java.util.*;

public final class Rule {
    public final String id, title, confidence, patch, note, prefer;
    public final int max;
    final Map<String, Object> anchor;
    final List<Map<String, Object>> require;
    /** Lets the agent skip most classes without parsing their code. */
    final Tokens tokens = new Tokens();
    /** Other rules this one's requirements refer to as {rule.id}. */
    public final Set<String> dependsOn = new LinkedHashSet<String>();

    @SuppressWarnings("unchecked")
    Rule(Map<String, Object> j) {
        id = (String) j.get("id");
        title = (String) j.get("title");
        confidence = j.containsKey("confidence") ? (String) j.get("confidence") : "medium";
        patch = (String) j.get("patch");
        note = (String) j.get("note");
        prefer = (String) j.get("prefer");
        max = j.containsKey("max") ? ((Number) j.get("max")).intValue() : 1;
        anchor = (Map<String, Object>) j.get("anchor");
        require = j.containsKey("require") ? (List<Map<String, Object>>) j.get("require") : Collections.<Map<String, Object>>emptyList();
        if (id == null || anchor == null) throw new IllegalArgumentException("rule needs id and anchor: " + j);
        tokens(anchor, tokens);
        String all = j.toString();
        for (int i = all.indexOf('{'); i >= 0; i = all.indexOf('{', i + 1)) {
            int e = all.indexOf('}', i);
            String t = e > i ? all.substring(i + 1, e) : "";
            if (t.matches("[a-z][a-z0-9.\\-]*") && t.contains(".")) dependsOn.add(t);
        }
    }

    /** Constant-pool tokens an anchor match must contain (all of cls/utf8/contains, and one alternative of each anyOf group). */
    static final class Tokens {
        final Set<String> cls = new HashSet<String>(), utf8 = new HashSet<String>(), contains = new HashSet<String>();
        final List<List<Tokens>> anyOf = new ArrayList<List<Tokens>>();

        boolean needsUtf8() {
            if (!utf8.isEmpty() || !contains.isEmpty()) return true;
            for (List<Tokens> g : anyOf) for (Tokens t : g) if (t.needsUtf8()) return true;
            return false;
        }

        boolean ok(String superName, List<String> ifaces, Set<String> classes, Set<String> u) {
            for (String t : cls) if (!classes.contains(t) && !t.equals(superName) && !ifaces.contains(t)) return false;
            if (u != null) {
                for (String t : utf8) if (!u.contains(t)) return false;
                for (String t : contains) {
                    boolean hit = false;
                    for (String s : u) if (s.contains(t)) { hit = true; break; }
                    if (!hit) return false;
                }
            }
            for (List<Tokens> g : anyOf) {
                boolean any = false;
                for (Tokens t : g) if (t.ok(superName, ifaces, classes, u)) { any = true; break; }
                if (!any) return false;
            }
            return true;
        }
    }

    private static boolean literal(String s) { return s.indexOf('$') < 0 && s.indexOf('{') < 0; }

    @SuppressWarnings("unchecked")
    private static void tokens(Map<String, Object> c, Tokens t) {
        for (String k : new String[] {"extends", "implements"}) {
            List<String> v = strings(c.get(k));
            if (v.size() == 1 && literal(v.get(0))) t.cls.add(v.get(0));
        }
        for (String k : new String[] {"news", "calls"}) for (String v : strings(c.get(k))) if (literal(v)) t.cls.add(owner(v));
        if (c.get("fields") instanceof Map) {
            Object d = ((Map<String, Object>) c.get("fields")).get("desc");
            if (d instanceof String && literal((String) d)) t.utf8.add((String) d);
        }
        if (c.get("method") instanceof Map) {
            Map<String, Object> m = (Map<String, Object>) c.get("method");
            Object d = m.get("desc");
            if (d instanceof String && literal((String) d)) t.utf8.add((String) d);
            Object dc = m.get("descContains");
            if (dc instanceof String && literal((String) dc)) t.contains.add((String) dc);
            for (String k : new String[] {"news", "calls"}) for (String v : strings(m.get(k))) if (literal(v)) t.cls.add(owner(v));
            callsAny(m.get("callsAny"), t);
        }
        callsAny(c.get("callsAny"), t);
        if (c.get("anyOf") instanceof List) {
            List<Tokens> g = new ArrayList<Tokens>();
            for (Object alt : (List<Object>) c.get("anyOf")) {
                Tokens a = new Tokens();
                tokens((Map<String, Object>) alt, a);
                g.add(a);
            }
            t.anyOf.add(g);
        }
    }

    /** callsAny: the class must reference at least one of the owners. */
    private static void callsAny(Object any, Tokens t) {
        List<Tokens> g = new ArrayList<Tokens>();
        for (String v : strings(any)) {
            if (!literal(v)) return; // a {rule} owner is unknown at prefilter time: no constraint
            Tokens a = new Tokens();
            a.cls.add(owner(v));
            g.add(a);
        }
        if (!g.isEmpty()) t.anyOf.add(g);
    }

    static String owner(String call) {
        int dot = call.indexOf('.');
        return dot < 0 ? call : call.substring(0, dot);
    }

    @SuppressWarnings("unchecked")
    static List<String> strings(Object o) {
        if (o == null) return Collections.emptyList();
        if (o instanceof String) return Collections.singletonList((String) o);
        return (List<String>) o;
    }

    /** Cheap test on the constant pool: false means the anchor can never match. utf8 may be null when not decoded yet (then utf8 tokens pass). */
    boolean mayMatch(String superName, List<String> interfaces, Set<String> classes, Set<String> utf8) {
        List<String> ext = strings(anchor.get("extends"));
        if (!ext.isEmpty() && !ext.contains(superName)) return false;
        return tokens.ok(superName, interfaces, classes, utf8);
    }

    boolean needsUtf8() { return tokens.needsUtf8(); }

    /** Outcome of checking one class: matched or not, the reasons, and labelled methods. */
    public static final class Verdict {
        public boolean ok = true;
        public final List<String> why = new ArrayList<String>();
        public String failed;
        public final Map<String, List<String>> methods = new LinkedHashMap<String, List<String>>();
    }

    public interface Resolver { String resolved(String ruleId); }

    Verdict anchor(Facts f) {
        Verdict v = new Verdict();
        cond(f, anchor, v, null);
        return v;
    }

    Verdict require(Facts f, Resolver r) {
        Verdict v = new Verdict();
        for (Map<String, Object> c : require) {
            cond(f, c, v, r);
            if (!v.ok) break;
        }
        return v;
    }

    boolean classLocal() { return dependsOn.isEmpty(); }

    // ---- conditions ----

    @SuppressWarnings("unchecked")
    private static void cond(Facts f, Map<String, Object> c, Verdict v, Resolver r) {
        for (Map.Entry<String, Object> e : c.entrySet()) {
            if (!v.ok) return;
            String k = e.getKey();
            Object val = e.getValue();
            if (k.equals("label") || k.equals("why")) continue;
            if (k.equals("extends")) {
                List<String> s = strings(val);
                check(v, s.contains(f.superName), "extends " + f.superName, "superclass " + f.superName + " is not " + s);
            } else if (k.equals("implements")) {
                for (String s : strings(val)) check(v, f.interfaces.contains(s), "implements " + s, "does not implement " + s);
            } else if (k.equals("news")) {
                for (String s : strings(val)) {
                    boolean found = false;
                    for (Facts.Method m : f.methods) if (m.news.contains(sub(s, f, r))) found = true;
                    check(v, found, "instantiates " + s, "never instantiates " + s);
                }
            } else if (k.equals("calls")) {
                for (String s : strings(val)) {
                    boolean found = false;
                    for (Facts.Method m : f.methods) if (m.calls.contains(sub(s, f, r))) found = true;
                    check(v, found, "calls " + s, "never calls " + s);
                }
            } else if (k.equals("callsAny")) {
                String hit = null;
                for (String s : strings(val)) for (Facts.Method m : f.methods) if (m.calls.contains(sub(s, f, r))) hit = s;
                check(v, hit != null, "calls " + hit, "calls none of " + val);
            } else if (k.equals("fields")) {
                Map<String, Object> fc = (Map<String, Object>) val;
                int n = 0;
                for (Facts.Field fd : f.fields) if (fieldMatches(fd, fc, f, r)) n++;
                int[] range = range(fc.get("count"));
                check(v, n >= range[0] && n <= range[1], n + " fields like " + describe(fc), n + " fields like " + describe(fc) + ", wanted " + show(range));
            } else if (k.equals("method")) {
                Map<String, Object> mc = (Map<String, Object>) val;
                List<String> hits = new ArrayList<String>();
                for (Facts.Method m : f.methods) if (methodMatches(m, mc, f, r)) hits.add(m.id());
                int[] range = range(mc.get("count"));
                String what = mc.containsKey("why") ? (String) mc.get("why") : describe(mc);
                check(v, hits.size() >= range[0] && hits.size() <= range[1], hits.size() + " method(s) " + what,
                    hits.size() + " method(s) " + what + ", wanted " + show(range));
                if (v.ok && mc.containsKey("label")) {
                    String label = (String) mc.get("label");
                    List<String> l = v.methods.get(label);
                    if (l == null) v.methods.put(label, l = new ArrayList<String>());
                    l.addAll(hits);
                }
            } else if (k.equals("anyOf")) {
                String hit = null, last = null;
                for (Object alt : (List<Object>) val) {
                    Verdict inner = new Verdict();
                    cond(f, (Map<String, Object>) alt, inner, r);
                    if (inner.ok) { hit = String.valueOf(inner.why); v.methods.putAll(inner.methods); break; }
                    last = inner.failed;
                }
                check(v, hit != null, "one of: " + hit, "none of the alternatives hold (last: " + last + ")");
            } else if (k.equals("ints") || k.equals("longs")) {
                for (Object o : (List<Object>) val) {
                    boolean found = false;
                    for (Facts.Method m : f.methods)
                        if (k.equals("ints") ? m.ints.contains(((Number) o).intValue()) : m.longs.contains(((Number) o).longValue())) found = true;
                    check(v, found, "uses constant " + o, "never uses constant " + o);
                }
            } else if (k.equals("uses")) {
                // calls a method on, or constructs, the class another rule found
                for (String s : strings(val)) {
                    String owner = sub(s + ".", f, r);
                    owner = owner.substring(0, owner.length() - 1);
                    boolean found = false;
                    for (Facts.Method m : f.methods) {
                        if (m.news.contains(owner)) found = true;
                        for (String call : m.calls) if (call.startsWith(owner + ".")) { found = true; break; }
                        if (found) break;
                    }
                    check(v, found, "uses " + s, "never uses " + s);
                }
            } else if (k.equals("not")) {
                Verdict inner = new Verdict();
                cond(f, (Map<String, Object>) val, inner, r);
                check(v, !inner.ok, "not (" + val + ")", "is excluded: " + inner.why);
            } else if (k.equals("interface")) {
                boolean isIface = (f.access & 0x0200) != 0;
                check(v, isIface == Boolean.TRUE.equals(val), isIface ? "interface" : "class", isIface ? "is an interface" : "is not an interface");
            } else {
                throw new IllegalArgumentException("unknown rule condition " + k);
            }
        }
    }

    private static void check(Verdict v, boolean ok, String why, String fail) {
        if (ok) v.why.add(why);
        else { v.ok = false; v.failed = fail; }
    }

    private static boolean fieldMatches(Facts.Field fd, Map<String, Object> fc, Facts f, Resolver r) {
        if (fc.containsKey("desc") && !fd.desc.equals(sub((String) fc.get("desc"), f, r))) return false;
        if (fc.containsKey("static") && fd.isStatic() != (Boolean) fc.get("static")) return false;
        if (fc.containsKey("final") && fd.isFinal() != (Boolean) fc.get("final")) return false;
        return true;
    }

    @SuppressWarnings("unchecked")
    private static boolean methodMatches(Facts.Method m, Map<String, Object> mc, Facts f, Resolver r) {
        if (mc.containsKey("ctor") && m.name.equals("<init>") != (Boolean) mc.get("ctor")) return false;
        if (!mc.containsKey("ctor") && (m.name.equals("<init>") || m.name.equals("<clinit>"))) return false;
        if (mc.containsKey("static") && m.isStatic() != (Boolean) mc.get("static")) return false;
        if (mc.containsKey("desc") && !m.desc.equals(sub((String) mc.get("desc"), f, r))) return false;
        if (mc.containsKey("descContains") && !m.desc.contains(sub((String) mc.get("descContains"), f, r))) return false;
        if (mc.containsKey("returns") && !m.desc.endsWith(")" + sub((String) mc.get("returns"), f, r))) return false;
        if (mc.containsKey("params")) {
            List<String> have = params(m.desc);
            for (String p : strings(mc.get("params"))) if (!have.remove(sub(p, f, r))) return false;
        }
        if (mc.containsKey("paramCount")) {
            int[] range = range(mc.get("paramCount"));
            int n = params(m.desc).size();
            if (n < range[0] || n > range[1]) return false;
        }
        for (String s : strings(mc.get("calls"))) if (!m.calls.contains(sub(s, f, r))) return false;
        if (mc.containsKey("callsAny")) {
            boolean any = false;
            for (String s : strings(mc.get("callsAny"))) if (m.calls.contains(sub(s, f, r))) any = true;
            if (!any) return false;
        }
        for (String s : strings(mc.get("news"))) if (!m.news.contains(sub(s, f, r))) return false;
        if (mc.containsKey("loop") && m.loop != (Boolean) mc.get("loop")) return false;
        if (mc.containsKey("clockCalls") && m.clockCalls < ((Number) mc.get("clockCalls")).intValue()) return false;
        if (mc.containsKey("dcmp") && m.dcmp < ((Number) mc.get("dcmp")).intValue()) return false;
        if (mc.containsKey("dmul") && m.dmul < ((Number) mc.get("dmul")).intValue()) return false;
        if (mc.containsKey("darith") && m.darith < ((Number) mc.get("darith")).intValue()) return false;
        if (mc.containsKey("ownDoubleReads") && m.ownDoubleReads < ((Number) mc.get("ownDoubleReads")).intValue()) return false;
        if (mc.containsKey("maxInstructions") && m.instructions > ((Number) mc.get("maxInstructions")).intValue()) return false;
        if (mc.containsKey("ints")) for (Object i : (List<Object>) mc.get("ints")) if (!m.ints.contains(((Number) i).intValue())) return false;
        if (mc.containsKey("longs")) for (Object i : (List<Object>) mc.get("longs")) if (!m.longs.contains(((Number) i).longValue())) return false;
        return true;
    }

    /** Parameter descriptors of a method descriptor. */
    static List<String> params(String desc) {
        List<String> out = new ArrayList<String>();
        int i = 1;
        while (desc.charAt(i) != ')') {
            int s = i;
            while (desc.charAt(i) == '[') i++;
            if (desc.charAt(i) == 'L') i = desc.indexOf(';', i);
            i++;
            out.add(desc.substring(s, i));
        }
        return out;
    }

    /** Replaces $self with this class and {rule.id} with that rule's resolved class; unresolved yields a value that never matches. */
    static String sub(String s, Facts f, Resolver r) {
        if (s.indexOf('$') >= 0) s = s.replace("$self", "L" + f.name + ";").replace("$name", f.name);
        int i = s.indexOf('{');
        while (i >= 0) {
            int e = s.indexOf('}', i);
            String id = s.substring(i + 1, e);
            String cls = r == null ? null : r.resolved(id);
            if (cls == null) return "\u0000unresolved:" + id;
            String rest = s.substring(e + 1);
            // "{rule}.method" names an owner; anywhere else {rule} is a type descriptor.
            s = s.substring(0, i) + (rest.startsWith(".") ? cls : "L" + cls + ";") + rest;
            i = s.indexOf('{');
        }
        return s;
    }

    private static int[] range(Object o) {
        if (o == null) return new int[] {1, Integer.MAX_VALUE};
        if (o instanceof Number) return new int[] {((Number) o).intValue(), ((Number) o).intValue()};
        List<?> l = (List<?>) o;
        return new int[] {((Number) l.get(0)).intValue(), l.size() > 1 && l.get(1) != null ? ((Number) l.get(1)).intValue() : Integer.MAX_VALUE};
    }

    private static String show(int[] r) {
        return r[1] == Integer.MAX_VALUE ? ">=" + r[0] : r[0] == r[1] ? String.valueOf(r[0]) : r[0] + ".." + r[1];
    }

    private static String describe(Map<String, Object> c) {
        StringBuilder b = new StringBuilder();
        for (Map.Entry<String, Object> e : c.entrySet()) {
            if (e.getKey().equals("count") || e.getKey().equals("label")) continue;
            if (b.length() > 0) b.append(' ');
            b.append(e.getKey()).append('=').append(e.getValue());
        }
        return "[" + b + "]";
    }
}
