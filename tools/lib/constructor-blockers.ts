import {partition} from "./constructor-lanes";
import {compare, initializerEvents, type Attempt} from "./constructor-results";

type Observations = {rows:Attempt[], errors:string};
type Member = {name:string, desc:string, access:number};
type Lookup = (name:string) => {name:string, fields:Member[], methods:Member[]} | undefined;
type EnumLookup = (name:string) => {name:string, access:number, superName:string|null, methods:Member[]} | undefined;

// Narrow experiment for an executable enum whose original loader patch
// added an instance method. Never treat the declaration as a working call.
export function patchedEnumCandidates(run:Observations, named:EnumLookup, patch:EnumLookup, excluded:Set<string>) {
  const events = [...run.rows.filter(r=>r.status==="failed").map(row=>({row,error:row.error})),
    ...initializerEvents(run.errors,run.rows)];
  const hits = new Map<string,{owner:string, jars:Set<number>}>();
  for (const {row,error} of events) {
    const match = /^method not found: ([^.:\s]+)\.([^:(<>]+)(\(.*)$/.exec(error);
    if (!match) continue;
    const [,owner,name,desc] = match;
    if (excluded.has(owner)) continue;
    const base = named(owner), replacement = patch(owner);
    if (!base || !replacement || ![base,replacement].every(c=>
      c.name===owner && (c.access&0x4000)!==0 && c.superName==="java/lang/Enum")) continue;
    const exact = (m:Member)=>m.name===name && m.desc===desc;
    if (base.methods.some(exact) || !replacement.methods.some(m=>
      exact(m) && (m.access & (0x0001|0x0008|0x0100|0x0400))===0x0001)) continue;
    if (!hits.has(error)) hits.set(error,{owner,jars:new Set()});
    hits.get(error)!.jars.add(row.jar);
  }
  return [...hits].map(([error,{owner,jars}])=>({error,owner,jars:[...jars]}));
}

// Evidence of a declaration only. Inherited members, initialization order
// and the availability of other providers need independent execution checks.
export function gameDeclaration(error:string, named:Lookup, patched?:Lookup) {
  const m = /^(field|method|class) not found: (net\/minecraft\/[^.:\s]+)(?:\.([^:(]+)([:(].*))?$/.exec(error);
  if (!m) return;
  const [,kind,owner,name,tail] = m;
  const replacement = patched?.(owner);
  const type = replacement ?? named(owner);
  if (type?.name !== owner) return;
  const source = replacement ? "patched" : "named";
  if (kind === "class" && !name) return {owner,source,kind,signature:owner};
  if (!name || !tail || kind === "class" || (kind === "field") !== tail.startsWith(":")) return;
  const members = kind === "field" ? type.fields : type.methods;
  const member = members.find(f=>f.name===name && f.desc===tail.replace(/^:/,""));
  if (!member) return;
  return {owner,source,kind:(member.access & 8 ? "static " : "instance ")+kind,signature:owner+"."+name+tail};
}

const stop = (message:string) => message.replace(/FieldOutOfBounds\(\d+, /g,"FieldOutOfBounds(handle, ")
  .replace(/object#\d+/g,"object#?").replace(/ObjHandle\(\d+\)/g,"ObjHandle(?)");

export function blockerReport(a:Observations,b:Observations,named:Lookup,patched?:Lookup) {
  const before = partition(a.rows,a.errors), after = partition(b.rows,b.errors);
  const diff = compare(a.rows,b.rows,{before:a.errors,after:b.errors});
  const changed = new Set(diff.changed.map(c=>c.jar));
  const affected = new Map<string,Set<number>>();
  const owners = new Set<string>();
  const details = [];
  for (const [jar,prior] of before) {
    if (prior.lane === "clean") continue;
    const current = after.get(jar);
    if (!current || current.attempts !== prior.attempts) throw Error("Changed attempts for jar " + jar);
    const failures = b.rows.flatMap((row,i)=>{
      if (row.jar !== jar || row.status !== "failed") return [];
      const match = gameDeclaration(row.error,named,patched);
      if (match) {
        owners.add(match.owner);
        if (!affected.has(match.signature)) affected.set(match.signature,new Set());
        affected.get(match.signature)!.add(jar);
      }
      return [{caller:row.owner,previous:a.rows[i].error,observed:row.error,match}];
    });
    const moved = b.rows.some((r,i)=>r.jar===jar && (r.status!==a.rows[i].status ||
      stop(r.error)!==stop(a.rows[i].error)));
    const outcome = current.lane==="clean" ? "clean" : moved ? "changed" : "same";
    details.push({jar,originalGroup:prior.lane,outcome,observationChanged:changed.has(jar),
      failures,initializers:current.initializers});
  }
  const dependencies = [...affected].map(([signature,jars])=>({signature,jars:[...jars]}))
    .sort((a,b)=>b.jars.length-a.jars.length || a.signature.localeCompare(b.signature));
  const totals = {
    originalFailures:details.length,
    clean:details.filter(j=>j.outcome==="clean").length,
    changedStop:details.filter(j=>j.outcome==="changed").length,
    sameStop:details.filter(j=>j.outcome==="same").length,
    matchedJars:details.filter(j=>j.failures.some(f=>f.match)).length,
    signatures:dependencies.length, owners:owners.size,
    lostCleanCalls:diff.cleanLosses,lostReturns:diff.returnToFailure,missingWriters:diff.callersWithRemovedWrites,
  };
  return {totals,dependencies,details};
}

// Require a separately checked provider contract and an exact static field.
// A declaration alone never opts a class into execution.
export function fieldProviders(run:Observations, named:Lookup,
    contracts:readonly {owner:string,name:string,desc:string}[]) {
  const errors = new Set([...run.rows.filter(r=>r.status==="failed").map(r=>r.error),
    ...initializerEvents(run.errors,run.rows).map(e=>e.error)]);
  return contracts.flatMap(({owner,name,desc})=>{
    if (!errors.has("field not found: "+owner+"."+name+":"+desc)) return [];
    const type = named(owner);
    return type?.name===owner && type.fields.some(f=>f.name===name && f.desc===desc && (f.access&9)===9)
      ? [owner] : [];
  });
}

// Exact, straight-line primitive bytecode only. These opcodes all occupy one
// byte, so a branch offset or constant-pool operand cannot masquerade as code.
// This selects original Java for an experiment, never a computed result.
type NumericOwner = {name:string,superName:string|null,interfaces:string[],
  methods:(Member & {code?:{bytes:Uint8Array,handlers:unknown[]}})[]};
export function numericProviders(run:Observations,named:(name:string)=>NumericOwner|undefined,
    replaced:(name:string)=>unknown) {
  const hits = new Set<string>();
  for (const error of [...run.rows.filter(r=>r.status==="failed").map(r=>r.error),
      ...initializerEvents(run.errors,run.rows).map(e=>e.error)]) {
    const match = /^method not found: ([^.\s]+)\.([^:(<>]+)(\([IJFD]*\)[IJFD])$/.exec(error);
    if (!match) continue;
    const [,owner,name,desc]=match;
    const cls=named(owner);
    if (!cls || cls.name!==owner || cls.superName!=="java/lang/Object" || cls.interfaces.length ||
        cls.methods.some(m=>m.name==="<clinit>") || replaced(owner)) continue;
    const m=cls.methods.find(m=>m.name===name && m.desc===desc);
    if (!m?.code || (m.access & 0x0529)!==9 || m.code.handlers.length) continue;
    const body=m.code.bytes;
    if (body.length<2 || body.at(-1)!==0xac+"IJFD".indexOf(desc.slice(-1))) continue;
    const pure=body.subarray(0,-1).every(op=>
      op>=0x02 && op<=0x0f || op>=0x1a && op<=0x29 || op>=0x60 && op<=0x83 || op>=0x85 && op<=0x93);
    if (pure) hits.add(owner);
  }
  return [...hits];
}
