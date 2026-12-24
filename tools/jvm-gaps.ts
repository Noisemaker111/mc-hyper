/**
 * `bun tools/jvm-gaps.ts` — every JDK/JNI gap blood-jvm has against the real Minecraft targets, in one pass.
 *
 * Writes docs/jvm-gaps.md (read this) and docs/jvm-gaps.json (feed this to tools):
 *  - natives reachable from each target that blood-jvm has no host body for
 *  - host bodies that answer for JDK methods which ship real bytecode (delete them as that bytecode runs)
 *
 * Reachability is rapid type analysis over constant pools (game, libraries, mods) and bytecode (JDK).
 * It over-approximates calls and cannot see reflection by name.
 *
 * Reachability depends only on the game and JDK files, so it is cached per target under
 * ~/.cache/mc-hyper/jvm-gaps; after a blood-jvm edit a rerun only rereads the host dispatch.
 */
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync, renameSync, statSync } from "node:fs";
import { homedir, availableParallelism } from "node:os";
import { join, resolve } from "node:path";
import { isMainThread, parentPort, Worker } from "node:worker_threads";
import { ACC_ABSTRACT, ACC_NATIVE, type Klass, type Method, parseClass, walkCode, zipEntries } from "./lib/jvm-gaps-class";
import { hostBodies, matcher, type Rule } from "./lib/jvm-gaps-host";
import type { Trace } from "./jvm-record";

interface Jar {
  refs: string; // "owner name desc" lines: every field and method the jar's constant pools name
  natives: string[];
  hierarchy: [string, string[]][];
  classes: number;
}

function scanJar(buf: Buffer, out: { refs: Set<string>; natives: string[]; hierarchy: [string, string[]][]; classes: number }) {
  for (const e of zipEntries(buf)) {
    if (e.name.endsWith(".jar")) scanJar(e.data(), out);
    else if (e.name.endsWith(".class") && !e.name.endsWith("module-info.class")) {
      const k = parseClass(e.data());
      out.classes++;
      out.hierarchy.push([k.name, [k.super, ...k.interfaces].filter(Boolean)]);
      for (const m of k.methods) if (m.flags & ACC_NATIVE) out.natives.push(`${k.name} ${m.name} ${m.desc}`);
      for (const c of k.cp) {
        if (!Array.isArray(c) || c[0] < 9 || c[0] > 11) continue;
        const owner = k.cp[k.cp[c[1]][1]];
        const nat = k.cp[c[2]];
        out.refs.add(`${owner} ${k.cp[nat[1]]} ${k.cp[nat[2]]}`);
      }
    }
  }
}

if (!isMainThread) {
  parentPort!.on("message", (job: { jar: string } | { target: Target; keys: string[] }) => {
    try {
      if ("jar" in job) {
        const out = { refs: new Set<string>(), natives: [] as string[], hierarchy: [] as [string, string[]][], classes: 0 };
        scanJar(readFileSync(job.jar), out);
        parentPort!.postMessage({ result: { ...out, refs: [...out.refs].join("\n") } satisfies Jar });
      } else {
        parentPort!.postMessage({ result: analyze(job.target, job.keys.map((k) => JSON.parse(readFileSync(k, "utf8")) as Jar)) });
      }
    } catch (error) {
      parentPort!.postMessage({ error: String((error as Error).stack ?? error) });
    }
  });
}

// ── targets ────────────────────────────────────────────────────────────────

interface Target { id: string; jdk: number; jars: string[]; home?: string }

const MMT = process.env.MMT_HOME ?? join(homedir(), ".mmt");
const CACHE = join(homedir(), ".cache/mc-hyper/jvm-gaps");

function need(path: string): string {
  if (!existsSync(path)) throw new Error(`jvm-gaps: missing real target ${path} (install it with mmt; nothing is substituted)`);
  return path;
}

function jarsUnder(dir: string): string[] {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { recursive: true, encoding: "utf8" }).filter((f) => f.endsWith(".jar")).map((f) => join(dir, f)).sort();
}

