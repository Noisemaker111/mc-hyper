// Runtime Server Map loader (docs/server-map.md): loads pre-analyzed JSONL rows at startup with zero bytecode
// analysis, indexes them by target class, verifies jar SHA-256 and post-mixin shapeHash, and dispatches F1 patches.
package mchyper.map;

import java.io.*;
import java.net.URL;
import java.nio.charset.Charset;
import java.security.CodeSource;
import java.security.MessageDigest;
import java.security.ProtectionDomain;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import mchyper.agent.Json;

public final class ServerMap {
    public static final class Entry {
        public final String id;
        public final String status;
        public final String finder;
        public final String family;
        public final String listKind; // "ArrayList" | "LinkedList"
        public final String jarSha256;
        public final String modId;
        public final String allocClass;
        public final String allocMethod;
        public final String allocDesc;
        public final int allocPc;
        public final String allocShapeHash;

        public Entry(String id, String status, String finder, String family, String listKind,
                     String jarSha256, String modId, String allocClass, String allocMethod,
                     String allocDesc, int allocPc, String allocShapeHash) {
            this.id = id;
            this.status = status;
            this.finder = finder;
            this.family = family;
            this.listKind = listKind;
            this.jarSha256 = jarSha256;
            this.modId = modId;
            this.allocClass = allocClass;
            this.allocMethod = allocMethod;
            this.allocDesc = allocDesc;
            this.allocPc = allocPc;
            this.allocShapeHash = allocShapeHash;
        }
    }

    private final Map<String, List<Entry>> byClass;
    private final Map<String, String> urlSha = new ConcurrentHashMap<String, String>();
    private final boolean verifyJar;
    public final int loadedRows;
    public final int activeRows;

    private ServerMap(Map<String, List<Entry>> byClass, boolean verifyJar, int loadedRows, int activeRows) {
        this.byClass = byClass;
        this.verifyJar = verifyJar;
        this.loadedRows = loadedRows;
        this.activeRows = activeRows;
    }

    /**
     * Loads a Server Map JSONL file.
     * @param mode "proven" (default: only rows with status=proven), "fixed" (proven + fixed), or "all" (any row with a fix spec)
     * @param verifyJar when true (production default), requires the loaded class's jar SHA-256 to match row.jar.sha256
     */
    @SuppressWarnings("unchecked")
    public static ServerMap load(File file, String mode, boolean verifyJar) throws IOException {
        Map<String, List<Entry>> byClass = new HashMap<String, List<Entry>>();
        int loaded = 0, active = 0;
        BufferedReader r = new BufferedReader(new InputStreamReader(new FileInputStream(file), Charset.forName("UTF-8")));
        try {
            for (String line; (line = r.readLine()) != null; ) {
                String s = line.trim();
                if (s.isEmpty()) continue;
                loaded++;
                Map<String, Object> row = (Map<String, Object>) Json.parse(s);
                String status = str(row.get("status"));
                if (!allowed(status, mode)) continue;
                Map<String, Object> fix = asMap(row.get("fix"));
                if (fix == null) continue;
                String family = str(fix.get("family"));
                if (!"F1-indexed-list".equals(family)) continue;
                List<Map<String, Object>> allocList = new ArrayList<Map<String, Object>>();
                Object rawAllocs = fix.get("allocs");
                if (rawAllocs instanceof List) {
                    for (Object item : (List<?>) rawAllocs) {
                        Map<String, Object> am = asMap(item);
                        if (am != null) allocList.add(am);
                    }
                } else {
                    Map<String, Object> single = asMap(fix.get("alloc"));
                    if (single != null) allocList.add(single);
                }
                if (allocList.isEmpty()) continue;
                Map<String, Object> jar = asMap(row.get("jar"));
                Map<String, Object> where = asMap(row.get("where"));
                String defaultKind = str(fix.get("kind"));
                String modId = jar != null && str(jar.get("modId")) != null ? str(jar.get("modId")) : "unknown";
                String jarSha = jar != null ? str(jar.get("sha256")) : null;
                String whereMethod = where != null && str(where.get("method")) != null ? str(where.get("method")) : "";
                boolean addedAny = false;
                for (Map<String, Object> alloc : allocList) {
                    String allocClass = str(alloc.get("class"));
                    String allocMethod = str(alloc.get("method"));
                    String allocDesc = str(alloc.get("desc"));
                    String allocShapeHash = str(alloc.get("shapeHash"));
                    String listKind = str(alloc.get("kind")) != null ? str(alloc.get("kind")) : defaultKind;
                    Number pcNum = (Number) alloc.get("pc");
                    if (allocClass == null || allocMethod == null || allocDesc == null || allocShapeHash == null || listKind == null || pcNum == null) continue;
                    String siteKey = allocClass + "." + allocMethod + allocDesc + "@" + pcNum.intValue();
                    List<Entry> list = byClass.get(allocClass);
                    if (list == null) { list = new ArrayList<Entry>(); byClass.put(allocClass, list); }
                    boolean dup = false;
                    for (Entry ex : list) {
                        if (siteKey.equals(ex.allocClass + "." + ex.allocMethod + ex.allocDesc + "@" + ex.allocPc)) { dup = true; break; }
                    }
                    if (dup) continue;
                    String id = "f1:" + modId + ":" + allocClass + "." + allocMethod + "@" + pcNum.intValue()
                        + (whereMethod.isEmpty() || whereMethod.equals(allocMethod) ? "" : "->" + whereMethod);
                    Entry e = new Entry(id, status, str(row.get("finder")), family, listKind, jarSha, modId,
                        allocClass, allocMethod, allocDesc, pcNum.intValue(), allocShapeHash);
                    list.add(e);
                    addedAny = true;
                }
                if (addedAny) active++;
            }
        } finally {
            r.close();
        }
        return new ServerMap(byClass, verifyJar, loaded, active);
    }

