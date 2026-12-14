// Method bytecode analysis for the server map finders (docs/server-map.md): control flow, loops and value provenance.
//
// - Basic blocks from branch targets, fall-throughs and exception handlers.
// - Loops are natural loops of back edges (a branch to a block that starts at or before the branch), the shape javac,
//   kotlinc and ecj emit for every for/while/do; a block's loop depth is how many loop bodies contain it.
// - Value provenance is an abstract interpreter over the operand stack and locals: each value carries a key naming
//   where it came from (`this`, `p2` a parameter, `new@14` an allocation, `f(this).items` a field of this,
//   `r(f(this).inv).getSlots()I` a no-argument call on a value, `phi@40:3` a local that differs by path where they join)
//   and its static type when known. Two uses with the same key are the same object on every path, which is what lets
//   a finder say "the list that `contains` is called on is the list that is added to in the same loop".
import { createHash } from "node:crypto";
import { type ClassFile, type MethodInfo, type Ref, type ConstPool, ACC_STATIC, paramTypes, returnType, localVars } from "../lib/jar.ts";

export type V = {
  k: string; // provenance key
  t: string | null; // descriptor ("I", "Ljava/util/List;", "[I") or null when unknown
  w?: boolean; // long/double: one stack entry standing for two slots
  ls?: number; // the local slot it was just loaded from
  call?: Ref & { recv?: string }; // produced by this invocation (no-argument calls keep a stable key)
};

export type Invoke = Ref & {
  pc: number; op: number; depth: number; loops: number[];
  recv?: V; args: V[]; ret: V | null;
};
export type Indy = {
  pc: number; depth: number; loops: number[]; key: string; name: string; desc: string;
  impl?: Ref & { kind: number }; // LambdaMetafactory: the method the functional object calls
  captured: V[];
};
export type Loop = {
  id: number; header: number; latch: number; blocks: Set<number>;
  ranges: [number, number][]; // [first pc, last instruction pc] of each block in the loop
  iinc: Set<number>; // local slots incremented in the loop
  stores: Set<number>; // local slots stored or incremented anywhere in the loop
  exits: number[]; // pcs that leave the loop: a branch out of it, or a return inside it
  depth: number; parent: number | null;
};

/** A key is invariant in a loop when nothing it was built from is (re)defined inside the loop's code. */
export function invariantIn(k: string, L: Loop): boolean {
  if (/^u\d+$/.test(k)) return false;
  for (const m of k.matchAll(/@(\d+)/g)) { const pc = Number(m[1]); for (const [a, b] of L.ranges) if (pc >= a && pc <= b) return false; }
  return true;
}
export type Compare = { pc: number; op: number; a: V; b: V; loops: number[] };

export type MethodFacts = {
  owner: string; name: string; desc: string; access: number; signature?: string;
  isStatic: boolean;
  loops: Loop[];
  invokes: Invoke[];
  indys: Indy[];
  returns: V[]; // values returned by areturn
  putFields: { pc: number; owner: string; name: string; desc: string; obj: V | null; value: V; depth: number }[];
  arrayStores: V[];
  compares: Compare[]; // two-operand compares inside loops (if_icmp*, if_acmp*: F4 bounds and slot checks)
  /** LocalVariableTable(+TypeTable), read when a finder asks (most methods never need it) */
  locals: () => ReturnType<typeof localVars>;
  codeLength: number;
};

const TYPES = ["I", "J", "F", "D"] as const;
const wide = (t: string | null) => t === "J" || t === "D";
const mk = (k: string, t: string | null, extra?: Partial<V>): V => {
  const v: V = { k, t, w: t === "J" || t === "D" || undefined };
  if (extra) { if (extra.w) v.w = true; if (extra.call) v.call = extra.call; }
  return v;
};

// ---- decoding ----

/** Instruction start offsets and lengths. */
export function decode(code: Buffer): { pcs: Int32Array; n: number } {
  const pcs = new Int32Array(code.length);
  let n = 0;
  for (let pc = 0; pc < code.length;) {
    pcs[n++] = pc;
    pc += insnLength(code, pc);
  }
  return { pcs: pcs.subarray(0, n), n };
}

/** Whether the code invokes anything (invoke* or invokedynamic): a method that calls nothing adds no edge, effect or finding. */
export function hasCalls(code: Buffer): boolean {
  for (let pc = 0; pc < code.length; pc += insnLength(code, pc)) { const op = code[pc]; if (op >= 182 && op <= 186) return true; }
  return false;
}