function world(prefix: string): string {
  const root = need(join(MMT, "mc-hyper/worlds"));
  const found = readdirSync(root).filter((d) => d.startsWith(prefix) && existsSync(join(root, d, "READY")));
  if (!found.length) throw new Error(`jvm-gaps: no READY world ${prefix}* under ${root}`);
  return join(root, found.sort((a, b) => statSync(join(root, b)).mtimeMs - statSync(join(root, a)).mtimeMs)[0]);
}

function client(version: string, jar: string): string[] {
  const info = JSON.parse(readFileSync(need(join(MMT, `client/versions/${version}.json`)), "utf8"));
  const libs: string[] = [];
  for (const l of info.libraries) {
    const path: string | undefined = l.downloads?.artifact?.path;
    const linux = !l.rules || l.rules.some((r: any) => r.action === "allow" && (!r.os || r.os.name === "linux"));
    if (path && linux && !/natives-(windows|macos)|-(osx|windows)-/.test(path)) libs.push(need(join(MMT, "client/libraries", path)));
  }
  return [need(jar), ...libs];
}

function targets(): Target[] {
  const server = (id: string, jdk: number, dir: string, extra: string[] = []): Target => {
    const jars = [...extra, ...["libraries", "mods", "versions"].flatMap((d) => jarsUnder(join(dir, d)))];
    if (!jars.length) throw new Error(`jvm-gaps: no jars under ${dir}`);
    return { id, jdk, jars };
  };
  const fabric = need(join(MMT, "packs/loaders/fabric-server-1.21.1"));
  return [
    server("vanilla-1.21.1", 21, world("vanilla-1.21.1-")),
    server("fabric-1.21.1", 21, fabric, [need(join(fabric, "server.jar")), need(join(fabric, "fabric-server-launch.jar"))]),
    server("forge-1.20.1", 17, world("forge-1.20.1-")),
    server("atm10-8.7", 21, need(join(MMT, "packs/atm10-8.7/server"))),
    { id: "client-1.21.1", jdk: 21, jars: client("1.21.1", join(MMT, "mappings/client-1.21.1.jar")) },
    { id: "client-26.3", jdk: 25, jars: client("26.3", join(MMT, "minecraft/26.3/client.jar")) },
  ];
}

/** Runs `jobs` on one worker per core, each result landing in its own cache file. */
async function pool(jobs: { message: object; save: string; label: string }[]): Promise<void> {
  const todo = [...jobs];
  await Promise.all(Array.from({ length: Math.min(availableParallelism(), todo.length) }, () => new Promise<void>((done, fail) => {
    const w = new Worker(import.meta.filename);
    let job: (typeof jobs)[number] | undefined;
    const next = () => {
      job = todo.shift();
      if (job) w.postMessage(job.message);
      else void w.terminate().then(() => done());
    };
    w.on("message", (m: { result?: object; error?: string }) => {
      if (m.error) return fail(new Error(`jvm-gaps: ${job!.label}: ${m.error}`));
      writeFileSync(`${job!.save}.part`, JSON.stringify(m.result));
      renameSync(`${job!.save}.part`, job!.save);
      next();
    });
    w.on("error", fail);
    next();
  })));
}

/** One cached analysis per target; only targets (and jars) that changed are redone. */
async function analyses(all: Target[]): Promise<Analysis[]> {
  mkdirSync(CACHE, { recursive: true });
  const scanner = [import.meta.filename, join(import.meta.dirname, "lib/jvm-gaps-class.ts")].map((f) => readFileSync(f, "utf8")).join();
  const file = (kind: string, id: string) => join(CACHE, `${kind}-${Bun.hash(`${scanner}\n${id}`).toString(36)}.json`);
  const jarKey = (p: string) => {
    const s = statSync(p);
    return file("jar", `${p} ${s.size} ${s.mtimeMs}`);
  };
  const work = all.map((target) => {
    const keys = target.jars.map(jarKey);
    return { target, keys, save: file(`target-${target.id}`, `${target.jdk} ${target.home ?? ""} ${keys.join()}`) };
  });
  const stale = work.filter((w) => !existsSync(w.save));
  const jars = new Map(stale.flatMap((w) => w.target.jars.map((jar, i) => [w.keys[i], jar] as const)));
  await pool([...jars].filter(([save]) => !existsSync(save)).sort((a, b) => statSync(b[1]).size - statSync(a[1]).size)
    .map(([save, jar]) => ({ message: { jar }, save, label: jar })));
  // JDK 25 is unpacked once, before workers would race to do it.
  for (const feature of new Set(stale.map((w) => w.target.jdk))) if (feature >= 25) new Jdk(feature);
  await pool(stale.map((w) => ({ message: { target: w.target, keys: w.keys }, save: w.save, label: w.target.id })));
  return work.map((w) => JSON.parse(readFileSync(w.save, "utf8")));
}

