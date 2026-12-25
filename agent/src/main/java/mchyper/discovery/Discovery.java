// Runs every rule over the classes a JVM (or an offline jar scan) defines, keeps candidates, resolves uniqueness and writes the manifest's "subsystems" section.
package mchyper.discovery;

import java.io.*;
import java.nio.charset.Charset;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;
import mchyper.agent.Json;
import org.objectweb.asm.ClassReader;

public final class Discovery {
    public final List<Rule> rules;
    private final Map<String, Rule> byId = new LinkedHashMap<String, Rule>();
    private final ConcurrentHashMap<String, AtomicInteger> refs = new ConcurrentHashMap<String, AtomicInteger>();
    private final Map<String, Map<String, Candidate>> candidates = new LinkedHashMap<String, Map<String, Candidate>>();
    private final AtomicInteger seen = new AtomicInteger(), parsed = new AtomicInteger();
    private final List<String> errors = Collections.synchronizedList(new ArrayList<String>());
    private volatile int version;

    static final class Candidate {
        final Facts facts;
        final String loader;
        final Rule.Verdict anchor;
        Candidate(Facts facts, String loader, Rule.Verdict anchor) { this.facts = facts; this.loader = loader; this.anchor = anchor; }
    }

    /** A class-local rule whose requirements all hold for the class just observed. */
    public static final class Match {
        public final Rule rule;
        public final Facts facts;
        public final Rule.Verdict verdict;
        Match(Rule rule, Facts facts, Rule.Verdict verdict) { this.rule = rule; this.facts = facts; this.verdict = verdict; }
    }

    public Discovery(String rulesJson) { this(rulesJson, false); }

    /** @param patchesOnly leaves out the rules that only describe the game: a player's server has no use for them. */
    @SuppressWarnings("unchecked")
    public Discovery(String rulesJson, boolean patchesOnly) {
        Map<String, Object> root = (Map<String, Object>) Json.parse(rulesJson);
        List<Rule> list = new ArrayList<Rule>();
        for (Object o : (List<Object>) root.get("rules")) {
            Rule r = new Rule((Map<String, Object>) o);
            if (patchesOnly && r.patch == null) continue;
            if (byId.put(r.id, r) != null) throw new IllegalArgumentException("duplicate rule " + r.id);
            list.add(r);
            candidates.put(r.id, new LinkedHashMap<String, Candidate>());
        }
        for (Rule r : list) for (String d : r.dependsOn) if (!byId.containsKey(d)) throw new IllegalArgumentException(r.id + " depends on unknown rule " + d);
        rules = Collections.unmodifiableList(list);
    }

    public static String builtinRules() throws IOException {
        InputStream in = mchyper.agent.Resources.open("mchyper/rules.json");
        if (in == null) throw new FileNotFoundException("mchyper/rules.json missing from the agent jar");
        try {
            ByteArrayOutputStream b = new ByteArrayOutputStream();
            byte[] buf = new byte[8192];
            for (int n; (n = in.read(buf)) > 0; ) b.write(buf, 0, n);
            return new String(b.toByteArray(), Charset.forName("UTF-8"));
        } finally {
            in.close();
        }
    }

    /**
     * Looks at one class as it is defined. Returns the class-local rules it fully matches (patch candidates), never null.
     * Never throws: a class we can't read is recorded and left alone.
     */
    public List<Match> observe(byte[] bytes, String loader) {
        seen.incrementAndGet();
        try {
            ClassReader r = new ClassReader(bytes);
            String name = r.getClassName();
            Set<String> classes = new HashSet<String>();
            Facts.classRefs(r, classes);
            classes.remove(name);
            for (String c : classes) {
                AtomicInteger n = refs.get(c);
                if (n == null) { AtomicInteger fresh = new AtomicInteger(); n = refs.putIfAbsent(c, fresh); if (n == null) n = fresh; }
                n.incrementAndGet();
            }
            List<String> ifaces = Arrays.asList(r.getInterfaces());
            Set<String> utf8 = null;
            List<Rule> maybe = null;
            for (Rule rule : rules) {
                if (!rule.mayMatch(r.getSuperName(), ifaces, classes, null)) continue;
                if (rule.needsUtf8()) {
                    // UTF8 entries are decoded only once some rule's class-level tokens already pass
                    if (utf8 == null) { utf8 = new HashSet<String>(); Facts.utf8s(r, utf8); }
                    if (!rule.mayMatch(r.getSuperName(), ifaces, classes, utf8)) continue;
                }
                if (maybe == null) maybe = new ArrayList<Rule>(2);
                maybe.add(rule);
            }
            if (maybe == null) return Collections.emptyList();
            Facts facts = Facts.of(bytes);
            parsed.incrementAndGet();
            List<Match> out = Collections.emptyList();
            for (Rule rule : maybe) {
                Rule.Verdict a = rule.anchor(facts);
                if (!a.ok) continue;
                synchronized (this) {
                    candidates.get(rule.id).put(name, new Candidate(facts, loader, a));
                    version++;
                }
                if (rule.classLocal()) {
                    Rule.Verdict v = rule.require(facts, null);
                    if (v.ok) {
                        if (out.isEmpty()) out = new ArrayList<Match>(2);
                        v.why.addAll(0, a.why);
                        out.add(new Match(rule, facts, v));
                    }
                }
            }
            return out;
        } catch (Throwable t) {
            if (errors.size() < 50) errors.add(t.toString());
            return Collections.emptyList();
        }
    }

