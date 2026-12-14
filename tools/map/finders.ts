// Server map finders F1-F4 (docs/server-map.md "Finders"). Everything here is structural: JDK collection calls,
// loops, value provenance and the jar's own call graph. No mod, package or class name appears in the logic
// (rejected-fixes #7). Per jar, `findInJar` emits candidates; facts that need classes from other jars (is this owner
// a List? does the element type override equals/hashCode? does another mod call this method in a loop? does a
// supertype from outside the jar declare this callback?) are listed in `needs` and settled in corpus.ts against the
// whole corpus, its libraries and the JDK.
import { type ClassFile, type MethodInfo, type Ref, ACC_PRIVATE, ACC_STATIC, ACC_ABSTRACT, ACC_INTERFACE, ACC_SYNTHETIC, internalOf } from "../lib/jar.ts";
import { analyzeMethod, shapeHash, invariantIn, prescan, type PreCall, type MethodFacts, type Invoke, type Loop, type V } from "./bytecode.ts";

export const SHAPES = {
  F1: "linear-membership-in-loop",
  F2: "whole-network-walk-per-change",
  F3: "notify-per-member",
  F4: "full-slot-scan-per-attempt",
} as const;
export type FinderId = keyof typeof SHAPES;

type MethodKey = { class: string; supers: string[]; name: string; desc: string };
/** What a candidate still needs from the corpus before it becomes a row. */
export type Needs = {
  /** at least one of these types must be a java/util List/Deque/Queue and not a Set: the membership call is linear */
  linear?: string[];
  /** element type whose equals/hashCode overrides the row reports */
  elem?: string;
  /** the row only stands if some loop elsewhere in the corpus calls this method through one of its supertypes */
  perCall?: MethodKey;
  /** F2: at least one of these must override a method declared by a supertype from outside the jar (a platform or library callback) */
  callbacks?: MethodKey[];
  /** F3: the called method, which must be repeat-safe wherever it is declared (the platform, another mod, this jar) */
  callee?: Ref;
  /** F4: the container must not be a java/util Collection or a CharSequence (those are list walks, not slots) */
  container?: string;
};
export type Candidate = {
  finder: FinderId;
  class: string; method: string; desc: string; pc: number; shapeHash: string;
  facts: Record<string, unknown>;
  score: number;
  needs: Needs;
};
export type ClassHeader = { name: string; super: string | null; interfaces: string[]; eq: boolean; hc: boolean; iface: boolean;
  /** instance methods it declares, as `name+desc` lines (one string: cheap to pass between threads) */
  methods: string;
};

// ---- JDK vocabulary (java/util only) ----
const MEMBER = new Set(["contains(Ljava/lang/Object;)Z", "indexOf(Ljava/lang/Object;)I", "lastIndexOf(Ljava/lang/Object;)I", "remove(Ljava/lang/Object;)Z", "removeFirstOccurrence(Ljava/lang/Object;)Z", "removeLastOccurrence(Ljava/lang/Object;)Z"]);
const MEMBER_NAMES = new Set([...MEMBER].map((s) => s.slice(0, s.indexOf("("))));
const GROW = new Set(["add", "addFirst", "addLast", "offer", "offerFirst", "offerLast", "push", "addAll"]);
const TAKE = new Set(["poll", "pollFirst", "pollLast", "pop", "removeFirst", "removeLast", "take", "remove"]);
// JDK calls that run their functional argument once per element
const ITERATES = new Set(["forEach", "forEachOrdered", "forEachRemaining", "removeIf", "replaceAll", "map", "filter", "anyMatch", "allMatch", "noneMatch", "flatMap", "mapToInt", "mapToLong", "mapToDouble", "mapToObj", "peek", "reduce", "takeWhile", "dropWhile", "sort", "sorted", "min", "max", "collect"]);
export const isJdk = (owner: string) => /^(java|javax|jdk|sun)\//.test(owner);
const jdkIterates = (r: Ref) => (r.owner.startsWith("java/util/") || r.owner === "java/lang/Iterable") && !r.owner.startsWith("java/util/Optional") && ITERATES.has(r.name);