// ── JDK class library ──────────────────────────────────────────────────────

class Jdk {
  private index = new Map<string, () => Buffer>();
  private parsed = new Map<string, Klass | null>();
  private supers = new Map<string, string[]>();

  constructor(public feature: number, home = join(MMT, `jdks/temurin-${feature}-linux-x64`)) {
    const jmods = join(home, "jmods");
    if (existsSync(jmods)) {
      for (const f of readdirSync(jmods).filter((f) => f.endsWith(".jmod"))) {
        for (const e of zipEntries(readFileSync(join(jmods, f)))) {
          if (e.name.startsWith("classes/") && e.name.endsWith(".class")) this.index.set(e.name.slice(8, -6), e.data);
        }
      }
    } else {
      // JDK 25+ ships only the runtime image; the JDK's own `jimage` unpacks it once.
      const dir = join(CACHE, `jdk-${feature}`);
      if (!existsSync(join(dir, "java.base"))) {
        const run = Bun.spawnSync([need(join(home, "bin/jimage")), "extract", "--dir", dir, join(home, "lib/modules")]);
        if (run.exitCode !== 0) throw new Error(`jvm-gaps: jimage extract failed: ${run.stderr}`);
      }
      for (const module of readdirSync(dir)) {
        for (const f of readdirSync(join(dir, module), { recursive: true, encoding: "utf8" })) {
          if (f.endsWith(".class")) this.index.set(f.slice(0, -6), () => readFileSync(join(dir, module, f)));
        }
      }
    }
    if (!this.index.has("java/lang/Object")) throw new Error(`jvm-gaps: no java/lang/Object in ${home}`);
  }

  has(name: string) { return this.index.has(name); }

  get(name: string): Klass | null {
    let k = this.parsed.get(name);
    if (k === undefined) {
      const read = this.index.get(name);
      k = read ? parseClass(read()) : null;
      this.parsed.set(name, k);
    }
    return k;
  }

  /** The class and everything it extends or implements, superclass chain first. */
  lineage(name: string): string[] {
    let out = this.supers.get(name);
    if (out) return out;
    const seen = new Set<string>();
    for (let c = name; c && !seen.has(c); c = this.get(c)?.super ?? "") seen.add(c);
    for (const c of seen) for (const i of this.get(c)?.interfaces ?? []) seen.add(i);
    out = [...seen];
    this.supers.set(name, out);
    return out;
  }

  private tables = new Map<string, Map<string, Method>>();
  private resolved = new Map<string, [Klass, Method] | null>();

  private declared(c: string): Map<string, Method> {
    let t = this.tables.get(c);
    if (!t) {
      t = new Map();
      const polymorphicOwner = /invoke\/(Method|Var)Handle$/.test(c);
      for (const m of this.get(c)?.methods ?? []) {
        t.set(m.name + m.desc, m);
        // Signature-polymorphic natives answer any descriptor.
        if (polymorphicOwner && m.flags & ACC_NATIVE && m.desc.startsWith("([Ljava/lang/Object;)")) t.set(m.name, m);
      }
      this.tables.set(c, t);
    }
    return t;
  }

  resolve(owner: string, name: string, desc: string): [Klass, Method] | undefined {
    const key = `${owner} ${name}${desc}`;
    let out = this.resolved.get(key);
    if (out === undefined) {
      out = null;
      for (const c of this.lineage(owner)) {
        const t = this.declared(c);
        const m = t.get(name + desc) ?? t.get(name);
        if (!m) continue;
        if (!(m.flags & ACC_ABSTRACT)) { out = [this.get(c)!, m]; break; }
        out ??= [this.get(c)!, m];
      }
      this.resolved.set(key, out);
    }
    return out ?? undefined;
  }
}

