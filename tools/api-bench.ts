// Compare the original one-query workflow and a batch on independent, verified stock paths.
import assert from "node:assert/strict";
import { appendFileSync, existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { queryBatch, queryPath, type Request } from "./api-path.ts";

const [dir, side, stage] = Bun.argv.slice(2);
assert(dir && ["server", "client"].includes(side), "bun tools/api-bench.ts RUN SIDE");
const file = (name: string) => Bun.file(join(dir, side, name));
const handlers = await file("handlers.json").json();
const methods = new Set((await file("declarations.tsv").text()).split(/\r?\n/).flatMap(row => {
  const [kind, owner, name, desc] = row.split("\t");
  return kind === "method" ? [owner + "." + name + ":" + desc] : [];
}));
const requests: Request[] = [];
for (const [from, calls] of Object.entries(handlers) as [string, string[]][]) {
  const to = calls.map(line => line.split("\t")).find(([op, target]) =>
    op.startsWith("INVOKE") && op !== "INVOKEDYNAMIC" && target !== from && methods.has(target))?.[1];
  if (to) requests.push({from, to, action: "Check handler dependency"});
}
const sample = requests.slice(0, 24);
assert.equal(sample.length, 24, "Insufficient distinct packet handlers");
if (stage) {
  const start = performance.now(), cpu = process.cpuUsage();
  const results = [];
  if (stage === "batch") results.push(...await queryBatch(dir, side, sample));
  else for (const r of sample) results.push(await queryPath(dir, side, r.from, r.to, r.action));
  const ms = performance.now() - start, usage = process.cpuUsage(cpu);
  const output = JSON.stringify(results);
  const input = file("references.tsv").size + file("declarations.tsv").size;
  console.log(JSON.stringify({stage, side, ms, items: sample.length,
    bytes_in: input * (stage === "batch" ? 1 : sample.length), bytes_out: Buffer.byteLength(output),
    cpu_s:(usage.system + usage.user) / 1e6, peak_mb:process.resourceUsage().maxRSS / 1024,
    sha256: new Bun.CryptoHasher("sha256").update(output).digest("hex")}));
} else {
  const run = new Date().toISOString();
  const log = join(dir, "api-bench.jsonl");
  const previous = existsSync(log) ? readFileSync(log, "utf8").trim().split("\n").map(line => JSON.parse(line)) : [];
  const rows = ["single", "batch"].map(stage => {
    const result = Bun.spawnSync([process.execPath, import.meta.path, dir, side, stage], {stderr:"inherit"});
    assert(result.success, "Benchmark worker failed");
    const row = JSON.parse(result.stdout.toString());
    const last = previous.findLast(x => x.side === side && x.stage === stage && x.sha256 === row.sha256);
    return {...row, run, delta_ms: last ? row.ms - last.ms : null};
  });
  assert.equal(rows[0].sha256, rows[1].sha256, "Path or plan mismatch");
  appendFileSync(log, rows.map(row => JSON.stringify(row) + "\n").join(""));
  console.log(rows, "factor", rows[0].ms / rows[1].ms);
}
