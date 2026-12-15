// The corpus a scan settles its candidates against: every class of every scanned mod jar, the server's libraries
// (game and loader jars, read lazily) and the JDK's java.base (a .jmod, read lazily). Answers the questions a single
// jar cannot: is this owner a List, does the element override equals/hashCode, who declares this method, does any
// mod call it inside a loop.
import { readdirSync, readFileSync, statSync, existsSync } from "node:fs";
import { join, relative } from "node:path";
import { zipEntries, parseClass, type Entry, type ClassFile } from "../lib/jar.ts";
import { analyzeMethod } from "./bytecode.ts";
import { headerOf, collectionOp, isJdk, SHAPES, type Candidate, type ClassHeader, type FinderId } from "./finders.ts";
import type { JarIdentity, JarResult } from "./jarscan.ts";

type Where = { kind: "mod"; jar: JarIdentity } | { kind: "library"; file: string } | { kind: "jdk" };
type Known = ClassHeader & { where: Where; set?: Set<string> };
/** Whether a known class declares an instance method (the set is built the first time it is asked). */
const declares = (k: Known, nameDesc: string) => (k.set ??= new Set(k.methods.split("\n"))).has(nameDesc);

export type RowStatus = "found" | "measured" | "fixed" | "proven" | "rejected";

export type RowCost = {
  scenario: string;
  target: string;
  profile: string;
  ticks: number;
  intervalMs: number;
  samples: number;
  selfSamples: number;
  msPerTick: number;
  selfMsPerTick: number;
  pctMain: number;
  hotCallee?: string;
  measuredAt: string;
};

export type Row = {
  status: RowStatus;
  finder: FinderId;
  shape: string;
  jar: { sha256: string; file: string; nested: string | null; modId: string; version: string };
  where: { class: string; method: string; desc: string; pc: number; shapeHash: string };
  facts: Record<string, unknown>;
  score: number;
  cost?: RowCost;
  fix?: Record<string, unknown>;
  proof?: Record<string, unknown>;
};

type Safe = { ok: boolean; why: string };
export const MAX_SAFE_DEPTH = 3;

export class Corpus {
  /** F3 callees that are not repeat-safe, by the first reason */
  notSafe = new Map<string, number>();
  private known = new Map<string, Known>();
  private lazy = new Map<string, { entry: Entry; where: Where }>();
  private extLoopCalls = new Set<string>();
  libraryJars = 0;

  private modPaths = new Map<string, string>();
  private modClassEntries = new Map<string, Map<string, Entry> | null>();
  private bodies = new Map<string, ClassFile | null>();
  private safeCache = new Map<string, Safe>();

  /** Where a scanned mod file lives, so a method body from it can be read again when a row needs it. */
  setModPath(file: string, path: string) { this.modPaths.set(file, path); }

  private modEntries(jar: JarIdentity): Map<string, Entry> | null {
    let m = this.modClassEntries.get(jar.sha256);
    if (m !== undefined) return m;
    m = null;
    const p = this.modPaths.get(jar.file);
    try {
      if (p) {
        let entries = zipEntries(readFileSync(p));
        if (jar.nested) { const e = entries.find((x) => x.name === jar.nested); entries = e ? zipEntries(e.read()) : []; }
        m = new Map(entries.filter((e) => e.name.endsWith(".class")).map((e) => [e.name.slice(0, -6), e]));
      }
    } catch { m = null; }
    this.modClassEntries.set(jar.sha256, m);
    return m;
  }

  /** A class with its code, from a mod jar, a library or the JDK. */
  classFile(name: string): ClassFile | undefined {
    if (this.bodies.has(name)) return this.bodies.get(name) ?? undefined;
    let cf: ClassFile | null = null;
    try {
      const k = this.get(name);
      if (k?.where.kind === "mod") { const e = this.modEntries(k.where.jar)?.get(name); if (e) cf = parseClass(e.read()); }
      else { const l = this.lazy.get(name); if (l) cf = parseClass(l.entry.read()); }
    } catch { cf = null; }
    this.bodies.set(name, cf);
    return cf ?? undefined;
  }

