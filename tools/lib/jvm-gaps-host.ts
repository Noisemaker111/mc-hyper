/**
 * Reads the host bodies out of blood-jvm's own dispatch source: which (owner, name, descriptor)
 * does the VM answer itself instead of running bytecode. No hand-kept list to drift.
 */

export interface Atom { v: "owner" | "name" | "desc"; lit: string; prefix?: boolean }
export interface Rule { atoms: Atom[]; fn: string; file: string; line: number }

interface Tok { t: string; str?: boolean; line: number }

const VARS: Record<string, Atom["v"]> = {
  owner: "owner", cname: "owner", class_name: "owner", rm_owner: "owner", impl_owner: "owner",
  name: "name", mname: "name", fname: "name", rm_name: "name",
  desc: "desc", mdesc: "desc", descriptor: "desc",
};

/** Host object kinds whose handlers dispatch on method name only. */
const KINDS: Record<string, string> = {
  HashMapObj: "java/util/HashMap", HashSetObj: "java/util/HashSet", ArrayListObj: "java/util/ArrayList",
  StringObj: "java/lang/String", StringBuilderObj: "java/lang/StringBuilder", IteratorObj: "java/util/Iterator",
  StreamObj: "java/util/stream/Stream", OptionalObj: "java/util/Optional", BitSetObj: "java/util/BitSet",
  UuidObj: "java/util/UUID", ByteBufferObj: "java/nio/ByteBuffer", AtomicObj: "java/util/concurrent/atomic/AtomicReference",
  LoggerObj: "org/slf4j/Logger", PathObj: "java/nio/file/Path", ClassObj: "java/lang/Class",
  ReflectFieldObj: "java/lang/reflect/Field", ReflectMethodObj: "java/lang/reflect/Method",
  MethodHandleObj: "java/lang/invoke/MethodHandle", VarHandleObj: "java/lang/invoke/VarHandle",
  MethodTypeObj: "java/lang/invoke/MethodType", LookupObj: "java/lang/invoke/MethodHandles$Lookup",
};

function lex(src: string): Tok[] {
  const out: Tok[] = [];
  const re = /\/\/[^\n]*|"((?:\\.|[^"\\])*)"|'(?:\\.|[^'\\])+'|[A-Za-z_][A-Za-z0-9_]*|==|!=|&&|\|\||=>|\n|\S/g;
  let line = 1;
  for (let m; (m = re.exec(src));) {
    const s = m[0];
    if (s === "\n") line++;
    else if (s.startsWith("//")) continue;
    else if (m[1] !== undefined) out.push({ t: m[1].replaceAll("$$", "$"), str: true, line });
    else out.push({ t: s, line });
  }
  return out;
}

interface Fn { name: string; file: string; body: Tok[]; handler: boolean }

function functions(file: string, toks: Tok[]): Fn[] {
  const out: Fn[] = [];
  for (let i = 0; i < toks.length; i++) {
    if (toks[i].str || toks[i].t !== "fn") continue;
    let j = i + 1;
    let name = toks[j].t;
    while (toks[j + 1]?.t === ".") { j += 2; name = toks[j].t; }
    let depth = 0, k = j + 1;
    for (; k < toks.length; k++) {
      const t = toks[k].t;
      if (t === "(" || t === "[") depth++;
      else if (t === ")" || t === "]") depth--;
      else if (t === "{" && depth === 0 && !(toks[k - 1].t === "needs" || toks[k - 1].t === "fails")) break;
      else if (t === "{") k = close(toks, k);
    }
    const sig = toks.slice(i, k).map((t) => t.t).join("");
    const end = close(toks, k);
    const handler = sig.includes("Option<Option<JvmVal>>") || name === "intrinsic_id" || name === "try_host_static_field";
    out.push({ name, file, body: toks.slice(k + 1, end), handler });
    i = end;
  }
  return out;
}

function close(toks: Tok[], open: number): number {
  let depth = 0;
  for (let i = open; i < toks.length; i++) {
    if (toks[i].str) continue;
    if (toks[i].t === "{") depth++;
    else if (toks[i].t === "}" && --depth === 0) return i;
  }
  return toks.length - 1;
}

/** A condition as OR-of-ANDs over the atoms we understand; anything else is "true". */
type Dnf = Atom[][];
const TRUE: Dnf = [[]];
const and = (a: Dnf, b: Dnf): Dnf => a.flatMap((x) => b.map((y) => [...x, ...y])).filter(consistent);
const consistent = (atoms: Atom[]) =>
  (["owner", "name", "desc"] as const).every((v) => new Set(atoms.filter((a) => a.v === v && !a.prefix).map((a) => a.lit)).size < 2);