/** Methods the VM itself starts before any application code runs (HotSpot `create_vm`). */
const VM_ROOTS = [
  "java/lang/System initPhase1 ()V",
  "java/lang/System initPhase2 (ZZ)I",
  "java/lang/System initPhase3 ()V",
  "java/lang/Thread run ()V",
  "java/lang/ClassLoader getSystemClassLoader ()Ljava/lang/ClassLoader;",
  "java/lang/Shutdown shutdown ()V",
];
const VM_ALLOCATES = ["java/lang/String", "java/lang/Class", "java/lang/Thread", "java/lang/ThreadGroup", "java/lang/Module"];

/** method key -> the key (or application reference) that first reached it */
function reach(jdk: Jdk, roots: Iterable<string>): Map<string, string> {
  const from = new Map<string, string>();
  const queue: [string, Klass, Method][] = [];
  const touched = new Set<string>();
  const made = new Set<string>();
  const subtypes = new Map<string, string[]>();
  const virtuals = new Map<string, Set<string>>();
  const call = (owner: string, name: string, desc: string, why: string) => {
    const hit = jdk.resolve(owner, name, desc);
    if (!hit) return;
    const key = `${hit[0].name} ${hit[1].name} ${hit[1].desc}`;
    if (from.has(key)) return;
    from.set(key, why);
    queue.push([key, ...hit]);
  };
  const touch = (name: string, why: string) => {
    if (touched.has(name)) return;
    for (const c of jdk.lineage(name)) {
      if (!touched.has(c)) { touched.add(c); call(c, "<clinit>", "()V", why); }
    }
  };
  const allocate = (name: string, why: string) => {
    if (made.has(name) || !jdk.has(name)) return;
    made.add(name);
    touch(name, why);
    for (const s of jdk.lineage(name)) {
      (subtypes.get(s) ?? subtypes.set(s, []).get(s)!).push(name);
      for (const sel of virtuals.get(s) ?? []) { const [n, d] = sel.split(" "); call(name, n, d, why); }
    }
  };
  const virtual = (owner: string, name: string, desc: string, why: string) => {
    const sel = `${name} ${desc}`;
    let set = virtuals.get(owner);
    if (!set) virtuals.set(owner, (set = new Set()));
    if (set.has(sel)) return;
    // A name the owner neither declares nor inherits is an application member, not a JDK one.
    if (!jdk.resolve(owner, name, desc)) return;
    set.add(sel);
    call(owner, name, desc, why);
    for (const c of subtypes.get(owner) ?? []) call(c, name, desc, why);
  };
  const member = (k: Klass, index: number): [string, string, string] => {
    const [, cls, nat] = k.cp[index];
    return [k.cp[k.cp[cls][1]], k.cp[k.cp[nat][1]], k.cp[k.cp[nat][2]]];
  };
  const invoke = (kind: "virtual" | "direct", owner: string, name: string, desc: string, why: string) => {
    if (owner.startsWith("[")) owner = "java/lang/Object";
    if (name === "<init>") allocate(owner, why);
    else touch(owner, why);
    if (kind === "virtual") virtual(owner, name, desc, why);
    else call(owner, name, desc, why);
  };

  for (const name of VM_ALLOCATES) allocate(name, "vm");
  for (const r of VM_ROOTS) { const [o, n, d] = r.split(" "); invoke("direct", o, n, d, "vm"); }
  for (const r of roots) { const [o, n, d] = r.split(" "); if (d.startsWith("(")) invoke("virtual", o, n, d, "app"); else touch(o, "app"); }

  // Breadth first, so the recorded path to each method is a shortest one.
  for (let next = 0; next < queue.length; next++) {
    const [key, k, m] = queue[next];
    if (!m.code) continue;
    walkCode(m.code, (op, index) => {
      if (op === 0xbb) allocate(k.cp[k.cp[index][1]], key);
      else if (op === 0xb6 || op === 0xb9) invoke("virtual", ...member(k, index), key);
      else if (op === 0xb7 || op === 0xb8) invoke("direct", ...member(k, index), key);
      else if (op === 0xb2 || op === 0xb3) touch(member(k, index)[0], key);
      else if (op === 0xba) {
        const [, entry] = k.cp[index];
        for (const arg of k.bsm[entry]) {
          const c = k.cp[arg];
          if (c?.[0] !== 15) continue;
          const [, kind, ref] = c;
          if (kind <= 4) touch(member(k, ref)[0], key);
          else invoke(kind === 5 || kind === 9 ? "virtual" : "direct", ...member(k, ref), key);
        }
      }
    });
  }
  return from;
}