  /**
   * Repeat-safe: calling the method twice in a row does what calling it once does, followed through its body and its
   * callees `MAX_SAFE_DEPTH` levels down (the game's and loader's code included). It fails on what makes a repeat count:
   * adding to or taking from a collection, storing a field from its own value (counters, cursors, stacks of
   * contexts), storing a new object, writing an array. Below the first level an abstract callee counts as safe;
   * the method itself must have a body.
   */
  repeatSafe(owner: string, nameDesc: string, depth = 0): Safe {
    const d = this.declarer(owner, nameDesc);
    if (!d) return depth ? { ok: true, why: "" } : { ok: false, why: `no body for ${owner}.${nameDesc}` };
    const key = `${d.name}.${nameDesc}`;
    const c = this.safeCache.get(key);
    if (c && (c.ok || depth === 0 || !c.why.startsWith("abstract"))) return c;
    this.safeCache.set(key, { ok: true, why: "" }); // recursion guard
    const res = this.checkSafe(d.name, nameDesc, depth);
    this.safeCache.set(key, res);
    return res;
  }

  private checkSafe(cls: string, nameDesc: string, depth: number): Safe {
    const short = `${cls.split("/").pop()}.${nameDesc.slice(0, nameDesc.indexOf("("))}`;
    const cf = this.classFile(cls);
    const m = cf?.methods.find((x) => x.name + x.desc === nameDesc);
    if (!cf || !m?.code) return depth ? { ok: true, why: "" } : { ok: false, why: `abstract or native ${short}: the runtime class decides` };
    let f;
    try { f = analyzeMethod(cf, m)!; } catch { return { ok: false, why: `${short} unreadable` }; }
    for (const i of f.invokes) {
      const op = collectionOp(i);
      if (op === "grow" || op === "take") return { ok: false, why: `${short} ${op === "grow" ? "adds to" : "takes from"} a collection (${i.owner.split("/").pop()}.${i.name})` };
    }
    for (const p of f.putFields) {
      const k = p.value.k;
      if (k.includes(`).${p.name}`) || /^(x@|inc@|new@)/.test(k)) return { ok: false, why: `${short} stores ${p.name} from ${/^new@/.test(k) ? "a new object" : "its own value"}` };
    }
    if (f.arrayStores.length) return { ok: false, why: `${short} writes an array` };
    if (depth >= MAX_SAFE_DEPTH) return { ok: true, why: "" };
    for (const i of f.invokes) {
      if (isJdk(i.owner) || i.name === "<init>") continue;
      const r = this.repeatSafe(i.owner, i.name + i.desc, depth + 1);
      if (!r.ok) return { ok: false, why: `${short} -> ${r.why}` };
    }
    return { ok: true, why: "" };
  }

  /** A scanned mod jar. `classes` hands its class files over directly (tests); otherwise they are re-read from disk when a row needs a body. */
  addJar(r: JarResult, classes?: Map<string, Entry>) {
    if (classes) this.modClassEntries.set(r.sha256, classes);
    for (const h of r.headers) if (!this.known.has(h.name)) this.known.set(h.name, { ...h, where: { kind: "mod", jar: r } });
    for (const c of r.extLoopCalls) this.extLoopCalls.add(c);
  }

  /** Every jar under a libraries folder (the game and loader jars), indexed by class name; parsed when asked. */
  addLibraries(dir: string) {
    const walk = (d: string): string[] => readdirSync(d, { withFileTypes: true }).flatMap((e) => e.isDirectory() ? walk(join(d, e.name)) : e.name.endsWith(".jar") ? [join(d, e.name)] : []);
    for (const f of walk(dir).sort()) {
      let entries: Entry[];
      try { entries = zipEntries(readFileSync(f)); } catch { continue; }
      this.libraryJars++;
      this.addLibraryEntries(entries, relative(dir, f));
    }
  }

