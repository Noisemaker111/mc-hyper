// Offline Server Map M3 F1 planner: traces an F1 row's list provenance (`local`, `field`, `param`, or `getter`)
// to its concrete `new ArrayList(...)` / `new LinkedList(...)` allocation site within the mod jar, verifies
// constructor compatibility and element equality rules, and produces a fail-closed `F1Fix` spec with `shapeHash`.
// Structural bytecode only — zero mod, package, or game names.
import { ACC_STATIC, type ClassFile, type MethodInfo } from "../lib/jar.ts";
import { analyzeMethod, shapeHash } from "./bytecode.ts";
import type { Row } from "./corpus.ts";

export type F1ListKind = "ArrayList" | "LinkedList";

export interface F1Alloc {
  kind: F1ListKind;
  class: string;
  method: string;
  desc: string;
  pc: number;
  shapeHash: string;
}

export interface F1Fix {
  family: "F1-indexed-list";
  kind: F1ListKind;
  allocs: F1Alloc[];
}

export interface F1PlanResult {
  fix?: F1Fix;
  reason?: string;
}

const ARRAY_LIST = "java/util/ArrayList";
const LINKED_LIST = "java/util/LinkedList";
const SUPPORTED_CTORS: Record<F1ListKind, Set<string>> = {
  ArrayList: new Set(["()V", "(I)V", "(Ljava/util/Collection;)V"]),
  LinkedList: new Set(["()V", "(Ljava/util/Collection;)V"]),
};

function kindOfNew(cf: ClassFile, m: MethodInfo, pc: number): F1ListKind | null {
  if (!m.code || pc < 0 || pc + 2 >= m.code.bytes.length) return null;
  if (m.code.bytes[pc] !== 187) return null; // NEW
  const owner = cf.cp.name(m.code.bytes.readUInt16BE(pc + 1));
  if (owner === ARRAY_LIST) return "ArrayList";
  if (owner === LINKED_LIST) return "LinkedList";
  return null;
}

function ctorSupported(cf: ClassFile, m: MethodInfo, newPc: number, kind: F1ListKind): boolean {
  if (!m.code) return false;
  const facts = analyzeMethod(cf, m);
  if (!facts) return false;
  const owner = kind === "ArrayList" ? ARRAY_LIST : LINKED_LIST;
  const init = facts.invokes.find(
    (inv) => inv.op === 183 && inv.owner === owner && inv.name === "<init>" && inv.recv?.k === `new@${newPc}`,
  );
  return !!init && SUPPORTED_CTORS[kind].has(init.desc);
}

function makeAlloc(cf: ClassFile, m: MethodInfo, pc: number): F1Alloc | null {
  const kind = kindOfNew(cf, m, pc);
  if (!kind || !m.code) return null;
  if (!ctorSupported(cf, m, pc, kind)) return null;
  return {
    kind,
    class: cf.name,
    method: m.name,
    desc: m.desc,
    pc,
    shapeHash: shapeHash(cf.cp, m.code.bytes),
  };
}

function packFix(allocs: F1Alloc[]): F1Fix | null {
  if (allocs.length === 0 || allocs.length > 8) return null;
  return {
    family: "F1-indexed-list",
    kind: allocs[0].kind,
    allocs,
  };
}

function findFieldAllocs(cf: ClassFile, fieldName: string): F1Alloc[] {
  const found: F1Alloc[] = [];
  const seen = new Set<string>();
  for (const m of cf.methods) {
    if (!m.code) continue;
    const facts = analyzeMethod(cf, m);
    if (!facts) continue;
    for (const pf of facts.putFields) {
      if (pf.owner !== cf.name || pf.name !== fieldName) continue;
      const nm = pf.value.k.match(/^new@(\d+)$/);
      if (!nm) continue;
      const alloc = makeAlloc(cf, m, Number(nm[1]));
      if (alloc) {
        const key = `${alloc.class}.${alloc.method}${alloc.desc}@${alloc.pc}`;
        if (!seen.has(key)) { seen.add(key); found.push(alloc); }
      }
    }
  }
  return found;
}

function findGetterReturnField(classes: Map<string, ClassFile>, owner: string, methodName: string, retDesc: string): { cf: ClassFile; field: string } | null {
  const cf = classes.get(owner);
  if (!cf) return null;
  const m = cf.methods.find((x) => x.name === methodName && x.desc === `()${retDesc}` && x.code);
  if (!m) return null;
  const facts = analyzeMethod(cf, m);
  if (!facts || facts.returns.length !== 1) return null;
  const fm = facts.returns[0].k.match(/^f\(this\)\.(.+)$/);
  if (!fm) return null;
  return { cf, field: fm[1] };
}

function receiverOwnerFromExpr(expr: string, selfClass: string): string | null {
  if (expr === "this") return selfClass;
  const call = expr.match(/\)[L]([^;]+);$/);
  if (call) return call[1];
  return null;
}

