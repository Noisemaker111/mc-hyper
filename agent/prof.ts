// Drill into a bench profile (profile.deobf.collapsed): main-thread ms/tick under a frame, split by the frames it calls or by self frames.
//   bun agent/prof.ts FILE --ticks N [--under REGEX] [--by child|self|leaf2] [--top 25] [--thread "Server thread"]
// --under picks the outermost frame matching REGEX in each stack; child = the next frame below it, self = the stack's last frame.
import { parseArgs } from "node:util";
import { readFileSync } from "node:fs";

const { values: a, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    ticks: { type: "string" },
    under: { type: "string", default: "." },
    by: { type: "string", default: "child" },
    top: { type: "string", default: "25" },
    thread: { type: "string", default: "Server thread" },
    interval: { type: "string", default: "1" },
  },
});
const file = positionals[0];
if (!file || !a.ticks) throw new Error("usage: bun agent/prof.ts FILE --ticks N [--under REGEX] [--by child|self|leaf2]");
const re = new RegExp(a.under!);
const ticks = Number(a.ticks), ms = Number(a.interval);
const buckets = new Map<string, number>();
let total = 0, thread = 0;
for (const line of readFileSync(file, "utf8").split("\n")) {
  if (!line) continue;
  const sp = line.lastIndexOf(" ");
  const n = Number(line.slice(sp + 1));
  const frames = line.slice(0, sp).split(";");
  if (!frames[0].includes(a.thread!)) continue;
  thread += n;
  const i = frames.findIndex((f, k) => k > 0 && re.test(f));
  if (i < 0) continue;
  total += n;
  const key = a.by === "self" ? frames[frames.length - 1] : a.by === "leaf2" ? frames.slice(-2).join(" <- ") : (frames[i + 1] ?? "(self)");
  buckets.set(key, (buckets.get(key) ?? 0) + n);
}
const per = (n: number) => ((n * ms) / ticks).toFixed(1);
console.log(`${a.thread}: ${per(thread)} ms/tick; under /${a.under}/: ${per(total)} ms/tick`);
for (const [k, n] of [...buckets].sort((x, y) => y[1] - x[1]).slice(0, Number(a.top))) console.log(`${per(n).padStart(8)}  ${k}`);