/** Constants: ints, longs, floats, doubles, ldc constants, null */
const CONST_KEY = /^(c-?\d|k|null$)/;
/** Keys a callee's effects are reported in: its parameters, its `this` and fields of its `this`. */
const portable = (k: string) => /^p\d+$/.test(k) || k.startsWith("f(this).") || k === "this";

type Rec = { cf: ClassFile; m: MethodInfo; f: MethodFacts; id: string };
/** A call inside this jar. `sameThis`: the callee's `this` is the caller's `this` (or, for a call in a loop, one object for every iteration). */
type Edge = { from: Rec; to: Rec; pc: number; loop: boolean; depth: number; sameThis: boolean; site: Invoke };
type Effects = Map<string, { member: Invoke[]; grow: Invoke[]; take: Invoke[] }>;
type PerElement = { chain: string[]; sameThis: boolean; depth: number };

export function headerOf(cf: ClassFile): ClassHeader {
  return {
    name: cf.name, super: cf.superName, interfaces: cf.interfaces, iface: (cf.access & ACC_INTERFACE) !== 0,
    eq: cf.methods.some((m) => m.name === "equals" && m.desc === "(Ljava/lang/Object;)Z" && !(m.access & ACC_ABSTRACT)),
    hc: cf.methods.some((m) => m.name === "hashCode" && m.desc === "()I" && !(m.access & ACC_ABSTRACT)),
    methods: cf.methods.filter((m) => !(m.access & (ACC_STATIC | ACC_PRIVATE)) && m.name !== "<init>").map((m) => m.name + m.desc).join("\n"),
  };
}

const opCache = new WeakMap<Invoke, "member" | "grow" | "take" | null>();
export function collectionOp(i: Invoke): "member" | "grow" | "take" | null {
  let c = opCache.get(i);
  if (c === undefined) opCache.set(i, (c = classifyOp(i)));
  return c;
}
function classifyOp(i: Invoke): "member" | "grow" | "take" | null {
  if (i.op === 184) return null;
  if (MEMBER.has(i.name + i.desc)) return "member";
  if (!i.owner.startsWith("java/util/")) return null;
  if (GROW.has(i.name)) return "grow";
  if (TAKE.has(i.name) && (i.desc.startsWith("()") || i.desc === "(I)Ljava/lang/Object;")) return "take";
  return null;
}