    /** Creates a ServerMap directly from entries (unit tests). */
    public static ServerMap of(List<Entry> entries, boolean verifyJar) {
        Map<String, List<Entry>> byClass = new HashMap<String, List<Entry>>();
        for (Entry e : entries) {
            List<Entry> list = byClass.get(e.allocClass);
            if (list == null) { list = new ArrayList<Entry>(); byClass.put(e.allocClass, list); }
            list.add(e);
        }
        return new ServerMap(byClass, verifyJar, entries.size(), entries.size());
    }

    public List<Entry> forClass(String internalName) {
        return byClass.get(internalName);
    }

    public boolean jarMatches(Entry e, ProtectionDomain pd) {
        if (!verifyJar || e.jarSha256 == null || e.jarSha256.isEmpty()) return !verifyJar;
        if (pd == null) return false;
        CodeSource cs = pd.getCodeSource();
        if (cs == null || cs.getLocation() == null) return false;
        String got = sha256Of(cs.getLocation());
        return e.jarSha256.equalsIgnoreCase(got);
    }

    private String sha256Of(URL url) {
        String key = url.toString();
        String cached = urlSha.get(key);
        if (cached != null) return cached;
        String sha = "";
        try {
            File f = new File(url.toURI());
            if (f.isFile()) {
                MessageDigest md = MessageDigest.getInstance("SHA-256");
                InputStream in = new FileInputStream(f);
                try {
                    byte[] buf = new byte[16384];
                    for (int n; (n = in.read(buf)) > 0; ) md.update(buf, 0, n);
                } finally {
                    in.close();
                }
                byte[] d = md.digest();
                char[] hex = new char[d.length * 2];
                final char[] lut = "0123456789abcdef".toCharArray();
                for (int i = 0; i < d.length; i++) {
                    hex[i * 2] = lut[(d[i] >>> 4) & 0xF];
                    hex[i * 2 + 1] = lut[d[i] & 0xF];
                }
                sha = new String(hex);
            }
        } catch (Throwable ignored) {
            sha = "";
        }
        urlSha.put(key, sha);
        return sha;
    }

    private static boolean allowed(String status, String mode) {
        if ("all".equals(mode)) return !"rejected".equals(status);
        if ("fixed".equals(mode)) return "proven".equals(status) || "fixed".equals(status);
        return "proven".equals(status);
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> asMap(Object o) {
        return o instanceof Map ? (Map<String, Object>) o : null;
    }

    private static String str(Object o) {
        return o instanceof String ? (String) o : null;
    }
}