export type PreCall = Ref & { pc: number; op: number; inLoop: boolean };
/** One linear pass, no dataflow: the calls a method makes, which sit inside a back-edge range, and its lambdas. */
export function prescan(cp: ConstPool, code: Buffer, bootstraps: { handle: { ref: Ref }; args: number[] }[]) {
  const calls: PreCall[] = [];
  const lambdas: Ref[] = [];
  const back: [number, number][] = [];
  for (let pc = 0; pc < code.length; pc += insnLength(code, pc)) {
    const op = code[pc];
    if (op >= 182 && op <= 185) calls.push({ ...cp.ref(code.readUInt16BE(pc + 1)), pc, op, inLoop: false });
    else if (op === 186) {
      const d = cp.indy(code.readUInt16BE(pc + 1));
      const bs = bootstraps[d.bsm];
      if (bs && bs.handle.ref.owner === "java/lang/invoke/LambdaMetafactory" && bs.args[1] && cp.tags[bs.args[1]] === 15) lambdas.push(cp.handle(bs.args[1]).ref);
    } else if ((op >= 153 && op <= 167) || op === 198 || op === 199 || op === 200) {
      const t = pc + (op === 200 ? code.readInt32BE(pc + 1) : code.readInt16BE(pc + 1));
      if (t <= pc) back.push([t, pc]);
    }
  }
  if (back.length) for (const c of calls) c.inLoop = back.some(([a, b]) => c.pc >= a && c.pc <= b);
  return { calls, lambdas, loops: back.length > 0 };
}

const LEN = new Int8Array(256).fill(1);
for (const op of [16, 18, 21, 22, 23, 24, 25, 54, 55, 56, 57, 58, 169, 188]) LEN[op] = 2;
for (const op of [17, 19, 20, 132, 178, 179, 180, 181, 182, 183, 184, 187, 189, 192, 193, 198, 199, 168, 167]) LEN[op] = 3;
for (let op = 153; op <= 166; op++) LEN[op] = 3;
LEN[197] = 4; LEN[185] = 5; LEN[186] = 5; LEN[200] = 5; LEN[201] = 5;

export function insnLength(code: Buffer, pc: number): number {
  const op = code[pc];
  if (op === 170) { const p = (pc + 4) & ~3; const lo = code.readInt32BE(p + 4), hi = code.readInt32BE(p + 8); return p - pc + 12 + 4 * (hi - lo + 1); }
  if (op === 171) { const p = (pc + 4) & ~3; return p - pc + 8 + 8 * code.readInt32BE(p + 4); }
  if (op === 196) return code[pc + 1] === 132 ? 6 : 4;
  return LEN[op];
}

/** Branch targets of the instruction at pc (empty for straight-line instructions). */
function targets(code: Buffer, pc: number): number[] {
  const op = code[pc];
  if ((op >= 153 && op <= 168) || op === 198 || op === 199) return [pc + code.readInt16BE(pc + 1)];
  if (op === 200 || op === 201) return [pc + code.readInt32BE(pc + 1)];
  if (op === 170) {
    const p = (pc + 4) & ~3; const lo = code.readInt32BE(p + 4), hi = code.readInt32BE(p + 8);
    const out = [pc + code.readInt32BE(p)];
    for (let i = 0; i <= hi - lo; i++) out.push(pc + code.readInt32BE(p + 12 + 4 * i));
    return out;
  }
  if (op === 171) {
    const p = (pc + 4) & ~3; const n = code.readInt32BE(p + 4);
    const out = [pc + code.readInt32BE(p)];
    for (let i = 0; i < n; i++) out.push(pc + code.readInt32BE(p + 12 + 8 * i));
    return out;
  }
  return [];
}
const ends = (op: number) => op === 167 || op === 200 || op === 170 || op === 171 || (op >= 172 && op <= 177) || op === 191 || op === 169;

// ---- control flow ----

type Block = { start: number; end: number; first: number; last: number; succ: number[]; pred: number[]; exc: number[]; depth: number; loops: number[] };