/** `negate` turns `a != x || b != y` (the early-return guard) into what survives it: a == x && b == y. */
function condition(toks: Tok[], negate: boolean, predicates: Map<string, string[]>): Dnf {
  const split = (ts: Tok[], op: string) => {
    const parts: Tok[][] = [[]];
    let depth = 0;
    for (const t of ts) {
      if (!t.str && (t.t === "(" || t.t === "[" || t.t === "{")) depth++;
      if (!t.str && (t.t === ")" || t.t === "]" || t.t === "}")) depth--;
      if (depth === 0 && !t.str && t.t === op) parts.push([]);
      else parts[parts.length - 1].push(t);
    }
    return parts;
  };
  const ors = split(toks, "||");
  if (ors.length > 1) {
    const parts = ors.map((p) => condition(p, negate, predicates));
    return negate ? parts.reduce(and, TRUE) : parts.flat();
  }
  const ands = split(toks, "&&");
  if (ands.length > 1) {
    const parts = ands.map((p) => condition(p, negate, predicates));
    // negated AND is an OR, except when the other operands are unknown (kept as the known ones)
    return negate ? (parts.every((p) => p !== TRUE) ? parts.flat() : parts.filter((p) => p !== TRUE).flat()) : parts.reduce(and, TRUE);
  }
  if (toks[0]?.t === "(" && toks[toks.length - 1].t === ")") return condition(toks.slice(1, -1), negate, predicates);
  const [a, b, c] = toks;
  if (toks.length === 3 && VARS[a.t] && c.str && b.t === (negate ? "!=" : "==")) return [[{ v: VARS[a.t], lit: c.t }]];
  if (!negate && VARS[a?.t] && b?.t === "." && c?.t === "starts_with" && toks[4]?.str)
    return [[{ v: VARS[a.t], lit: toks[4].t, prefix: true }]];
  const list = predicates.get(a?.t ?? "");
  if (!negate && list && b?.t === "(" && VARS[c?.t]) return list.map((lit) => [{ v: VARS[c.t], lit }]);
  return TRUE;
}

interface Call { callee: string; ctx: Dnf }

/** Walks a handler body, recording the constraint context of every answer and nested handler call. */
function walk(fn: Fn, handlers: Set<string>, predicates: Map<string, string[]>) {
  const rules: { ctx: Dnf; line: number }[] = [];
  const calls: Call[] = [];
  const toks = fn.body;
  const block = (from: number, to: number, outer: Dnf) => {
    let ctx = outer;
    let chain: Dnf = outer;
    for (let i = from; i < to; i++) {
      const t = toks[i];
      if (t.str) continue;
      // `match owner { "a/B" => .. }`: each string arm pins the variable it matches on.
      if (t.t === "match" && VARS[toks[i + 1]?.t] && toks[i + 2]?.t === "{") {
        const end = close(toks, i + 2);
        const arms: { lits: string[]; from: number; arrow: number }[] = [];
        let depth = 0;
        for (let j = i + 3; j < end; j++) {
          const s = toks[j].str ? "" : toks[j].t;
          if (s === "(" || s === "[" || s === "{") depth++;
          else if (s === ")" || s === "]" || s === "}") depth--;
          else if (depth === 0 && s === "=>") {
            let k = j - 1;
            const lits: string[] = [];
            while (toks[k].str) {
              lits.push(toks[k].t);
              if (toks[k - 1].t !== "|") break;
              k -= 2;
            }
            arms.push({ lits, from: lits.length ? k : j - 1, arrow: j });
          }
        }
        arms.forEach((arm, n) => {
          const to = n + 1 < arms.length ? arms[n + 1].from : end;
          const pinned = arm.lits.map((lit): Atom[] => [{ v: VARS[toks[i + 1].t], lit }]);
          block(arm.arrow + 1, to, arm.lits.length ? and(ctx, pinned) : ctx);
        });
        i = end;
        continue;
      }
      if (t.t === "if") {
        let depth = 0, j = i + 1;
        for (; j < to; j++) {
          const s = toks[j].t;
          if (s === "(" || s === "[") depth++;
          else if (s === ")" || s === "]") depth--;
          else if (s === "{" && depth === 0) {
            if (toks[j - 1].t !== "..") break;
            j = close(toks, j);
          }
        }
        const cond = toks.slice(i + 1, j);
        // `x is .Kind { .. }` patterns carry braces; take the block after the pattern.
        if (cond.some((c) => c.t === "is")) while (toks[close(toks, j) + 1]?.t === "{") j = close(toks, j) + 1;
        const end = close(toks, j);
        const kind = cond.map((c) => KINDS[c.t]).find(Boolean) ?? toks.slice(j, j + 4).map((c) => KINDS[c.t]).find(Boolean);
        let inner = and(ctx, condition(cond, false, predicates));
        if (kind && !inner.some((c) => c.some((a) => a.v === "owner"))) inner = and(inner, [[{ v: "owner", lit: kind }]]);
        cond.forEach((c, n) => { if (!c.str && handlers.has(c.t) && cond[n + 1]?.t === "(") calls.push({ callee: c.t, ctx }); });
        block(j + 1, end, inner);
        const body = toks.slice(j + 1, end).map((x) => x.t).join(" ");
        if (body === "return . None") ctx = and(ctx, condition(cond, true, predicates));
        chain = ctx;
        i = end;
        continue;
      }
      if (t.t === "else" && toks[i + 1]?.t === "{") {
        const end = close(toks, i + 1);
        block(i + 2, end, chain);
        i = end;
        continue;
      }
      if (t.t === "=>") {
        // match arm: a host-kind pattern constrains the owner when nothing else does
        const back = toks.slice(Math.max(from, i - 8), i).map((c) => KINDS[c.t]).filter(Boolean).pop();
        if (back && toks[i + 1]?.t === "{" && !ctx.some((c) => c.some((a) => a.v === "owner"))) {
          const end = close(toks, i + 1);
          block(i + 2, end, and(ctx, [[{ v: "owner", lit: back }]]));
          i = end;
        }
        continue;
      }
      if (t.t === "{") {
        const end = close(toks, i);
        block(i + 1, end, ctx);
        i = end;
        continue;
      }
      const answers =
        (t.t === "." && toks[i + 1]?.t === "Some" && toks[i + 3]?.t === "." && (toks[i + 4]?.t === "Some" || toks[i + 4]?.t === "None")) ||
        (t.t === "return" && toks[i + 1]?.t.startsWith("INTRINSIC_") && toks[i + 1].t !== "INTRINSIC_NONE") ||
        (fn.name === "try_host_static_field" && t.t === "." && toks[i + 1]?.t === "Some" && toks[i + 2]?.t === "(");
      if (answers) rules.push({ ctx, line: t.line });
      if (handlers.has(t.t) && toks[i + 1]?.t === "(") calls.push({ callee: t.t, ctx });
    }
  };
  block(0, toks.length, TRUE);
  return { rules, calls };
}

