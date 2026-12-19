// Find the shortest recorded invocation path without assuming virtual dispatch.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { homedir } from "node:os";
import { join, resolve as absolute } from "node:path";

export function pathBetween(lines: string[], start: string, end: string) {
  return shortest(buildEdges(lines), start, end);
}

function buildEdges(lines: string[]) {
  const edges = new Map<string, Set<string>>();
  for (const line of lines) {
    const [caller, op, target] = line.split("\t");
    if (!op?.startsWith("INVOKE") || op === "INVOKEDYNAMIC") continue;
    if (!edges.has(caller)) edges.set(caller, new Set());
    edges.get(caller)!.add(target);
  }
  return edges;
}

function shortest(edges: Map<string, Set<string>>, start: string, end: string) {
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

export async function queryPath(dir: string, side: string, from: string, to: string, action?: string) {
  return (await queryBatch(dir, side, [{from, to, action}]))[0];
}

export interface Request { from: string; to: string; action?: string }

// One immutable snapshot per batch. Never reuse a verified receipt across calls.
export async function queryBatch(dir: string, side: string, requests: Request[]) {
  assert(Array.isArray(requests) && requests.length, "Expected nonempty request array");
  assert(["client", "server"].includes(side), "Expected client or server");
  dir = absolute(dir);
  const report = await Bun.file(join(dir, "surface.json")).json();
  const base = join(dir, side);
  const table = await Bun.file(join(base, "declarations.tsv")).text();
  const declarations = new Map<string, string[]>();
  for (const row of table.split(/\r?\n/)) {
    if (!row.startsWith("method\t")) continue;
    const [, owner, name, desc, , rawOwner, rawName, rawDesc] = row.split("\t");
    declarations.set(owner + "." + name + ":" + desc, [rawOwner, rawName, rawDesc]);
  }
  const methods = [...declarations.keys()];
  function resolve(query: string) {
    if (declarations.has(query)) return query;
    const matches = methods.filter(id => id === query || id.includes("/" + query + ":"));
    if (matches.length !== 1) throw Error(query + " matches " + matches.length + " methods\n" + matches.join("\n"));
    return matches[0];
  }
  const refs = await Bun.file(join(base, "references.tsv")).text();
  const edges = buildEdges(refs.split(/\r?\n/));
  const jar = side === "client" ? join(homedir(), ".mmt/game/1.21.1/client.jar")
    : join(dir, "META-INF/versions/1.21.1/server-1.21.1.jar");
  if (requests.some(r => r.action !== undefined)) {
    // A failed API run also has a surface. Never propose work against a partial replay.
    const verified = await Bun.file(join(dir, "verified.json")).json();
    assert.equal(verified.control, "wrong output rejected", "Missing failing control");
    for (const key of ["pins", "inventory", "bindings", "scope"])
      assert.deepEqual(verified[key], report[key], "Stale replay: " + key);
    for (const [key, data] of [["declarations", table], ["references", refs]]) {
      assert.equal(createHash("sha256").update(data).digest("hex"), report.inventory[side][key],
        "Changed stock evidence: " + key);
    }

    const expected = side === "client" ? report.pins["client.jar"]
      : (await Bun.file(join(dir, "META-INF/versions.list")).text()).split("\t")[0];
    assert.equal(createHash(side === "client" ? "sha1" : "sha256")
      .update(await Bun.file(jar).bytes()).digest("hex"), expected, "Changed stock jar");
  }
  return requests.map(({from, to, action}) => {
    const path = shortest(edges, resolve(from), resolve(to));
    const route = path.map(method => ({method, binding: report.bindings[method] ?? null}));
    if (action === undefined) return route;
    assert(action.trim() && !/[\r\n]/.test(action), "Supply one player action");
    const tasks = [];
    const unresolved = [];
    for (const {method, binding} of route) {
      if (binding !== null) continue;
      const [owner, name, desc] = declarations.get(method) ?? [];
      if (!owner || !name || !desc) {
        unresolved.push(method);
        continue;
      }
      const command = ["javap", "-p", "-c", "-s", "-classpath", jar, owner.replaceAll("/", ".")];
      tasks.push({
        role: "research",
        title: side + " " + method.split(":")[0].split("/").pop(),
        task: [
          ...(process.platform === "win32" && /^[a-z]:[\\/]/i.test(dir)
            ? ["Needs this PC: Inspect the pinned stock jar and verified run at the local Windows paths below. They are outside version control."]
            : []),
          "Goal: For " + action + ", isolate one observable stock rule without a direct comparison.",
          "Inputs: " + join(dir, "verified.json") + ". Inspect " + name + ":" + desc +
            " with argv " + JSON.stringify(command) + ". The static path does not prove runtime dispatch.",
          "Ownership: Read-only, " + side + " " + method + " only. No edits, builds or desktop runs.",
          "Proof: Cite the stock bytecode offset and Rust counterpart or missing behavior. Give one fixture with expected state change and a negative control. Distinguish prediction from observed execution.",
          "Stop: Return that single case or blocker in at most 150 words with offsets, control and uncertainty. Do not follow callees, change shared bindings or debug unrelated gaps.",
        ].join("\n"),
      });
    }
    return {route, tasks, unresolved};
  });
}

if (import.meta.main) {
  const [dir, side, from, to, flag, action, ...extra] = Bun.argv.slice(2);
  if (from === "--batch" && to && !flag) {
    console.log(JSON.stringify(await queryBatch(dir, side, await Bun.file(to).json()), null, 2));
  } else if (!to || extra.length || (flag !== undefined && (flag !== "--plan" || !action)))
    throw Error("usage: bun tools/api-path.ts RUN SIDE (FROM TO [--plan 'player action'] | --batch requests.json)");
  else console.log(JSON.stringify(await queryPath(dir, side, from, to, action), null, 2));
}
