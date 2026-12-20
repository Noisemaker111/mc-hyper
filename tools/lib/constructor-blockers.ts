import {partition} from "./constructor-lanes";
import {compare, type Attempt} from "./constructor-results";

type Observations = {rows:Attempt[], errors:string};
type Member = {name:string, desc:string, access:number};
type Lookup = (name:string) => {name:string, fields:Member[], methods:Member[]} | undefined;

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