  /** Class entries of one library (a game or loader jar), read when asked. */
  addLibraryEntries(entries: Entry[], label: string) {
    const where: Where = { kind: "library", file: label };
    for (const e of entries) if (e.name.endsWith(".class") && !e.name.startsWith("META-INF/")) {
      const n = e.name.slice(0, -6);
      if (!this.lazy.has(n)) this.lazy.set(n, { entry: e, where });
    }
  }

  /** java.base from a JDK's jmods folder. */
  addJdk(jdkHome: string) {
    const jmod = join(jdkHome, "jmods", "java.base.jmod");
    if (!existsSync(jmod)) return false;
    for (const e of zipEntries(readFileSync(jmod))) if (e.name.startsWith("classes/") && e.name.endsWith(".class")) {
      const n = e.name.slice(8, -6);
      if (!this.lazy.has(n)) this.lazy.set(n, { entry: e, where: { kind: "jdk" } });
    }
    return true;
  }

  get(name: string): Known | undefined {
    let k = this.known.get(name);
    if (k) return k;
    const l = this.lazy.get(name);
    if (!l) return undefined;
    try {
      const h = headerOf(parseClass(l.entry.read(), { code: false }));
      k = { ...h, where: l.where };
      this.known.set(name, k);
      return k;
    } catch { return undefined; }
  }

  /** The type and every supertype reachable through the known classes; `missing` lists the ones not found. */
  supers(name: string): { all: Set<string>; missing: string[] } {
    const all = new Set<string>(), missing: string[] = [];
    const work = [name];
    while (work.length) {
      const n = work.pop()!;
      if (all.has(n)) continue;
      all.add(n);
      const k = this.get(n);
      if (!k) { if (n !== "java/lang/Object") missing.push(n); continue; }
      if (k.super) work.push(k.super);
      work.push(...k.interfaces);
    }
    return { all, missing };
  }

  /** A List/Queue/Deque from java/util whose membership calls are a linear scan (and not a Set). */
  isLinear(type: string): boolean {
    const { all } = this.supers(type);
    if (all.has("java/util/Set") || all.has("java/util/Map")) return false;
    return all.has("java/util/List") || all.has("java/util/Queue") || all.has("java/util/Deque");
  }

  /** Whether a type's equals and hashCode are overridden, so a hash index agrees with the list's membership. */
  equalsHash(type: string | undefined): { verdict: string; equalsFrom?: string; hashCodeFrom?: string } {
    if (!type) return { verdict: "unknown:no-static-type" };
    if (type[0] === "[") return { verdict: "neither", equalsFrom: "java/lang/Object", hashCodeFrom: "java/lang/Object" };
    const first = this.get(type);
    if (!first) return { verdict: `unknown:${type} not found` };
    if (first.iface) return { verdict: "unknown:interface (the runtime class decides)" };
    let eq: string | undefined, hc: string | undefined;
    for (let n: string | null = type, d = 0; n && n !== "java/lang/Object" && d < 40; d++) {
      const k = this.get(n);
      if (!k) return { verdict: `unknown:${n} not found` };
      if (!eq && k.eq) eq = n;
      if (!hc && k.hc) hc = n;
      n = k.super;
    }
    const verdict = eq && hc ? "both" : !eq && !hc ? "neither" : eq ? "equals-only" : "hashCode-only";
    return { verdict, equalsFrom: eq ?? "java/lang/Object", hashCodeFrom: hc ?? "java/lang/Object" };
  }

  /** Who declares a method an invocation names: walk superclasses, then interfaces (defaults). */
  declarer(owner: string, nameDesc: string): Known | undefined {
    for (let n: string | null = owner, d = 0; n && d < 40; d++) {
      const k = this.get(n);
      if (!k) return undefined;
      if (declares(k, nameDesc)) return k;
      n = k.super;
    }
    for (const s of this.supers(owner).all) { const k = this.get(s); if (k && declares(k, nameDesc)) return k; }
    return undefined;
  }