interface Analysis {
  id: string; jdk: number; jars: number; classes: number;
  /** JDK method keys reachable from this target */
  reached: string[];
  /** every reachable native: [method key, how it is reached, declared by the JDK] */
  natives: [string, string, boolean][];
}

function analyze(t: Target, parts: Jar[]): Analysis {
  const jdk = new Jdk(t.jdk, t.home);
  const supers = new Map<string, string[]>();
  for (const j of parts) for (const [c, s] of j.hierarchy) if (!supers.has(c)) supers.set(c, s);
  const refs = new Set<string>();
  for (const j of parts) for (const r of j.refs.split("\n")) if (r) refs.add(r);
  // A JDK member may be named through an application subclass of its owner (never java/lang/Object:
  // every class has it, and Object's members are rooted by their direct references).
  const jdkAbove = new Map<string, string[]>();
  const above = (c: string): string[] => {
    let out = jdkAbove.get(c);
    if (!out) {
      jdkAbove.set(c, (out = []));
      for (const s of supers.get(c) ?? []) {
        if (s === "java/lang/Object") continue;
        for (const a of jdk.has(s) ? [s] : above(s)) if (!out.includes(a)) out.push(a);
      }
    }
    return out;
  };
  const roots = new Set<string>();
  for (const r of refs) {
    const cut = r.indexOf(" ");
    const owner = r.slice(0, cut);
    if (jdk.has(owner)) { roots.add(r); continue; }
    const jdkSupers = above(owner);
    if (!jdkSupers.length) continue;
    const [name, desc] = r.slice(cut + 1).split(" ");
    for (const s of jdkSupers) if (desc.startsWith("(") && jdk.resolve(s, name, desc)) roots.add(s + r.slice(cut));
  }
  const from = reach(jdk, roots);

  const natives: Analysis["natives"] = [];
  for (const key of from.keys()) {
    const [o, n, d] = key.split(" ");
    if (jdk.resolve(o, n, d)![1].flags & ACC_NATIVE) natives.push([key, path(from, key), true]);
  }
  const declared = new Set(parts.flatMap((j) => j.natives));
  for (const key of declared) if (refs.has(key)) natives.push([key, "JNI declared and called by the application's own jars", false]);
  return { id: t.id, jdk: t.jdk, jars: t.jars.length, classes: parts.reduce((s, j) => s + j.classes, 0), reached: [...from.keys()], natives };
}

// ── report ─────────────────────────────────────────────────────────────────

/** What `tools/jvm-record.ts` saw a real HotSpot boot of this target call, against this checkout's host. */
interface Observed {
  target: string;
  java: string;
  called: number;
  /** called, with no host body here, in the order HotSpot first called them */
  missing: { method: string; library: string; calls: number; reachedStatically: boolean; sample: string }[];
  /** called at run time though the static scan never reached them */
  unseenByScan: string[];
}

function observed(root: string, implemented: (o: string, n: string, d: string) => unknown, targets: { id: string; reached: Set<string> }[]): Observed[] {
  const dir = join(root, "docs/jvm-trace");
  if (!existsSync(dir)) return [];
  return readdirSync(dir).filter((f) => f.endsWith(".json")).sort().map((f) => {
    const trace: Trace = JSON.parse(readFileSync(join(dir, f), "utf8"));
    const target = targets.find((t) => t.id === trace.target);
    if (!target) throw new Error(`jvm-gaps: docs/jvm-trace/${f} is for ${trace.target}, which is not a target`);
    const out: Observed = { target: trace.target, java: trace.java, called: trace.called.length, missing: [], unseenByScan: [] };
    for (const c of trace.called) {
      const [o, n, d] = c.method.split(" ");
      const seen = target.reached.has(c.method);
      if (!seen) out.unseenByScan.push(c.method);
      if (implemented(o, n, d)) continue;
      const s = c.samples[0];
      const sample = s ? `(${s.in.map((v) => JSON.stringify(v)).join(", ")})${s.out === undefined ? "" : ` -> ${JSON.stringify(s.out)}`}` : "";
      out.missing.push({ method: c.method, library: c.library, calls: c.calls, reachedStatically: seen, sample });
    }
    return out;
  });
}