export interface HostBodies { methods: Rule[]; fields: Rule[] }

export function hostBodies(sources: { file: string; text: string }[]): HostBodies {
  const all = sources.flatMap((s) => functions(s.file, lex(s.text)));
  const predicates = new Map<string, string[]>(
    all.filter((f) => f.name.startsWith("is_")).map((f) => [f.name, f.body.filter((t) => t.str && t.t.includes("/")).map((t) => t.t)]),
  );
  const handlers = all.filter((f) => f.handler);
  const names = new Set(handlers.map((f) => f.name));
  const walked = new Map(handlers.map((f) => [f.name, { fn: f, ...walk(f, names, predicates) }]));
  // Entry points are what the interpreter itself calls; a handler only other handlers call inherits their guards.
  const entries = new Set(all.filter((f) => !f.handler).flatMap((f) => f.body.filter((t, i) => !t.str && names.has(t.t) && f.body[i + 1]?.t === "(").map((t) => t.t)));
  const methods = new Map<string, Rule>();
  const fields = new Map<string, Rule>();
  const visit = (name: string, ctx: Dnf, seen: string[]) => {
    const w = walked.get(name)!;
    const into = name === "try_host_static_field" ? fields : methods;
    for (const r of w.rules) {
      for (const atoms of and(ctx, r.ctx)) {
        if (!atoms.some((a) => a.v === "name" || a.v === "owner")) continue;
        const key = atoms.map((a) => `${a.v}${a.prefix ? "^" : "="}${a.lit}`).sort().join("|");
        if (!into.has(key)) into.set(key, { atoms, fn: name, file: w.fn.file, line: r.line });
      }
    }
    for (const c of w.calls) if (!seen.includes(c.callee)) visit(c.callee, and(ctx, c.ctx), [...seen, c.callee]);
  };
  for (const name of entries) visit(name, TRUE, [name]);
  return { methods: [...methods.values()], fields: [...fields.values()] };
}

/** Indexes rules by method name so a whole JDK can be checked in one pass. */
export function matcher(rules: Rule[]) {
  const byName = new Map<string, Rule[]>();
  const rest: Rule[] = [];
  for (const r of rules) {
    const n = r.atoms.find((a) => a.v === "name" && !a.prefix);
    if (n) (byName.get(n.lit) ?? byName.set(n.lit, []).get(n.lit)!).push(r);
    else rest.push(r);
  }
  return (owner: string, name: string, desc: string): Rule | undefined => {
    const value = { owner, name, desc };
    const ok = (r: Rule) => r.atoms.every((a) => (a.prefix ? value[a.v].startsWith(a.lit) : value[a.v] === a.lit));
    return byName.get(name)?.find(ok) ?? rest.find(ok);
  };
}