export function cfg(code: Buffer, handlers: { start: number; end: number; handler: number }[]) {
  const { pcs, n } = decode(code);
  const leader = new Uint8Array(code.length + 1);
  leader[0] = 1;
  for (const h of handlers) { leader[h.handler] = 1; leader[h.start] = 1; if (h.end < code.length) leader[h.end] = 1; }
  for (let i = 0; i < n; i++) {
    const pc = pcs[i], op = code[pc];
    const ts = targets(code, pc);
    for (const t of ts) leader[t] = 1;
    if ((ts.length || ends(op)) && i + 1 < n) leader[pcs[i + 1]] = 1;
  }
  const blocks: Block[] = [];
  const blockAt = new Int32Array(code.length).fill(-1); // block index of each instruction start
  let cur: Block | null = null;
  for (let i = 0; i < n; i++) {
    const pc = pcs[i];
    if (leader[pc] || !cur) {
      cur = { start: pc, end: pc, first: i, last: i, succ: [], pred: [], exc: [], depth: 0, loops: [] };
      blocks.push(cur);
    }
    cur.end = pc; cur.last = i;
    blockAt[pc] = blocks.length - 1;
  }
  for (let b = 0; b < blocks.length; b++) {
    const B = blocks[b], pc = B.end, op = code[pc];
    for (const t of targets(code, pc)) if (blockAt[t] >= 0) B.succ.push(blockAt[t]);
    if (!ends(op) && b + 1 < blocks.length) B.succ.push(b + 1);
    if (op === 168 || op === 201) { if (b + 1 < blocks.length) B.succ.push(b + 1); } // jsr returns after itself
    for (const h of handlers) if (B.start < h.end && B.end >= h.start && blockAt[h.handler] >= 0) B.exc.push(blockAt[h.handler]);
  }
  for (let b = 0; b < blocks.length; b++) for (const s of [...blocks[b].succ, ...blocks[b].exc]) blocks[s].pred.push(b);
  // natural loops of back edges
  const loops: Loop[] = [];
  const byHeader = new Map<number, Loop>();
  for (let b = 0; b < blocks.length; b++) {
    for (const s of blocks[b].succ) {
      if (blocks[s].start > blocks[b].end) continue; // forward edge
      let L = byHeader.get(s);
      if (!L) { L = { id: loops.length, header: blocks[s].start, latch: blocks[b].end, blocks: new Set([s]), ranges: [], iinc: new Set(), stores: new Set(), exits: [], depth: 0, parent: null }; loops.push(L); byHeader.set(s, L); }
      L.latch = Math.max(L.latch, blocks[b].end);
      const work = [b];
      while (work.length) {
        const x = work.pop()!;
        if (L.blocks.has(x)) continue;
        L.blocks.add(x);
        for (const p of blocks[x].pred) work.push(p);
      }
    }
  }
  for (const L of loops) for (const b of L.blocks) {
    blocks[b].depth++; blocks[b].loops.push(L.id); L.ranges.push([blocks[b].start, blocks[b].end]);
    for (let i = blocks[b].first; i <= blocks[b].last; i++) { const sl = storedSlot(code, pcs[i]); if (sl >= 0) L.stores.add(sl); }
    const end = code[blocks[b].end];
    if ((end >= 172 && end <= 177) || blocks[b].succ.some((x) => !L.blocks.has(x))) L.exits.push(blocks[b].end);
  }
  // nesting: the innermost loop that strictly contains this one
  for (const L of loops) {
    let best: Loop | null = null;
    for (const M of loops) if (M !== L && M.blocks.size > L.blocks.size && [...L.blocks].every((b) => M.blocks.has(b)) && (!best || M.blocks.size < best.blocks.size)) best = M;
    L.parent = best ? best.id : null;
  }
  for (const L of loops) { let d = 1, p = L.parent; while (p !== null) { d++; p = loops[p].parent; } L.depth = d; }
  return { pcs, n, blocks, blockAt, loops };
}

// ---- abstract interpretation ----

type State = { stack: V[]; locals: (V | undefined)[] };

/**
 * The value of a slot where paths meet: the one value that reaches on every path, or else the block's own merge key
 * `phi@<block>:<slot>` (fixed per block, so values derived from it around a loop keep finite keys). A slot undefined
 * on any path is undefined. Types join to unknown when they differ (no class hierarchy here).
 */