interface Native { method: string; jdk: boolean; targets: string[]; via: string }
interface StandIn { method: string; kind: "delete" | "intrinsic" | "interface" | "game" | "missing-in-jdk"; reachedBy: string[]; at: string }

function path(from: Map<string, string>, key: string): string {
  const hops = [key];
  for (let k = from.get(key); k && hops.length < 6; k = from.get(k)) {
    hops.push(k);
    if (k === "app" || k === "vm") break;
  }
  return hops.reverse().map((h) => h.split(" ").slice(0, 2).join(".")).join(" > ");
}

/**
 * `bun tools/jvm-gaps.ts windows <JDK 21 home> <game dir>`: the Windows JDK has its own file, process and
 * network natives, so it is scanned against the installed client there and written to its own list.
 */
async function windows(home: string, game: string, implemented: (o: string, n: string, d: string) => unknown, out: string) {
  const jars = [need(join(game, "client.jar")), ...jarsUnder(join(game, "libraries"))];
  const [a] = await analyses([{ id: "client-1.21.1-windows", jdk: 21, jars, home }]);
  const missing = a.natives.filter(([key, , jdk]) => jdk && !implemented(...(key.split(" ") as [string, string, string])));
  const lines = missing.map(([key]) => key).sort();
  writeFileSync(out, `# Windows JDK natives with no host body (${lines.length} of ${a.natives.filter((n) => n[2]).length} reachable)\n\n` +
    "Generated by `bun tools/jvm-gaps.ts windows <JDK 21 home> <game dir>`. Do not edit.\n\n" + lines.map((l) => `- \`${l}\``).join("\n") + "\n");
  console.log(`windows: ${lines.length} missing JDK natives -> ${out}`);
}