/** Plans an F1 indexed-list fix for one row using the parsed classes of its jar. */
export function planF1Row(row: Row, classes: Map<string, ClassFile>): F1PlanResult {
  if (row.finder !== "F1") return { reason: "not an F1 row" };
  const eq = String(row.facts.elementEquality ?? "");
  if (eq.startsWith("equals-only") || eq.startsWith("hashCode-only")) {
    return { reason: `incompatible element equality contract (${eq})` };
  }
  const on = row.facts.on as { key?: string; kind?: string; type?: string } | undefined;
  if (!on?.key || !on?.kind) return { reason: "missing receiver provenance" };

  const cf = classes.get(row.where.class);
  if (!cf) return { reason: `class ${row.where.class} not found in jar` };
  const method = cf.methods.find((m) => m.name === row.where.method && m.desc === row.where.desc);
  if (!method?.code) return { reason: `method ${row.where.method}${row.where.desc} has no code` };

  // Case 1: local allocation in the same method (`new@<pc>`)
  if (on.kind === "local") {
    const nm = on.key.match(/^new@(\d+)$/);
    if (!nm) return { reason: `local receiver ${on.key} is not a direct allocation` };
    const alloc = makeAlloc(cf, method, Number(nm[1]));
    return alloc ? { fix: packFix([alloc])! } : { reason: `local ${on.key} is not a supported ArrayList/LinkedList constructor` };
  }

  // Case 2: field of `this` (`f(this).name`) or static field (`s:owner.name`)
  if (on.kind === "field" || on.kind === "static") {
    let owner = cf.name;
    let fieldName: string | null = null;
    const fm = on.key.match(/^f\(this\)\.(.+)$/);
    const sm = on.key.match(/^s:([^.]+)\.(.+)$/);
    if (fm) fieldName = fm[1];
    else if (sm) { owner = sm[1]; fieldName = sm[2]; }
    if (!fieldName) return { reason: `unsupported field provenance ${on.key}` };
    const ownerCf = classes.get(owner);
    if (!ownerCf) return { reason: `field owner ${owner} not in jar` };
    const allocs = findFieldAllocs(ownerCf, fieldName);
    const fix = packFix(allocs);
    if (fix) return { fix };
    return { reason: allocs.length === 0 ? `no supported ArrayList/LinkedList store to ${owner}.${fieldName}` : `too many allocations (${allocs.length}) for ${owner}.${fieldName}` };
  }

  // Case 3: parameter (`p<slot>`) passed by a caller in the same jar
  if (on.kind === "param") {
    const pm = on.key.match(/^p(\d+)$/);
    if (!pm) return { reason: `unexpected param key ${on.key}` };
    const isStatic = (method.access & ACC_STATIC) !== 0;
    const paramNum = Number(pm[1]);
    const argIdx = isStatic ? paramNum : paramNum - 1;
    if (argIdx < 0) return { reason: `invalid parameter index ${on.key}` };

    const found: F1Alloc[] = [];
    const seen = new Set<string>();
    for (const callerCf of classes.values()) {
      for (const cm of callerCf.methods) {
        if (!cm.code) continue;
        if (callerCf.name === cf.name && cm.name === method.name && cm.desc === method.desc) continue;
        const facts = analyzeMethod(callerCf, cm);
        if (!facts) continue;
        for (const inv of facts.invokes) {
          if (inv.owner !== cf.name || inv.name !== method.name || inv.desc !== method.desc) continue;
          const arg = inv.args[argIdx];
          if (!arg) continue;
          const nm = arg.k.match(/^new@(\d+)$/);
          if (nm) {
            const alloc = makeAlloc(callerCf, cm, Number(nm[1]));
            if (alloc) {
              const key = `${alloc.class}.${alloc.method}${alloc.desc}@${alloc.pc}`;
              if (!seen.has(key)) { seen.add(key); found.push(alloc); }
            }
          } else {
            const fm = arg.k.match(/^f\(this\)\.(.+)$/);
            if (fm) {
              for (const alloc of findFieldAllocs(callerCf, fm[1])) {
                const key = `${alloc.class}.${alloc.method}${alloc.desc}@${alloc.pc}`;
                if (!seen.has(key)) { seen.add(key); found.push(alloc); }
              }
            }
          }
        }
      }
    }
    const fix = packFix(found);
    if (fix) return { fix };
    return { reason: found.length === 0 ? `no same-jar caller passes a supported ArrayList/LinkedList for ${on.key}` : `too many caller allocations (${found.length}) for ${on.key}` };
  }

  // Case 4: getter chain (`r(<recv>).<getter>()<retDesc>`) returning a field allocated in the same jar
  if (on.kind === "getter") {
    const gm = on.key.match(/^r\((.+)\)\.([^.()]+)\(\)(.+)$/);
    if (!gm) return { reason: `unsupported getter provenance ${on.key}` };
    const recvOwner = receiverOwnerFromExpr(gm[1], cf.name);
    if (!recvOwner) return { reason: `cannot resolve getter receiver ${gm[1]}` };
    const target = findGetterReturnField(classes, recvOwner, gm[2], gm[3]);
    if (!target) return { reason: `getter ${recvOwner}.${gm[2]}() does not return a single field in this jar` };
    const allocs = findFieldAllocs(target.cf, target.field);
    const fix = packFix(allocs);
    if (fix) return { fix };
    return { reason: allocs.length === 0 ? `no supported ArrayList/LinkedList store to ${target.cf.name}.${target.field}` : `too many allocations (${allocs.length}) for ${target.cf.name}.${target.field}` };
  }

  return { reason: `unsupported receiver kind ${on.kind}` };
}