  /** Loops elsewhere in the corpus that call this method through the class or one of its supertypes. */
  calledInLoop(cls: string, supers: string[], name: string, desc: string): string[] {
    const hits: string[] = [];
    const types = new Set<string>([cls]);
    for (const s of supers) for (const t of this.supers(s).all) types.add(t);
    for (const t of types) if (this.extLoopCalls.has(`${t}.${name}${desc}`)) hits.push(t);
    return hits;
  }

  whereText(k: Known | undefined): string {
    if (!k) return "unknown";
    return k.where.kind === "mod" ? `mod:${k.where.jar.modId}` : k.where.kind;
  }

  /** Candidate -> row, or null when a corpus-wide fact rules it out. */
  settle(jar: JarResult, c: Candidate): Row | null {
    const facts = { ...c.facts };
    const n = c.needs;
    if (n.linear) {
      const lin = n.linear.find((t) => this.isLinear(t));
      if (!lin) return null;
      facts.listType = lin;
    }
    if ("element" in facts || n.elem) {
      const eh = this.equalsHash(n.elem);
      facts.elementEquality = eh.verdict;
      if (eh.verdict === "equals-only" || eh.verdict === "hashCode-only") facts.fixBlocked = `${n.elem} overrides only ${eh.verdict === "equals-only" ? "equals" : "hashCode"}: a hash index would disagree with the list`;
    }
    if (n.perCall) {
      const hits = this.calledInLoop(n.perCall.class, n.perCall.supers, n.perCall.name, n.perCall.desc);
      if (!hits.length) return null;
      facts.calledInLoopThrough = hits.slice(0, 4);
    }
    if (n.callbacks) {
      const conf: string[] = [];
      for (const e of n.callbacks) {
        for (const s of e.supers) for (const t of this.supers(s).all) {
          const k = this.get(t);
          if (!k || (k.where.kind === "mod" && k.where.jar.sha256 === jar.sha256)) continue;
          if (declares(k, e.name + e.desc)) { conf.push(`${e.class}.${e.name}${e.desc} (overrides ${t}, ${this.whereText(k)})`); break; }
        }
      }
      if (!conf.length) return null;
      facts.entries = [...new Set(conf)].slice(0, 6);
    }
    if (n.callee) {
      const d = this.declarer(n.callee.owner, n.callee.name + n.callee.desc);
      const s = this.repeatSafe(n.callee.owner, n.callee.name + n.callee.desc);
      if (!s.ok) {
        const why = s.why.split(" -> ").pop()!;
        this.notSafe.set(why, (this.notSafe.get(why) ?? 0) + 1);
        return null;
      }
      facts.calleeDeclaredBy = d ? `${d.name} (${this.whereText(d)})` : "unknown";
      facts.repeatSafe = `to depth ${MAX_SAFE_DEPTH}`;
    }
    if (n.container) {
      const { all } = this.supers(n.container);
      if (all.has("java/lang/Iterable") || all.has("java/lang/CharSequence")) return null;
    }
    return {
      status: "found", finder: c.finder, shape: SHAPES[c.finder],
      jar: { sha256: jar.sha256, file: jar.file, nested: jar.nested, modId: jar.modId, version: jar.version },
      where: { class: c.class, method: c.method, desc: c.desc, pc: c.pc, shapeHash: c.shapeHash },
      facts, score: c.score,
    };
  }
}

/** The newest JDK under a folder of JDKs that ships jmods (java.base for equals/hashCode of JDK element types). */
export function jdkWithJmods(jdksDir: string): string | undefined {
  if (!existsSync(jdksDir)) return undefined;
  return readdirSync(jdksDir).map((d) => join(jdksDir, d)).filter((d) => { try { return statSync(d).isDirectory() && existsSync(join(d, "jmods", "java.base.jmod")); } catch { return false; } }).sort().pop();
}