function mergeAll(vals: (V | undefined)[], key: string): V | undefined {
  let first: V | undefined, t: string | null | undefined, differ = false;
  for (const v of vals) {
    if (!v) return undefined;
    if (!first) { first = v; t = v.t; continue; }
    if (v.k !== first.k) differ = true;
    if (v.t !== t) t = null;
  }
  if (!first) return undefined;
  if (!differ) return t === first.t ? first : { k: first.k, t: t ?? null, w: first.w, call: first.call };
  return mk(key, t ?? null, first.w ? { w: true } : undefined);
}

/** The local slot an instruction stores to (xstore, xstore_n, iinc, their wide forms), or -1. */
function storedSlot(code: Buffer, pc: number): number {
  const op = code[pc];
  if ((op >= 54 && op <= 58) || op === 132) return code[pc + 1];
  if (op >= 59 && op <= 78) return (op - 59) % 4;
  if (op === 196) { const op2 = code[pc + 1]; if ((op2 >= 54 && op2 <= 58) || op2 === 132) return code.readUInt16BE(pc + 2); }
  return -1;
}

function sameState(a: State, b: State): boolean {
  if (a.stack.length !== b.stack.length || a.locals.length !== b.locals.length) return false;
  for (let i = 0; i < a.stack.length; i++) if (a.stack[i].k !== b.stack[i].k || a.stack[i].t !== b.stack[i].t) return false;
  for (let i = 0; i < a.locals.length; i++) { const x = a.locals[i], y = b.locals[i]; if (x?.k !== y?.k || x?.t !== y?.t) return false; }
  return true;
}

function arrayElem(t: string | null): string | null { return t && t[0] === "[" ? t.slice(1) : null; }

// JDK no-argument calls that return the next element each time: iterators and collection takes
const ADVANCES = new Set(["next", "previous", "nextElement", "poll", "pollFirst", "pollLast", "pop", "take", "remove", "removeFirst", "removeLast"]);
/** The value a no-argument call returns keeps a stable key (getters chain the same way on every path); calls that
 * advance (Iterator.next, Queue.poll) and calls with arguments are keyed by their site. */
function callValue(pc: number, ref: Ref, recv: V | undefined, args: V[]): V | null {
  const rt = returnType(ref.desc);
  if (rt === "V") return null;
  const advances = ref.owner.startsWith("java/util/") && ADVANCES.has(ref.name);
  const k = args.length === 0 && !advances ? `r(${recv ? recv.k : "static " + ref.owner}).${ref.name}${ref.desc}` : `call@${pc}`;
  return mk(k, rt, { call: { ...ref, recv: recv?.k } });
}

