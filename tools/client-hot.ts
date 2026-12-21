// Hot methods of one camera-path segment on the render thread, from a run's kept JFR: where the frame goes inside a stage, method by method.
//
//   bun tools/client-hot.ts <run dir under .runs/client/<run>/<config>> <segment> [--match REGEX] [--top 30]
//   e.g. bun tools/client-hot.ts .runs/client/2026-12-10-3070-heavy-26.3/vanilla-gl-rd16-r1 hold-mobs3000 --match "EntityRenderDispatcher|extract"
//
// Prints, over render-thread samples inside the segment's window (excluding the frame-cap wait), the top self frames and the top
// inclusive frames; --match keeps only stacks that contain a frame matching REGEX (a stage), so its children show up.
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { IS_WIN } from "./client-fetch.ts";
import { parse, segWindows } from "./client-stats.ts";

const args = process.argv.slice(2);
const opt = (k: string, d: string) => (args.includes(`--${k}`) ? args[args.indexOf(`--${k}`) + 1] : d);
const [dir, seg] = args.filter((a, i) => !a.startsWith("--") && !(i > 0 && args[i - 1].startsWith("--")));
if (!dir || !seg) throw new Error("usage: bun tools/client-hot.ts <run dir> <segment> [--match REGEX] [--top N]");
const match = args.includes("--match") ? new RegExp(opt("match", "")) : null;
const topN = +opt("top", "30");

const launch = JSON.parse(readFileSync(join(dir, "launch.json"), "utf8")) as { java: string };
const jfrExe = join(dirname(launch.java), IS_WIN ? "jfr.exe" : "jfr");
const jfrFile = join(dir, "path.jfr");
if (!existsSync(jfrFile)) throw new Error(`${jfrFile} missing (run with --jfr)`);
const w = segWindows(parse(readFileSync(join(dir, "probe.jsonl"), "utf8"))).find((x) => x.name === seg);
if (!w || w.fromWall === undefined || w.toWall === undefined) throw new Error(`segment ${seg} has no wall window in ${dir}/probe.jsonl`);

const r = Bun.spawnSync([jfrExe, "print", "--events", "jdk.ExecutionSample,jdk.NativeMethodSample", "--stack-depth", "96", jfrFile], { stdout: "pipe", stderr: "pipe", maxBuffer: 2 ** 31 });
if (r.exitCode !== 0) throw new Error(r.stderr.toString());
const self = new Map<string, number>(), incl = new Map<string, number>();
let n = 0, all = 0, thread = "", at = 0, frames: string[] = [], inStack = false;
const startMs = (t: string) => {
  const m = /= (\d\d:\d\d:\d\d(?:\.\d+)?) \((\d{4}-\d\d-\d\d)\)/.exec(t);
  return m ? new Date(`${m[2]}T${m[1]}`).getTime() : 0;
};
const flush = () => {
  if (thread !== "Render thread" || at < w.fromWall! || at >= w.toWall!) return;
  if (frames.some((f) => /FramerateLimiter|limitDisplayFPS/.test(f))) return;
  all++;
  if (match && !frames.some((f) => match.test(f))) return;
  n++;
  if (frames[0]) self.set(frames[0], (self.get(frames[0]) ?? 0) + 1);
  for (const f of new Set(frames)) incl.set(f, (incl.get(f) ?? 0) + 1);
};
for (const line of r.stdout.toString().split("\n")) {
  const t = line.trim();
  if (t === "jdk.ExecutionSample {" || t === "jdk.NativeMethodSample {") {
    flush();
    thread = "";
    frames = [];
    inStack = false;
    at = 0;
  } else if (t.startsWith("startTime = ")) at = startMs(t);
  else if (t.startsWith("sampledThread = ")) thread = /"([^"]*)"/.exec(t)?.[1] ?? "";
  else if (t.startsWith("stackTrace = [")) inStack = true;
  else if (inStack) {
    if (t === "]") inStack = false;
    else if (t !== "...") frames.push(t.replace(/\(.*$/, "").replace(/\s+line:.*$/, ""));
  }
}
flush();
const pct = (v: number) => ((100 * v) / all).toFixed(1).padStart(5);
console.log(`${dir} ${seg}: ${all} busy render-thread samples${match ? `, ${n} (${pct(n)}%) match ${match}` : ""}; % of all busy samples`);
console.log("\nself:");
for (const [k, v] of [...self].sort((a, b) => b[1] - a[1]).slice(0, topN)) console.log(`${pct(v)}  ${k}`);
console.log("\ninclusive:");
for (const [k, v] of [...incl].sort((a, b) => b[1] - a[1]).filter(([k]) => !/^java\.|^jdk\./.test(k)).slice(0, topN)) console.log(`${pct(v)}  ${k}`);