    /** Matches the given rule over all candidates so far, for deciding whether one more patch would exceed the rule's max. */
    public synchronized int matchedSoFar(String ruleId) { return resolve(byId.get(ruleId), new HashMap<String, Resolution>(), new HashSet<String>()).found.size(); }

    public int version() { return version; }

    static final class Resolution {
        String status = "not-found";
        final List<Map<String, Object>> found = new ArrayList<Map<String, Object>>();
        final List<Map<String, Object>> rejected = new ArrayList<Map<String, Object>>();
        String single;
        int rejectedTotal;
    }

    private Resolution resolve(final Rule rule, final Map<String, Resolution> memo, final Set<String> stack) {
        Resolution done = memo.get(rule.id);
        if (done != null) return done;
        Resolution res = new Resolution();
        if (!stack.add(rule.id)) { res.status = "cycle"; return res; }
        Rule.Resolver resolver = new Rule.Resolver() {
            @Override public String resolved(String id) { return resolve(byId.get(id), memo, stack).single; }
        };
        List<Object[]> ok = new ArrayList<Object[]>();
        for (Map.Entry<String, Candidate> e : candidates.get(rule.id).entrySet()) {
            Candidate c = e.getValue();
            Rule.Verdict v = rule.require(c.facts, resolver);
            if (v.ok) ok.add(new Object[] {e.getKey(), c, v});
            else reject(res, e.getKey(), c.loader, v.failed);
        }
        if (ok.size() > rule.max && "mostReferenced".equals(rule.prefer)) {
            Collections.sort(ok, new Comparator<Object[]>() {
                @Override public int compare(Object[] a, Object[] b) { return refsTo((String) b[0]) - refsTo((String) a[0]); }
            });
            int top = refsTo((String) ok.get(0)[0]), next = refsTo((String) ok.get(1)[0]);
            if (top >= 3 * Math.max(1, next)) {
                while (ok.size() > 1) {
                    Object[] o = ok.remove(1);
                    reject(res, (String) o[0], ((Candidate) o[1]).loader, "same shape but referenced by " + refsTo((String) o[0]) + " classes vs " + top);
                }
            }
        }
        if (ok.size() > rule.max) {
            res.status = "ambiguous";
            for (Object[] o : ok) reject(res, (String) o[0], ((Candidate) o[1]).loader, "ambiguous: " + ok.size() + " classes match, at most " + rule.max + " allowed");
        } else if (!ok.isEmpty()) {
            res.status = "found";
            for (Object[] o : ok) {
                Candidate c = (Candidate) o[1];
                Rule.Verdict v = (Rule.Verdict) o[2];
                List<String> why = new ArrayList<String>(c.anchor.why);
                why.addAll(v.why);
                Map<String, Object> m = Json.map("class", ((String) o[0]).replace('/', '.'), "loader", c.loader, "referencedBy", refsTo((String) o[0]), "why", why);
                Map<String, List<String>> methods = new LinkedHashMap<String, List<String>>(c.anchor.methods);
                methods.putAll(v.methods);
                if (!methods.isEmpty()) m.put("methods", methods);
                res.found.add(m);
            }
            if (ok.size() == 1) res.single = (String) ok.get(0)[0];
        }
        stack.remove(rule.id);
        memo.put(rule.id, res);
        return res;
    }

    private static void reject(Resolution res, String cls, String loader, String why) {
        res.rejectedTotal++;
        if (res.rejected.size() < 12) res.rejected.add(Json.map("class", cls.replace('/', '.'), "loader", loader, "why", why));
    }

    public int refsTo(String internalName) {
        AtomicInteger n = refs.get(internalName);
        return n == null ? 0 : n.get();
    }

    /** One entry per rule: status, confidence, what matched and why, and what was rejected and why. */
    public synchronized List<Object> report() {
        Map<String, Resolution> memo = new HashMap<String, Resolution>();
        List<Object> out = new ArrayList<Object>();
        for (Rule rule : rules) {
            Resolution res = resolve(rule, memo, new HashSet<String>());
            Map<String, Object> m = Json.map("id", rule.id, "title", rule.title, "status", res.status);
            if (res.status.equals("found")) m.put("confidence", rule.confidence);
            if (rule.patch != null) m.put("patch", rule.patch);
            if (rule.note != null) m.put("note", rule.note);
            if (!res.found.isEmpty()) m.put("found", res.found);
            if (res.rejectedTotal > 0) {
                m.put("rejected", res.rejected);
                if (res.rejectedTotal > res.rejected.size()) m.put("rejectedMore", res.rejectedTotal - res.rejected.size());
            }
            out.add(m);
        }
        return out;
    }

    public Map<String, Object> stats() {
        return Json.map("classesSeen", seen.get(), "classesParsed", parsed.get(), "errors", new ArrayList<String>(errors));
    }
}
