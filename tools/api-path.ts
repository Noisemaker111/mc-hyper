// Find the shortest recorded invocation path without assuming virtual dispatch.
import { join } from "node:path";

export function pathBetween(lines: string[], start: string, end: string) {
  const edges = new Map<string, Set<string>>();
  for (const line of lines) {
    const [caller, op, target] = line.split("\t");
    if (!op?.startsWith("INVOKE") || op === "INVOKEDYNAMIC") continue;
    if (!edges.has(caller)) edges.set(caller, new Set());
    edges.get(caller)!.add(target);
  }
  const queue = [start];
  const parent = new Map<string, string>([[start, ""]]);
  for (const caller of queue) {
    if (caller === end) {
      const path = [];
      for (let node = end; node; node = parent.get(node)!) path.push(node);
      return path.reverse();
    }
    for (const target of edges.get(caller) ?? []) {
      if (parent.has(target)) continue;
      parent.set(target, caller);
      queue.push(target);
    }
  }
  throw Error("No recorded invocation path between these signatures");
}

if (import.meta.main) {
  const [dir, side, from, to] = Bun.argv.slice(2);
  if (!to || !["client", "server"].includes(side))
    throw Error("usage: bun tools/api-path.ts RUN SIDE FROM TO");
  const report = await Bun.file(join(dir, "surface.json")).json();
  const base = join(dir, side);
  const table = await Bun.file(join(base, "declarations.tsv")).text();
  const methods = table.split(/\r?\n/).filter(row => row.startsWith("method\t")).map(row => {
    const [, owner, name, desc] = row.split("\t");
    return owner + "." + name + ":" + desc;
  });
  function resolve(query: string) {
    const matches = methods.filter(id => id === query || id.includes("/" + query + ":"));
    if (matches.length !== 1) throw Error(query + " matches " + matches.length + " methods\n" + matches.join("\n"));
    return matches[0];
  }
  const refs = await Bun.file(join(base, "references.tsv")).text();
  const path = pathBetween(refs.split(/\r?\n/), resolve(from), resolve(to));
  console.log(JSON.stringify(path.map(method => ({method, binding: report.bindings[method] ?? null})), null, 2));
}