export function findInJar(classes: ClassFile[]): { candidates: Candidate[]; extLoopCalls: string[]; methods: number; errors: string[] } {
  const byName = new Map(classes.map((c) => [c.name, c]));
  const errors: string[] = [];
  let methods = 0;
  const declared = new Set<string>();
  for (const cf of classes) for (const m of cf.methods) declared.add(`${cf.name}.${m.name}${m.desc}`);
  const declaredHere = (owner: string, name: string, desc: string) => {
    for (let c = byName.get(owner), n = 0; c && n < 32; c = c.superName ? byName.get(c.superName) : undefined, n++)
      if (declared.has(`${c.name}.${name}${desc}`)) return true;
    return false;
  };

  // ---- phase A, every method, no dataflow: its calls, which sit in a loop, its lambdas ----
  // A static initialiser runs once per class load, and a method that calls nothing adds no edge, effect or finding.
  type Pre = { cf: ClassFile; m: MethodInfo; calls: PreCall[]; lambdas: Ref[]; loops: boolean };
  const pre = new Map<string, Pre>();
  for (const cf of classes) for (const m of cf.methods) {
    if (!m.code) continue;
    methods++;
    if (m.name === "<clinit>") continue;
    const p = prescan(cf.cp, m.code.bytes, cf.bootstraps);
    if (p.calls.length || p.lambdas.length) pre.set(`${cf.name}.${m.name}${m.desc}`, { cf, m, ...p });
  }
  /** The declaring method's key for a call, when the jar has its code. */
  const targetCache = new Map<string, string | null>();
  const target = (owner: string, name: string, desc: string): string | undefined => {
    const ck = `${owner}.${name}${desc}`;
    const hit = targetCache.get(ck);
    if (hit !== undefined) return hit ?? undefined;
    let found: string | null = null;
    for (let c = byName.get(owner), n = 0; c && n < 32; c = c.superName ? byName.get(c.superName) : undefined, n++) {
      const key = c.name === owner ? ck : `${c.name}.${name}${desc}`;
      if (pre.has(key)) { found = key; break; }
      if (declared.has(key)) break;
    }
    targetCache.set(ck, found);
    return found ?? undefined;
  };
  const extLoopCalls = new Set<string>();
  const calleesA = new Map<string, { to: string; loop: boolean }[]>(), callersA = new Map<string, string[]>();
  for (const [k, p] of pre) {
    const list: { to: string; loop: boolean }[] = [];
    for (const c of p.calls) {
      if (c.name === "<init>") continue;
      const t = target(c.owner, c.name, c.desc);
      if (t) list.push({ to: t, loop: c.inLoop });
      else if (c.inLoop && c.op !== 184 && !isJdk(c.owner) && !declaredHere(c.owner, c.name, c.desc)) extLoopCalls.add(`${c.owner}.${c.name}${c.desc}`);
    }
    for (const l of p.lambdas) { const t = `${l.owner}.${l.name}${l.desc}`; if (pre.has(t)) list.push({ to: t, loop: true }); }
    calleesA.set(k, list);
    for (const e of list) (callersA.get(e.to) ?? callersA.set(e.to, []).get(e.to)!).push(k);
  }
  // ---- which methods get the dataflow: anything a finder reads facts from ----
  // loops (F1-F4 and loop edges), lambdas (loop edges through forEach), collection calls (F1 and effects), every
  // method within 4 calls below a call in a loop (per element), and the callees of looping methods (effects).
  const need = new Set<string>();
  const perQ: [string, number][] = [];
  for (const [k, p] of pre) {
    if (p.loops || p.lambdas.length || p.calls.some((c) => (MEMBER_NAMES.has(c.name) && MEMBER.has(c.name + c.desc)) || (c.owner.startsWith("java/util/") && (GROW.has(c.name) || TAKE.has(c.name))))) need.add(k);
    for (const e of calleesA.get(k)!) {
      if (e.loop) perQ.push([e.to, 0]);
      if (p.loops) need.add(e.to);
    }
  }
  const perSeen = new Set<string>();
  for (let i = 0; i < perQ.length; i++) {
    const [k, d] = perQ[i];
    if (d > 4 || perSeen.has(k)) continue;
    perSeen.add(k);
    need.add(k);
    for (const e of calleesA.get(k) ?? []) perQ.push([e.to, d + 1]);
  }
  const recs = new Map<string, Rec>();
  for (const k of need) {
    const p = pre.get(k)!;
    try {
      const f = analyzeMethod(p.cf, p.m);
      if (f) recs.set(k, { cf: p.cf, m: p.m, f, id: k });
    } catch (e: any) { errors.push(`${k}: ${e.message}`); }
  }
  const byClass = new Map<ClassFile, Rec[]>();
  for (const r of recs.values()) (byClass.get(r.cf) ?? byClass.set(r.cf, []).get(r.cf)!).push(r);
  /** `k` and the methods that reach it through this jar's calls, up to `levels` up (phase A edges: no dataflow needed). */
  const callersOf = (k: string, levels: number): string[] => {
    const seen = new Set<string>([k]);
    let frontier = [k];
    for (let lvl = 0; lvl < levels && frontier.length; lvl++) {
      const next: string[] = [];
      for (const x of frontier) for (const c of callersA.get(x) ?? []) if (!seen.has(c)) { seen.add(c); next.push(c); }
      frontier = next;
    }
    return [...seen];
  };
  /** The method an invocation reaches inside this jar (its class, then superclasses here), or undefined. */
  const resolve = (owner: string, name: string, desc: string): Rec | undefined => {
    for (let c = byName.get(owner), n = 0; c && n < 32; c = c.superName ? byName.get(c.superName) : undefined, n++) {
      const key = `${c.name}.${name}${desc}`;
      const r = recs.get(key);
      if (r) return r;
      if (declared.has(key)) return undefined; // abstract or native here
    }
    return undefined;
  };
  const methodKey = (r: Rec): MethodKey => ({ class: r.cf.name, supers: [r.cf.superName ?? "", ...r.cf.interfaces].filter(Boolean), name: r.m.name, desc: r.m.desc });

  // ---- call graph: direct calls, and lambdas at the call that receives them ----
  const edges: Edge[] = [];
  for (const r of recs.values()) {
    const f = r.f;
    for (const inv of f.invokes) {
      const to = inv.name === "<init>" ? undefined : resolve(inv.owner, inv.name, inv.desc);
      if (!to) continue;
      const L = innermost(f, inv.loops);
      const sameThis = inv.op !== 184 && !!inv.recv && (inv.recv.k === "this" || (!!L && invariantIn(inv.recv.k, L)));
      edges.push({ from: r, to, pc: inv.pc, loop: inv.depth > 0, depth: inv.depth, sameThis, site: inv });
    }
    for (const y of f.indys) {
      if (!y.impl) continue;
      const to = recs.get(`${y.impl.owner}.${y.impl.name}${y.impl.desc}`);
      if (!to) continue;
      const use = f.invokes.find((i) => i.args.some((a) => a.k === y.key) || i.recv?.k === y.key);
      if (!use) continue; // stored for later (a listener): not a call we can place
      let loop: boolean | null = null;
      if (jdkIterates(use)) loop = true;
      else if (isJdk(use.owner)) loop = false;
      else {
        const callee = resolve(use.owner, use.name, use.desc);
        if (callee) { const pi = use.args.findIndex((a) => a.k === y.key); loop = callee.f.invokes.some((i) => i.depth > 0 && i.recv?.k === `p${pi}`); }
      }
      if (loop === null) continue;
      const capturesThis = !(to.m.access & ACC_STATIC) && y.captured[0]?.k === "this";
      edges.push({ from: r, to, pc: y.pc, loop: loop || use.depth > 0, depth: use.depth + (loop ? 1 : 0), sameThis: capturesThis, site: use });
    }
  }
  const out = new Map<Rec, Edge[]>(), into = new Map<Rec, Edge[]>();
  for (const e of edges) {
    (out.get(e.from) ?? out.set(e.from, []).get(e.from)!).push(e);
    (into.get(e.to) ?? into.set(e.to, []).get(e.to)!).push(e);
  }

  // ---- per element: called in a loop, directly or through up to 3 plain calls below one ----
  const perEl = new Map<Rec, PerElement>();
  const better = (a: PerElement, b?: PerElement) => !b || (a.sameThis && !b.sameThis) || (a.sameThis === b.sameThis && a.chain.length < b.chain.length);
  const q: Rec[] = [];
  for (const e of edges) if (e.loop) {
    const c = { chain: [`${e.from.id}@${e.pc}`], sameThis: e.sameThis, depth: e.depth };
    if (better(c, perEl.get(e.to))) { perEl.set(e.to, c); q.push(e.to); }
  }
  while (q.length) {
    const r = q.shift()!;
    const p = perEl.get(r)!;
    if (p.chain.length > 3) continue;
    for (const e of out.get(r) ?? []) {
      if (e.loop) continue;
      const c = { chain: [...p.chain, `${e.from.id}@${e.pc}`], sameThis: p.sameThis && e.sameThis, depth: p.depth };
      if (better(c, perEl.get(e.to))) { perEl.set(e.to, c); q.push(e.to); }
    }
  }

  // ---- collection effects of a method on its parameters and its fields (one call level) ----
  const effCache = new Map<Rec, Effects>();
  const effects = (r: Rec): Effects => {
    let e = effCache.get(r);
    if (e) return e;
    e = new Map();
    for (const inv of r.f.invokes) {
      const kind = inv.recv && portable(inv.recv.k) ? collectionOp(inv) : null;
      if (!kind) continue;
      let x = e.get(inv.recv!.k);
      if (!x) e.set(inv.recv!.k, (x = { member: [], grow: [], take: [] }));
      x[kind].push(inv);
    }
    effCache.set(r, e);
    return e;
  };
  /** A callee's key as the caller sees it at this call site. */
  const mapKey = (k: string, site: Invoke): string | undefined => {
    const m = k.match(/^p(\d+)$/);
    if (m) return site.args[Number(m[1])]?.k;
    if (k === "this") return site.recv?.k;
    if (k.startsWith("f(this).")) return site.recv ? `f(${site.recv.k}).${k.slice(8)}` : undefined;
    return undefined;
  };
  /** Growth of `k` inside loop ids `loops` of `r`: direct adds, and callees called there that add to what `k` maps to. */
  const growthIn = (r: Rec, k: string, loops: number[], skip?: Edge): string[] => {
    const g: string[] = [];
    for (const x of r.f.invokes) if (x.recv?.k === k && collectionOp(x) === "grow" && x.loops.some((l) => loops.includes(l))) g.push(`${r.m.name}:${x.name}@${x.pc}`);
    for (const e of out.get(r) ?? []) {
      if (e === skip || !e.site.loops.some((l) => loops.includes(l))) continue;
      for (const [ck, x] of effects(e.to)) if (x.grow.length && mapKey(ck, e.site) === k) g.push(`${e.to.m.name}@${e.pc}`);
    }
    return g;
  };

  const candidates: Candidate[] = [];
  const hashes = new Map<Rec, string>();
  const hashOf = (r: Rec) => { let h = hashes.get(r); if (!h) hashes.set(r, (h = shapeHash(r.cf.cp, r.m.code!.bytes))); return h; };
  const push = (r: Rec, finder: FinderId, pc: number, facts: Record<string, unknown>, score: number, needs: Needs) =>
    candidates.push({ finder, class: r.cf.name, method: r.m.name, desc: r.m.desc, pc, shapeHash: hashOf(r), facts, score, needs });

  for (const r of recs.values()) {
    const pe = perEl.get(r);
    findF1(r, pe);
    if (r.f.loops.length) findF2(r);
    findF3(r, pe);
    if (r.f.compares.length) findF4(r, pe);
  }
  return { candidates, extLoopCalls: [...extLoopCalls], methods, errors };

  // ---------- F1: List.contains/indexOf/remove(Object) on a list that grows in the same loop or call tree ----------
  function findF1(r: Rec, pe: PerElement | undefined) {
    const f = r.f;
    for (const inv of f.invokes) {
      if (collectionOp(inv) !== "member" || !inv.recv) continue;
      const k = inv.recv.k;
      const L = innermost(f, inv.loops);
      let growth: string[] = [];
      let variant: string | null = null;
      let loop: Record<string, unknown> = {};
      // (a) membership and growth of the same list in one loop of this method, directly or through a callee
      if (L) {
        growth = growthIn(r, k, inv.loops);
        if (growth.length) { variant = "visited-list"; loop = { in: "self", depth: inv.depth, header: L.header }; }
      }
      // (b) membership here, on a list the caller grows in the loop that calls this method (or that this method grows)
      if (!variant && portable(k)) {
        for (const e of into.get(r) ?? []) {
          if (!e.site || e.depth === 0) continue;
          const ck = mapKey(k, e.site);
          if (!ck) continue;
          const g = [...growthIn(e.from, ck, e.site.loops, e), ...(effects(r).get(k)?.grow ?? []).map((x) => `${r.m.name}:${x.name}@${x.pc}`)];
          if (g.length) { variant = "visited-list"; growth = g; loop = { in: "caller", caller: `${e.from.id}@${e.pc}`, depth: e.depth + inv.depth }; break; }
        }
      }
      // (c) membership on a list the object keeps, in a method that runs once per element of a loop somewhere
      // (built from this, fields, statics and parameters only: nothing made per call or per iteration)
      if (!variant && /^(f\(|r\(|s:)/.test(k) && !k.includes("@")) {
        variant = "held-list-per-call";
        loop = pe ? { in: "caller", caller: pe.chain[0], via: pe.chain.slice(1), depth: pe.depth + inv.depth } : { in: "other-jar", depth: 1 + inv.depth };
        if (!pe && (r.m.access & ACC_STATIC)) continue; // nothing outside the jar dispatches to a static method through a supertype
      }
      if (!variant) continue;
      const recvT = inv.recv.t && inv.recv.t[0] === "L" ? internalOf(inv.recv.t) : undefined;
      const arg = inv.args[0];
      let elem = arg?.t && arg.t[0] === "L" && arg.t !== "Ljava/lang/Object;" ? internalOf(arg.t) : undefined;
      if (!elem) elem = elementSignature(r, inv.recv);
      growth = [...new Set(growth)];
      const facts = {
        variant,
        call: `${inv.owner}.${inv.name}${inv.desc}`,
        on: { key: k, kind: keyKind(k), type: recvT ?? null },
        loop,
        growth,
        element: elem ?? null,
        escapes: escapes(r, k),
      };
      const needs: Needs = { linear: [inv.owner, ...(recvT && recvT !== inv.owner ? [recvT] : [])], elem };
      if (variant === "held-list-per-call" && !pe) needs.perCall = methodKey(r);
      push(r, "F1", inv.pc, facts, ((loop.depth as number) || 1) * Math.max(1, growth.length), needs);
    }
  }

  // ---------- F2: a worklist walk (take from and add to one collection in one loop), reached from a callback ----------
  function findF2(r: Rec) {
    const f = r.f;
    for (const L of f.loops) {
      const inLoop = (i: Invoke) => i.loops.includes(L.id);
      const take = f.invokes.find((i) => inLoop(i) && i.recv && collectionOp(i) === "take" && invariantIn(i.recv.k, L) && growthIn(r, i.recv.k, [L.id]).length > 0);
      if (!take) continue;
      const k = take.recv!.k;
      const grows = [...new Set(growthIn(r, k, [L.id]))];
      const visited = [...new Set(f.invokes.filter((i) => inLoop(i) && i.recv && i.recv.k !== k && i.owner.startsWith("java/util/") && /^(contains|containsKey|add|put|putIfAbsent|indexOf)$/.test(i.name)).map((i) => `${i.owner.slice(10)}.${i.name}@${i.pc}`))];
      const entries = callersOf(r.id, 4).map((k) => pre.get(k)!).filter((x) => !(x.m.access & (ACC_STATIC | ACC_PRIVATE | ACC_SYNTHETIC)) && x.m.name !== "<init>")
        .map((x) => ({ class: x.cf.name, supers: [x.cf.superName ?? "", ...x.cf.interfaces].filter(Boolean), name: x.m.name, desc: x.m.desc }));
      if (!entries.length) continue;
      push(r, "F2", take.pc, { worklist: { key: k, type: take.recv!.t ? internalOf(take.recv!.t) : null, take: `${take.owner}.${take.name}`, grow: grows }, visited, loopHeader: L.header }, 1, { callbacks: entries.slice(0, 24) });
    }
  }

  // ---------- F3: a no-argument void call on one object, once per element ----------
  function findF3(r: Rec, pe: PerElement | undefined) {
    const f = r.f;
    for (const inv of f.invokes) {
      if (inv.op === 184 || inv.args.length || !inv.desc.endsWith(")V") || !inv.recv || isJdk(inv.owner) || inv.name === "<init>" || inv.recv.k === "null") continue;
      let how: Record<string, unknown> | null = null;
      const L = innermost(f, inv.loops);
      if (L && invariantIn(inv.recv.k, L)) how = { in: "self", depth: inv.depth, header: L.header };
      else if (!L && pe?.sameThis && inv.recv.k === "this") how = { in: "caller", chain: pe.chain, depth: pe.depth };
      if (!how) continue;
      // whether the callee is a notification (repeat-safe: calling it twice does what calling it once does) is settled
      // in corpus.ts, which can follow it into the game, the loader and other mods
      push(r, "F3", inv.pc, { call: `${inv.owner}.${inv.name}${inv.desc}`, on: { key: inv.recv.k, kind: keyKind(inv.recv.k), type: inv.recv.t ? internalOf(inv.recv.t) : null }, loop: how, calleeHere: declaredHere(inv.owner, inv.name, inv.desc) }, (how.depth as number) || 1, { callee: { owner: inv.owner, name: inv.name, desc: inv.desc } });
    }
  }

  // ---------- F4: a loop over every slot of a non-JDK container, indexed by the loop counter ----------
  function findF4(r: Rec, pe: PerElement | undefined) {
    const f = r.f;
    for (const c of f.compares) {
      for (const [ix, bound] of [[c.a, c.b], [c.b, c.a]] as [V, V][]) {
        if (ix.ls === undefined || !bound.call || bound.call.desc !== "()I" || isJdk(bound.call.owner) || !bound.call.recv) continue;
        const L = innermost(f, c.loops);
        if (!L || !L.iinc.has(ix.ls)) continue;
        const R = bound.call.recv;
        const perIndex = f.invokes.filter((i) => i.loops.includes(L.id) && i.recv?.k === R && i.args[0]?.ls === ix.ls && i.args[0]?.t === "I");
        if (!perIndex.length) continue;
        // an attempt: what each slot is checked against (the stack being moved, a filter, an amount) is the same for
        // every slot, and meets the slot's value in one call or compare; a loop that only reads every slot (copy,
        // count, save) is not an attempt
        const slotKeys = perIndex.filter((i) => i.ret).map((i) => i.ret!.k);
        const fromSlot = (v: V) => slotKeys.some((s) => v.k === s || v.k.includes(`(${s})`));
        const attemptValue = (v: V) => v.k !== R && v.k !== "this" && !CONST_KEY.test(v.k) && invariantIn(v.k, L) && !fromSlot(v);
        const meets = (vals: V[]) => vals.some(fromSlot) && vals.some(attemptValue);
        const attempt = f.invokes.find((i) => i.loops.includes(L.id) && meets([...(i.recv ? [i.recv] : []), ...i.args]))
          ?? perIndex.find((i) => i.args.slice(1).some(attemptValue));
        const cmp = !attempt ? f.compares.find((x) => x.loops.includes(L.id) && meets([x.a, x.b])) : undefined;
        if (!attempt && !cmp) continue;
        // a search: the loop can end before the last slot (found a place, moved enough); a walk of every slot ends
        // only at the bound
        const early = L.exits.filter((x) => x !== c.pc);
        if (!early.length) continue;
        const perAttempt = L.depth > 1 ? "nested-loop" : pe ? "caller-loop" : null;
        push(r, "F4", c.pc, {
          container: { key: R, type: bound.call.owner },
          bound: `${bound.call.name}${bound.call.desc}`,
          perIndex: [...new Set(perIndex.map((i) => `${i.name}${i.desc}`))],
          checks: attempt ? `${attempt.owner}.${attempt.name}@${attempt.pc}` : `compare@${cmp!.pc}`,
          earlyExit: early,
          loop: { header: L.header, depth: L.depth, perAttempt: perAttempt ?? "other-jar", caller: pe?.chain[0] ?? null },
        }, L.depth + (pe ? 1 : 0), { container: bound.call.owner, ...(perAttempt ? {} : { perCall: methodKey(r) }) });
        break;
      }
    }
  }

  function elementSignature(r: Rec, recv: V): string | undefined {
    const k = recv.k;
    const fm = k.match(/^f\(this\)\.(.+)$/);
    if (fm) return elemFromSig(r.cf.fields.find((x) => x.name === fm[1])?.signature);
    const pm = k.match(/^p(\d+)$/);
    if (pm && r.m.signature) return elemFromSig(sigParams(r.m.signature)[Number(pm[1])]);
    if (recv.ls !== undefined) return elemFromSig(r.f.locals().find((x) => x.slot === recv.ls && x.sig)?.sig);
    if (recv.call?.recv === "this") { const g = resolve(r.cf.name, recv.call.name, recv.call.desc); if (g?.m.signature) return elemFromSig(g.m.signature.slice(g.m.signature.indexOf(")") + 1)); }
    return undefined;
  }

  /** How a list can be seen outside the method (a local list) or outside the object (a list it keeps). */
  function escapes(r: Rec, k: string): string[] {
    const outs = new Set<string>();
    const scan = (x: Rec, key: string, where: string) => {
      if (x.f.returns.some((v) => v.k === key)) outs.add(`returned${where}`);
      for (const p of x.f.putFields) if (p.value.k === key) outs.add(`stored:${p.owner}.${p.name}${where}`);
      for (const v of x.f.arrayStores) if (v.k === key) outs.add(`array${where}`);
      for (const i of x.f.invokes) {
        const ai = i.args.findIndex((a) => a.k === key);
        if (ai < 0 || i.owner.startsWith("java/util/")) continue;
        const callee = resolve(i.owner, i.name, i.desc);
        if (callee && !paramEscapes(callee.f, ai)) continue;
        outs.add(`passed:${i.owner}.${i.name}${where}`);
      }
    };
    if (k.startsWith("f(this).")) {
      const fd = r.cf.fields.find((x) => x.name === k.slice(8));
      if (fd && !(fd.access & ACC_PRIVATE)) outs.add("field-not-private");
      for (const x of byClass.get(r.cf) ?? []) scan(x, k, x === r ? "" : ` in ${x.m.name}`);
    } else {
      if (/^p\d+$/.test(k)) outs.add("caller-owned");
      else if (!k.startsWith("new@")) outs.add("shared");
      scan(r, k, "");
    }
    return [...outs].slice(0, 8);
  }
}

function paramEscapes(f: MethodFacts, i: number): boolean {
  const k = `p${i}`;
  if (f.returns.some((v) => v.k === k) || f.putFields.some((p) => p.value.k === k) || f.arrayStores.some((v) => v.k === k)) return true;
  return f.invokes.some((x) => !x.owner.startsWith("java/util/") && x.args.some((a) => a.k === k));
}

function innermost(f: MethodFacts, ids: number[]): Loop | undefined {
  let best: Loop | undefined;
  for (const id of ids) { const L = f.loops[id]; if (!best || L.depth > best.depth) best = L; }
  return best;
}

function keyKind(k: string): string {
  if (k.startsWith("new@")) return "local";
  if (/^p\d+$/.test(k)) return "param";
  if (k === "this") return "this";
  if (k.startsWith("f(")) return "field";
  if (k.startsWith("s:")) return "static";
  if (k.startsWith("r(")) return "getter";
  if (k.startsWith("phi@")) return "merged";
  return "other";
}

function elemFromSig(sig: string | undefined): string | undefined {
  const m = sig?.match(/<[+-]?L([^<;]+)[<;]/);
  return m ? m[1] : undefined;
}

/** Top-level parameter signatures of a generic method signature. */
function sigParams(sig: string): string[] {
  let i = sig.indexOf("(") + 1;
  const out: string[] = [];
  while (i < sig.length && sig[i] !== ")") {
    const s = i;
    while (sig[i] === "[") i++;
    if (sig[i] === "L" || sig[i] === "T") {
      for (let d = 0; i < sig.length; i++) { if (sig[i] === "<") d++; else if (sig[i] === ">") d--; else if (sig[i] === ";" && d === 0) break; }
    }
    i++;
    out.push(sig.slice(s, i));
  }
  return out;
}