export function analyzeMethod(cf: ClassFile, m: MethodInfo): MethodFacts | null {
  const code = m.code;
  if (!code) return null;
  const bytes = code.bytes;
  const cp = cf.cp;
  const g = cfg(bytes, code.handlers);
  const { blocks, loops } = g;
  const isStatic = (m.access & ACC_STATIC) !== 0;
  const facts: MethodFacts = {
    owner: cf.name, name: m.name, desc: m.desc, access: m.access, signature: m.signature, isStatic,
    loops, invokes: [], indys: [], returns: [], putFields: [], arrayStores: [], compares: [], locals: () => localVars(code, cp), codeLength: bytes.length,
  };
  // entry state
  const locals: (V | undefined)[] = new Array(code.maxLocals);
  let slot = 0;
  if (!isStatic) locals[slot++] = mk("this", `L${cf.name};`);
  paramTypes(m.desc).forEach((t, i) => { locals[slot] = mk(`p${i}`, t); slot += wide(t) ? 2 : 1; });
  if (!blocks.length) return facts;
  const init: State = { stack: [], locals };
  // A block's entry state is the join of what flows in now: its predecessors' current exit states and, for a
  // handler, the locals at the start and end of every block it covers (with the exception alone on the stack).
  // Joining the current inflow, never the block's earlier entry, keeps a value that no path changes a single value.
  const inS: (State | undefined)[] = new Array(blocks.length);
  const outS: (State | undefined)[] = new Array(blocks.length);
  const npred: number[][] = blocks.map(() => []), epred: number[][] = blocks.map(() => []);
  blocks.forEach((B, b) => { for (const s of B.succ) npred[s].push(b); for (const s of B.exc) epred[s].push(b); });
  const excValue = (b: number) => {
    const start = blocks[b].start;
    const h = code.handlers.find((x) => x.handler === start);
    return mk(`exc@${start}`, h?.type ? `L${h.type};` : "Ljava/lang/Throwable;");
  };
  // Loop headers cut every cycle: a local the loop never stores keeps the value it enters the loop with (back
  // edges ignored), one it stores gets the header's fixed merge key. Other joins merge their current inflow.
  const headerOf = new Map<number, Loop>();
  for (const L of loops) headerOf.set(g.blockAt[L.header], L);
  const join = (b: number): State | undefined => {
    const L = headerOf.get(b);
    const srcs: State[] = [], fwd: State[] = [];
    if (b === 0) { srcs.push(init); fwd.push(init); }
    for (const p of npred[b]) { const o = outS[p]; if (!o) continue; srcs.push(o); if (!L || !L.blocks.has(p)) fwd.push(o); }
    if (epred[b].length) {
      const e = [excValue(b)];
      for (const p of epred[b]) { const i = inS[p], o = outS[p]; for (const x of [i, o]) if (x) { srcs.push({ stack: e, locals: x.locals }); if (!L || !L.blocks.has(p)) fwd.push({ stack: e, locals: x.locals }); } }
    }
    if (!srcs.length) return undefined;
    if (srcs.length === 1 && !L) return srcs[0];
    const start = blocks[b].start;
    const nx: State = { stack: [], locals: new Array(Math.max(...srcs.map((s) => s.locals.length))) };
    const h = Math.min(...srcs.map((s) => s.stack.length));
    for (let k = 0; k < h; k++) nx.stack.push(L && srcs.length > fwd.length ? mk(`phi@${start}:s${k}`, null, srcs[0].stack[k]?.w ? { w: true } : undefined) : mergeAll(srcs.map((s) => s.stack[k]), `phi@${start}:s${k}`) ?? mk(`phi@${start}:s${k}`, null));
    for (let k = 0; k < nx.locals.length; k++) {
      if (!L) { nx.locals[k] = mergeAll(srcs.map((s) => s.locals[k]), `phi@${start}:${k}`); continue; }
      const base = fwd.length ? mergeAll(fwd.map((s) => s.locals[k]), `phi@${start}:${k}`) : undefined;
      nx.locals[k] = !L.stores.has(k) || !base ? base : mk(`phi@${start}:${k}`, base.t, base.w ? { w: true } : undefined);
    }
    return nx;
  };
  let rounds = 0;
  // `this` stays `this` only while local 0 is never stored to
  let thisStable = !isStatic;
  for (let i = 0; i < g.n && thisStable; i++) { const pc = g.pcs[i], op = bytes[pc]; if (op === 75 || (op === 58 && bytes[pc + 1] === 0) || (op === 196 && bytes[pc + 1] === 58 && bytes.readUInt16BE(pc + 2) === 0)) thisStable = false; }
  if (!thisStable && !isStatic) { locals[0] = mk("this0", `L${cf.name};`); }

  const run = (b: number, s: State, record: boolean) => {
    const B = blocks[b];
    const st = s.stack, lc = s.locals;
    const depth = B.depth, lp = B.loops;
    for (let i = B.first; i <= B.last; i++) {
      const pc = g.pcs[i];
      const op = bytes[pc];
      if (op === 0) continue;
      if (op === 1) { st.push(mk("null", "null")); continue; }
      if (op >= 2 && op <= 8) { st.push(mk(`c${op - 3}`, "I")); continue; }
      if (op <= 10) { st.push(mk(`c${op - 9}L`, "J")); continue; }
      if (op <= 13) { st.push(mk(`c${op - 11}F`, "F")); continue; }
      if (op <= 15) { st.push(mk(`c${op - 14}D`, "D")); continue; }
      if (op === 16) { st.push(mk(`c${bytes.readInt8(pc + 1)}`, "I")); continue; }
      if (op === 17) { st.push(mk(`c${bytes.readInt16BE(pc + 1)}`, "I")); continue; }
      if (op === 18 || op === 19 || op === 20) {
        const idx = op === 18 ? bytes[pc + 1] : bytes.readUInt16BE(pc + 1);
        const tag = cp.tags[idx];
        const t = tag === 3 ? "I" : tag === 4 ? "F" : tag === 5 ? "J" : tag === 6 ? "D" : tag === 7 ? "Ljava/lang/Class;" : tag === 8 ? "Ljava/lang/String;" : tag === 15 ? "Ljava/lang/invoke/MethodHandle;" : tag === 16 ? "Ljava/lang/invoke/MethodType;" : tag === 17 ? cp.indy(idx).desc : null;
        st.push(mk(`k${cp.constant(idx)}`, t));
        continue;
      }
      if (op >= 21 && op <= 25) { const sl = bytes[pc + 1]; st.push(load(lc, sl, TYPES[op - 21] ?? null)); continue; }
      if (op >= 26 && op <= 45) { const g4 = Math.floor((op - 26) / 4); st.push(load(lc, (op - 26) % 4, g4 < 4 ? TYPES[g4] : null)); continue; }
      if (op >= 46 && op <= 53) {
        st.pop(); const arr = st.pop()!;
        const t = op === 46 || op >= 51 ? "I" : op === 47 ? "J" : op === 48 ? "F" : op === 49 ? "D" : arrayElem(arr.t);
        st.push(mk(`e@${pc}`, t));
        continue;
      }
      if (op >= 54 && op <= 58) { store(lc, bytes[pc + 1], st.pop()!); continue; }
      if (op >= 59 && op <= 78) { store(lc, (op - 59) % 4, st.pop()!); continue; }
      if (op >= 79 && op <= 86) { const v = st.pop()!; st.pop(); st.pop(); if (record && op === 83) facts.arrayStores.push(v); continue; }
      if (op === 87) { st.pop(); continue; }
      if (op === 88) { const v = st.pop()!; if (!v.w) st.pop(); continue; }
      if (op === 89) { st.push(st[st.length - 1]); continue; }
      if (op === 90) { const a = st.pop()!, b2 = st.pop()!; st.push(a, b2, a); continue; }
      if (op === 91) { const a = st.pop()!, b2 = st.pop()!; if (b2.w) st.push(a, b2, a); else { const c = st.pop()!; st.push(a, c, b2, a); } continue; }
      if (op === 92) { const a = st.pop()!; if (a.w) st.push(a, a); else { const b2 = st.pop()!; st.push(b2, a, b2, a); } continue; }
      if (op === 93) { const a = st.pop()!; if (a.w) { const b2 = st.pop()!; st.push(a, b2, a); } else { const b2 = st.pop()!, c = st.pop()!; st.push(b2, a, c, b2, a); } continue; }
      if (op === 94) { // dup2_x2: four forms
        const a = st.pop()!;
        if (a.w) { const b2 = st.pop()!; if (b2.w) st.push(a, b2, a); else { const c = st.pop()!; st.push(a, c, b2, a); } }
        else { const b2 = st.pop()!, c = st.pop()!; if (c.w) st.push(b2, a, c, b2, a); else { const d = st.pop()!; st.push(b2, a, d, c, b2, a); } }
        continue;
      }
      if (op === 95) { const a = st.pop()!, b2 = st.pop()!; st.push(a, b2); continue; }
      if (op >= 96 && op <= 115) { st.pop(); st.pop(); st.push(mk(`x@${pc}`, TYPES[(op - 96) % 4])); continue; }
      if (op >= 116 && op <= 119) { const v = st.pop()!; st.push(mk(`x@${pc}`, v.t)); continue; }
      if (op >= 120 && op <= 131) { st.pop(); st.pop(); st.push(mk(`x@${pc}`, op % 2 === 0 ? "I" : "J")); continue; }
      if (op === 132) { const sl = bytes[pc + 1]; lc[sl] = mk(`inc@${pc}`, "I"); for (const l of lp) loops[l].iinc.add(sl); continue; }
      if (op >= 133 && op <= 147) {
        st.pop();
        const t = ["J", "F", "D", "I", "F", "D", "I", "J", "D", "I", "J", "F", "I", "I", "I"][op - 133];
        st.push(mk(`x@${pc}`, t)); continue;
      }
      if (op >= 148 && op <= 152) { st.pop(); st.pop(); st.push(mk(`x@${pc}`, "I")); continue; }
      if (op >= 153 && op <= 158) { st.pop(); continue; }
      if (op >= 159 && op <= 166) {
        const b2 = st.pop()!, a = st.pop()!;
        if (record && depth > 0) facts.compares.push({ pc, op, a, b: b2, loops: lp });
        continue;
      }
      if (op === 167 || op === 200) continue;
      if (op === 168 || op === 201) { st.push(mk(`ret@${pc}`, null)); continue; }
      if (op === 169) continue;
      if (op === 170 || op === 171) { st.pop(); continue; }
      if (op >= 172 && op <= 176) { const v = st.pop()!; if (record && op === 176) facts.returns.push(v); continue; }
      if (op === 177) continue;
      if (op === 178) { const r = cp.ref(bytes.readUInt16BE(pc + 1)); st.push(mk(`s:${r.owner}.${r.name}`, r.desc)); continue; }
      if (op === 179) { const r = cp.ref(bytes.readUInt16BE(pc + 1)); const v = st.pop()!; if (record) facts.putFields.push({ pc, ...r, obj: null, value: v, depth }); continue; }
      if (op === 180) { const r = cp.ref(bytes.readUInt16BE(pc + 1)); const o = st.pop()!; st.push(mk(`f(${o.k}).${r.name}`, r.desc)); continue; }
      if (op === 181) { const r = cp.ref(bytes.readUInt16BE(pc + 1)); const v = st.pop()!; const o = st.pop()!; if (record) facts.putFields.push({ pc, ...r, obj: o, value: v, depth }); continue; }
      if (op >= 182 && op <= 185) {
        const r = cp.ref(bytes.readUInt16BE(pc + 1));
        const np = paramTypes(r.desc).length;
        const args = st.splice(st.length - np, np);
        const recv = op === 184 ? undefined : st.pop();
        const ret = callValue(pc, r, recv, args);
        if (record) facts.invokes.push({ ...r, pc, op, depth, loops: lp, recv, args, ret });
        if (ret) st.push(ret);
        continue;
      }
      if (op === 186) {
        const d = cp.indy(bytes.readUInt16BE(pc + 1));
        const np = paramTypes(d.desc).length;
        const captured = st.splice(st.length - np, np);
        const v = mk(`indy@${pc}`, returnType(d.desc));
        if (record) {
          const bs = cf.bootstraps[d.bsm];
          let impl: Indy["impl"];
          if (bs && bs.handle.ref.owner === "java/lang/invoke/LambdaMetafactory") {
            const a = bs.args[1];
            if (a && cp.tags[a] === 15) { const h = cp.handle(a); impl = { ...h.ref, kind: h.kind }; }
          }
          facts.indys.push({ pc, depth, loops: lp, key: v.k, name: d.name, desc: d.desc, impl, captured });
        }
        st.push(v);
        continue;
      }
      if (op === 187) { st.push(mk(`new@${pc}`, `L${cp.name(bytes.readUInt16BE(pc + 1))};`)); continue; }
      if (op === 188) { st.pop(); st.push(mk(`new@${pc}`, "[" + "ZCFDBSIJ"[bytes[pc + 1] - 4])); continue; }
      if (op === 189) { st.pop(); const c = cp.name(bytes.readUInt16BE(pc + 1)); st.push(mk(`new@${pc}`, c[0] === "[" ? "[" + c : `[L${c};`)); continue; }
      if (op === 190) { st.pop(); st.push(mk(`x@${pc}`, "I")); continue; }
      if (op === 191) { st.pop(); continue; }
      if (op === 192) { const v = st.pop()!; const c = cp.name(bytes.readUInt16BE(pc + 1)); st.push({ k: v.k, t: c[0] === "[" ? c : `L${c};`, call: v.call }); continue; }
      if (op === 193) { st.pop(); st.push(mk(`x@${pc}`, "I")); continue; }
      if (op === 194 || op === 195) { st.pop(); continue; }
      if (op === 196) {
        const op2 = bytes[pc + 1], sl = bytes.readUInt16BE(pc + 2);
        if (op2 >= 21 && op2 <= 25) st.push(load(lc, sl, TYPES[op2 - 21] ?? null));
        else if (op2 >= 54 && op2 <= 58) store(lc, sl, st.pop()!);
        else if (op2 === 132) { lc[sl] = mk(`inc@${pc}`, "I"); for (const l of lp) loops[l].iinc.add(sl); }
        continue;
      }
      if (op === 197) { const dims = bytes[pc + 3]; st.splice(st.length - dims, dims); st.push(mk(`new@${pc}`, cp.name(bytes.readUInt16BE(pc + 1)))); continue; }
      if (op === 198 || op === 199) { st.pop(); continue; }
      throw new Error(`opcode ${op} at ${pc}`);
    }
  };
  // No back edges (no loops, handlers after their ranges: most methods): blocks in pc order see every predecessor
  // first, so one pass both settles the states and records the events.
  if (blocks.every((B, b) => B.succ.every((s) => s > b) && B.exc.every((s) => s > b))) {
    for (let b = 0; b < blocks.length; b++) {
      const s = join(b);
      if (!s) continue;
      inS[b] = s;
      const cur: State = { stack: s.stack.slice(), locals: s.locals.slice() };
      run(b, cur, true);
      outS[b] = cur;
    }
    return facts;
  }
  const work: number[] = [0];
  const queued = new Uint8Array(blocks.length); queued[0] = 1;
  while (work.length) {
    if (++rounds > blocks.length * 50) throw new Error("dataflow did not converge");
    const b = work.shift()!;
    queued[b] = 0;
    const s = join(b);
    if (!s) continue;
    const inChanged = !inS[b] || !sameState(inS[b]!, s);
    inS[b] = s;
    const cur: State = { stack: s.stack.slice(), locals: s.locals.slice() };
    run(b, cur, false);
    if (!inChanged && outS[b] && sameState(outS[b]!, cur)) continue;
    outS[b] = cur;
    for (const x of blocks[b].succ) if (!queued[x]) { queued[x] = 1; work.push(x); }
    for (const x of blocks[b].exc) if (!queued[x]) { queued[x] = 1; work.push(x); }
  }
  // final pass with the settled entry states records the events once per instruction
  for (let b = 0; b < blocks.length; b++) {
    const s = inS[b] && join(b);
    if (!s) continue; // unreachable code
    run(b, { stack: s.stack.slice(), locals: s.locals.slice() }, true);
  }
  return facts;
}