async function main() {
  const started = performance.now();
  const root = resolve(import.meta.dirname, "..");
  const jvm = join(root, "blood-jvm");
  const sources = readdirSync(jvm, { recursive: true, encoding: "utf8" })
    .filter((f) => /[^/]\.blood$/.test(f) && !f.startsWith(".blood/") && !f.endsWith("_tests.blood"))
    .sort()
    .map((f) => ({ file: f, text: readFileSync(join(jvm, f), "utf8") }));
  const host = hostBodies(sources);
  const implemented = matcher(host.methods);
  if (!implemented("java/lang/Object", "<init>", "()V")) throw new Error("jvm-gaps: the host dispatch in blood-jvm changed shape; fix tools/lib/jvm-gaps-host.ts");

  const mark = (s: string) => process.env.GAPS_TIMING && console.error(`${((performance.now() - started) / 1000).toFixed(1)}s ${s}`);
  mark("host");
  if (process.argv[2] === "windows") {
    const [home, game] = process.argv.slice(3);
    if (!home || !game) throw new Error("jvm-gaps windows <JDK 21 home> <game dir with client.jar and libraries/>");
    return windows(home, game, implemented, join(root, "docs/jvm-gaps-windows.md"));
  }
  const natives = new Map<string, Native>();
  const bound = new Set<string>();
  const reached = new Map<string, Set<string>>();
  const summary: { id: string; jdk: number; jars: number; classes: number; jdkMethods: number; natives: number; missing: number }[] = [];

  const scanned: { id: string; reached: Set<string> }[] = [];
  for (const t of await analyses(targets())) {
    // What the scan can say a target calls: every native it reached, and the JDK methods around them.
    scanned.push({ id: t.id, reached: new Set([...t.reached, ...t.natives.map(([key]) => key)]) });
    for (const key of t.reached) (reached.get(key) ?? reached.set(key, new Set()).get(key)!).add(t.id);
    let missing = 0;
    for (const [key, via, declaredByJdk] of t.natives) {
      const [o, n, d] = key.split(" ");
      if (implemented(o, n, d)) { bound.add(key); continue; }
      missing++;
      const entry = natives.get(key) ?? natives.set(key, { method: key, jdk: declaredByJdk, targets: [], via }).get(key)!;
      entry.targets.push(t.id);
    }
    summary.push({ id: t.id, jdk: t.jdk, jars: t.jars, classes: t.classes, jdkMethods: t.reached.length, natives: t.natives.length, missing });
  }

  // Host bodies that answer for methods which have real bytecode.
  const jdk = new Jdk(21);
  const standIns = new Map<string, StandIn>();
  const add = (method: string, kind: StandIn["kind"], rule: Rule) =>
    standIns.get(method) ?? standIns.set(method, { method, kind, reachedBy: [...(reached.get(method) ?? [])], at: `${rule.file}:${rule.line}` }).get(method)!;
  for (const rule of host.methods) {
    const value = (v: "owner" | "name" | "desc") => rule.atoms.find((a) => a.v === v && !a.prefix)?.lit;
    const [owner, name, desc] = [value("owner"), value("name"), value("desc")];
    if (!owner) continue;
    const label = `${owner} ${name ?? "*"} ${desc ?? "*"}`;
    if (!jdk.has(owner)) { add(label, /^(java|javax|jdk|sun)\//.test(owner) ? "missing-in-jdk" : "game", rule); continue; }
    const fits = (m: Method) => (!name || m.name === name) && rule.atoms.every((a) => a.v !== "desc" || (a.prefix ? m.desc.startsWith(a.lit) : m.desc === a.lit));
    let found = false;
    // Declared here, else the nearest inherited declaration.
    for (const c of jdk.lineage(owner)) {
      for (const m of jdk.get(c)?.methods.filter(fits) ?? []) {
        found = true;
        if (m.flags & ACC_NATIVE || m.name === "<clinit>") continue;
        add(`${c} ${m.name} ${m.desc}`, m.flags & ACC_ABSTRACT ? "interface" : m.intrinsic ? "intrinsic" : "delete", rule);
      }
      if (found) break;
    }
    if (!found) add(label, "missing-in-jdk", rule);
  }

  const missing = [...natives.values()].sort((a, b) => b.targets.length - a.targets.length || a.method.localeCompare(b.method));
  const stand = [...standIns.values()].sort((a, b) => a.method.localeCompare(b.method));
  const seconds = ((performance.now() - started) / 1000).toFixed(1);
  const fields = host.fields.map((r) => r.atoms.map((a) => a.lit).join(" "));
  const report = { observed: observed(root, implemented, scanned), targets: summary, missingNatives: missing, boundNatives: [...bound].sort(), standIns: stand, standInFields: [...new Set(fields)].sort() };
  mkdirSync(join(root, "docs"), { recursive: true });
  writeFileSync(join(root, "docs/jvm-gaps.json"), JSON.stringify(report, null, 1) + "\n");
  writeFileSync(join(root, "docs/jvm-gaps.md"), markdown(report));
  console.log(summary.map((s) => `${s.id}: ${s.classes} classes, ${s.natives} natives reachable, ${s.missing} missing`).join("\n"));
  console.log(`total: ${missing.length} missing natives, ${stand.filter((s) => s.kind === "delete").length} JDK stand-ins to delete | ${seconds}s -> docs/jvm-gaps.md`);
}

function markdown(r: { observed: Observed[]; targets: any[]; missingNatives: Native[]; boundNatives: string[]; standIns: StandIn[]; standInFields: string[] }): string {
  const byClass = <T>(items: T[], method: (t: T) => string) => {
    const groups = new Map<string, T[]>();
    for (const item of items) {
      const c = method(item).split(" ")[0];
      (groups.get(c) ?? groups.set(c, []).get(c)!).push(item);
    }
    return [...groups].sort((a, b) => b[1].length - a[1].length || a[0].localeCompare(b[0]));
  };
  const names = (items: { method: string }[]) => [...new Set(items.map((i) => i.method.split(" ")[1]))].join(", ");
  const of = (kind: StandIn["kind"]) => r.standIns.filter((s) => s.kind === kind);
  const lines = [
    "# blood-jvm gaps",
    "",
    "Generated by `bun tools/jvm-gaps.ts` from the installed game, loader, mod and JDK files. Do not edit; rerun it.",
    "Exact signatures and one call path per gap are in `jvm-gaps.json`.",
    "Calls are over-approximated (rapid type analysis); methods reached only by reflection are not seen.",
    "A native can be missing because a host body answers its Java caller today: deleting that stand-in needs the native.",
    "blood-client-runtime's own LWJGL and file boundary is not counted until it moves into blood-jvm.",
    "",
    "| target | JDK | jars | classes | JDK methods reachable | natives reachable | missing |",
    "|---|---|---:|---:|---:|---:|---:|",
    ...r.targets.map((t) => `| ${t.id} | ${t.jdk} | ${t.jars} | ${t.classes} | ${t.jdkMethods} | ${t.natives} | ${t.missing} |`),
    "",
    ...r.observed.flatMap((o) => [
      `## Do these first: ${o.target} really calls them (${o.missing.length} of ${o.called} called)`,
      "",
      `Recorded from a real HotSpot ${o.java} boot by \`bun tools/jvm-record.ts ${o.target}\`, in first-call order, with the first call's`,
      "arguments and result (object arguments show only whether there was one). More samples: `jvm-trace/`.",
      ...(o.unseenByScan.length ? [`The static scan never reached ${o.unseenByScan.length} of the calls: ${o.unseenByScan.map((m) => `\`${m.split(" ").slice(0, 2).join(".")}\``).join(", ")}.`] : []),
      "",
      ...o.missing.map((m, i) => `${i + 1}. \`${m.method}\` ×${m.calls} ${m.library.replace(/_?x86_64\d+\.so.*|\d+\.tmp.*/, "")} \`${m.sample}\``),
      "",
    ]),
    `## Missing natives (${r.missingNatives.length})`,
    "",
  ];
  const jdkMissing = r.missingNatives.filter((n) => n.jdk);
  const jni = r.missingNatives.filter((n) => !n.jdk);
  lines.push(`### JDK (${jdkMissing.length})`, "");
  for (const [c, items] of byClass(jdkMissing, (n) => n.method)) lines.push(`- \`${c}\` (${items.length}): ${names(items)}`);
  lines.push("", `### Application JNI: LWJGL, Netty, JNA and friends (${jni.length})`, "");
  for (const [c, items] of byClass(jni, (n) => n.method)) lines.push(`- \`${c}\`: ${items.length}`);
  lines.push("", `## Delete: host bodies for JDK methods that have real bytecode (${of("delete").length})`, "");
  for (const [c, items] of byClass(of("delete"), (s) => s.method)) lines.push(`- \`${c}\` (${items.length}): ${names(items)}`);
  lines.push("", `## Host objects standing in behind interface/abstract methods (${of("interface").length})`, "Go when the class that implements them runs from the JDK.", "");
  for (const [c, items] of byClass(of("interface"), (s) => s.method)) lines.push(`- \`${c}\` (${items.length}): ${names(items)}`);
  lines.push("", `## Stand-ins for game and library classes (${of("game").length})`, "The real class is in the jars; all of these go.", "");
  for (const [c, items] of byClass(of("game"), (s) => s.method)) lines.push(`- \`${c}\` (${items.length}): ${names(items)}`);
  lines.push("", `## Host bodies for methods JDK 21 does not have (${of("missing-in-jdk").length})`, "");
  for (const [c, items] of byClass(of("missing-in-jdk"), (s) => s.method)) lines.push(`- \`${c}\` (${items.length}): ${names(items)}`);
  lines.push("", `## Kept: HotSpot intrinsics the VM may also replace (${of("intrinsic").length})`, "Each must match the bytecode bit for bit.", "");
  for (const [c, items] of byClass(of("intrinsic"), (s) => s.method)) lines.push(`- \`${c}\` (${items.length}): ${names(items)}`);
  lines.push("", `## Static field stand-ins (${r.standInFields.length})`, "", ...r.standInFields.map((f) => `- \`${f}\``), "");
  return lines.join("\n");
}

if (isMainThread && import.meta.main) await main();
