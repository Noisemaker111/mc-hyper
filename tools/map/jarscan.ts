// One mod jar (and every jar nested under META-INF/jarjar) -> its identity, class headers and finder candidates.
// Runs inside the scan workers and in the unit tests.
import { createHash } from "node:crypto";
import { zipEntries, parseClass, type ClassFile, type Entry } from "../lib/jar.ts";
import { findInJar, headerOf, type Candidate, type ClassHeader } from "./finders.ts";

export type JarIdentity = { sha256: string; file: string; nested: string | null; modId: string; version: string; loader: string };
export type JarResult = JarIdentity & {
  classes: number; methods: number; unreadable: number;
  headers: ClassHeader[];
  candidates: Candidate[];
  extLoopCalls: string[];
  errors: string[];
};

/** Mod id and version from the jar's own metadata: (neoforge.)mods.toml, fabric.mod.json, quilt.mod.json, mcmod.info, then the manifest. */
export function modIdentity(entries: Entry[], fallback: string): { modId: string; version: string; loader: string } {
  const get = (n: string) => { const e = entries.find((x) => x.name === n); try { return e ? e.read().toString("utf8") : undefined; } catch { return undefined; } };
  const manifest = get("META-INF/MANIFEST.MF") ?? "";
  const mf = (k: string) => manifest.match(new RegExp(`^${k}:\\s*(.+?)\\s*$`, "m"))?.[1];
  const jarVersion = mf("Implementation-Version") ?? mf("Bundle-Version");
  for (const [file, loader] of [["META-INF/neoforge.mods.toml", "neoforge"], ["META-INF/mods.toml", "forge"]] as const) {
    const t = get(file);
    if (!t) continue;
    const block = t.slice(Math.max(0, t.search(/^\s*\[\[mods\]\]/m)));
    const modId = block.match(/^\s*modId\s*=\s*["']([^"']+)["']/m)?.[1];
    let version = block.match(/^\s*version\s*=\s*["']([^"']+)["']/m)?.[1] ?? "";
    if (/\$\{file\.jarVersion\}/.test(version) || !version) version = jarVersion ?? version;
    if (modId) return { modId, version, loader };
  }
  for (const [file, loader] of [["fabric.mod.json", "fabric"], ["quilt.mod.json", "quilt"]] as const) {
    const t = get(file);
    if (!t) continue;
    try {
      const j = JSON.parse(t);
      const q = loader === "quilt" ? j.quilt_loader : j;
      if (q?.id) return { modId: String(q.id), version: String(q.version ?? jarVersion ?? ""), loader };
    } catch { /* malformed: fall through */ }
  }
  const info = get("mcmod.info");
  if (info) {
    try {
      const j = JSON.parse(info);
      const m = Array.isArray(j) ? j[0] : j?.modList?.[0];
      if (m?.modid) return { modId: String(m.modid), version: String(m.version ?? jarVersion ?? ""), loader: "forge-legacy" };
    } catch { /* fall through */ }
  }
  return { modId: mf("Automatic-Module-Name") ?? mf("Bundle-SymbolicName")?.split(";")[0] ?? fallback, version: jarVersion ?? "", loader: "library" };
}

export function scanJarBuffer(buf: Buffer, file: string, nested: string | null = null): JarResult[] {
  const sha256 = createHash("sha256").update(buf).digest("hex");
  const entries = zipEntries(buf);
  const base = (nested ?? file).split("/").pop()!.replace(/\.jar$/, "");
  const out: JarResult[] = [];
  const classes: ClassFile[] = [];
  let unreadable = 0;
  for (const e of entries) {
    if (e.name.startsWith("META-INF/jarjar/") && e.name.endsWith(".jar")) {
      try { out.push(...scanJarBuffer(e.read(), file, e.name)); } catch { unreadable++; }
      continue;
    }
    // multi-release copies and module descriptors are not what the server runs
    if (!e.name.endsWith(".class") || e.name.startsWith("META-INF/") || e.name.endsWith("module-info.class") || e.name.endsWith("package-info.class")) continue;
    try { classes.push(parseClass(e.read())); } catch { unreadable++; }
  }
  out.unshift(scanClasses(classes, { sha256, file, nested, ...modIdentity(entries, base) }, unreadable));
  return out;
}

/** The finders over one jar's parsed classes. */
export function scanClasses(classes: ClassFile[], id: JarIdentity, unreadable = 0): JarResult {
  const found = findInJar(classes);
  return {
    ...id,
    classes: classes.length, methods: found.methods, unreadable,
    headers: classes.map(headerOf),
    candidates: found.candidates,
    extLoopCalls: found.extLoopCalls,
    errors: found.errors.slice(0, 20),
  };
}