// A loaded value is the stored value plus the slot it came from. Each (value, slot) pair is made once and reused
// (allocation per load made GC the main cost of a corpus scan).
type Loaded = V & { base?: V; loaded?: Loaded[] };
function load(lc: (V | undefined)[], slot: number, t: string | null): V {
  const v = (lc[slot] ?? mk(`u${slot}`, t)) as Loaded;
  const w = wide(t);
  if (v.ls === slot && !!v.w === w) return v;
  const base = (v.base ?? v) as Loaded;
  let c = base.loaded?.[slot];
  if (!c || !!c.w !== w) {
    c = { k: base.k, t: base.t, w: w || undefined, ls: slot, call: base.call, base };
    (base.loaded ??= [])[slot] = c;
  }
  return c;
}
function store(lc: (V | undefined)[], slot: number, v: V) {
  lc[slot] = (v as Loaded).base ?? v;
  if (v.w) lc[slot + 1] = undefined;
}

/** A hash of a method's bytecode with every constant-pool reference spelled out, so it survives a reshuffled pool. */
export function shapeHash(cp: ConstPool, code: Buffer): string {
  const parts: string[] = [];
  const { pcs, n } = decode(code);
  for (let i = 0; i < n; i++) {
    const pc = pcs[i], op = code[pc];
    let s = String(op);
    if (op === 18) s += cp.constant(code[pc + 1]);
    else if (op === 19 || op === 20 || (op >= 178 && op <= 184) || op === 187 || op === 189 || op === 192 || op === 193) {
      const idx = code.readUInt16BE(pc + 1);
      const t = cp.tags[idx];
      s += t === 9 || t === 10 || t === 11 ? (({ owner, name, desc }) => `${owner}.${name}${desc}`)(cp.ref(idx)) : cp.constant(idx);
    } else if (op === 185) s += (({ owner, name, desc }) => `${owner}.${name}${desc}`)(cp.ref(code.readUInt16BE(pc + 1)));
    else if (op === 186) s += cp.constant(code.readUInt16BE(pc + 1));
    else if (op === 197) s += cp.constant(code.readUInt16BE(pc + 1)) + code[pc + 3];
    else if ((op >= 153 && op <= 168) || op === 198 || op === 199 || op === 200 || op === 201 || op === 170 || op === 171) {
      s += ":" + targets(code, pc).map((t) => t - pc).join(",");
    } else for (let k = 1; k < insnLength(code, pc); k++) s += "," + code[pc + k];
    parts.push(s);
  }
  return createHash("sha256").update(parts.join(";")).digest("hex").slice(0, 16);
}
