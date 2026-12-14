// Runs a committed recipe (tools/jobs.ts) end to end on whatever machine it lands on:
//   tools/job.sh <recipe>              e.g. compute --need quiet,cpu:16g -- tools/job.sh chunk-ab (a bare VM: no Bun yet)
//   bun tools/job.ts <recipe>          where the pinned Bun is installed
//   bun tools/job.ts --list
// On a bare machine start it as tools/job.sh <recipe> (installs the pinned Bun). Every step's preflight runs first; on a
// disposable machine (container, compute VM, CI) what they lack is installed (tools/lib/machine.ts installMissing), anywhere
// else the job stops in seconds with every problem and its fix. Then every step runs as its own tool invocation
// with MCHYPER_JOB set, so every row it writes carries the job id (rows compare only within one job). Each tool does
// its own preflight in seconds before downloading anything. The job stops at the first failed step, writes one line to
// results/jobs-<date>.jsonl (recipe, steps, codes, seconds, machine) and exits with that step's code. Ctrl-C stops the
// running step the way the tool's own Ctrl-C does (its servers stop cleanly) and starts no further step.
import { mkdirSync, appendFileSync, writeSync } from "node:fs";
import { join } from "node:path";
import { RECIPES } from "./jobs.ts";
import { BUN_VERSION } from "./lib/manifest.ts";
import { ROOT, RESULTS, machine, describeMachine, installMissing } from "./lib/machine.ts";
import { gitHead } from "./lib/run.ts";
import { preflightJob } from "./lib/steps.ts";

const args = process.argv.slice(2);
// Strict: an unknown flag (a guessed --dry-run once started a full ATM10 run on the PC) stops here instead of being ignored
const unknown = args.filter((x) => x.startsWith("-") && x !== "--list" && x !== "--check");
if (unknown.length) { console.error(`[job] unknown option ${unknown.join(" ")}; options: --list, --check (every step's preflight, then exit)`); process.exit(2); }
const checkOnly = args.includes("--check");
const name = args.find((x) => !x.startsWith("-"));
if (args.includes("--list") || !name) {
  for (const [k, r] of Object.entries(RECIPES)) console.log(`${k.padEnd(18)} ${r.quiet ? "[quiet] " : ""}${r.about}`);
  process.exit(name || args.includes("--list") ? 0 : 2);
}
const recipe = RECIPES[name];
if (!recipe) { console.error(`no recipe ${name}; recipes: ${Object.keys(RECIPES).join(", ")}`); process.exit(2); }

// Another Bun started this: tools/job.sh is the one place the pinned Bun gets installed (and checksum-checked)
if (Bun.version !== BUN_VERSION) {
  console.error(`[job] bun ${Bun.version} started this, tools/manifest.toml pins ${BUN_VERSION}: handing over to tools/job.sh`);
  const p = Bun.spawn(["bash", join(ROOT, "tools", "job.sh"), ...args], { stdio: ["inherit", "inherit", "inherit"] });
  for (const sig of ["SIGINT", "SIGTERM", "SIGHUP"] as const) process.on(sig, () => p.kill(sig));
  process.exit(await p.exited);
}

const m = machine();
const stamp = new Date().toISOString().replace(/[-:]/g, "").replace(/\..*/, "").replace("T", "-");
const job = process.env.MCHYPER_JOB ?? `${name}-${stamp}-${m.id}`;
console.error(`[job] ${name}: ${recipe.about}`);
console.error(`[job] ${job} on ${describeMachine(m)}`);
if (recipe.quiet && !m.place && !process.env.MCHYPER_JOB_HERE)
  console.error(`[job] note: ${name} is a timed recipe; numbers count only from a machine to itself (compute --need quiet,cpu:16g -- tools/job.sh ${name})`);

function writeJobRow(status: string, code: number, seconds: number, steps: { argv: string[]; code: number; seconds: number }[], extra: Record<string, unknown> = {}) {
  const line = { at: new Date().toISOString(), job, recipe: name, status, code, seconds, steps, ...extra, git: gitHead(), machine: { id: m.id, cpu: m.cpu, cores: m.cores, memGb: m.memGb, kernel: m.kernel, systemd: m.systemd, container: m.container, place: m.place } };
  mkdirSync(RESULTS, { recursive: true });
  appendFileSync(join(RESULTS, `jobs-${new Date().toISOString().slice(0, 10)}.jsonl`), JSON.stringify(line) + "\n");
  return line;
}

// Every step's own preflight before step 1 (a missing program for step 5 fails the job now, not after steps 1-4 ran).
// What they lack is installed on a disposable machine, then they are asked once more; the report always comes from
// the pass that decided (tools/lib/steps.ts).
const tPre = Date.now();
const pf = preflightJob(recipe.steps, (bins) => installMissing(bins, (msg) => console.error(`[job] ${msg}`)));
if (!pf.ok) {
  const text = `[job] ${name} cannot run here:\n${pf.report}\n`;
  // synchronous, both streams: compute and CI may show only one, and nothing may be lost to the exit right after
  for (const fd of [2, 1]) { try { writeSync(fd, text); } catch {} }
  writeJobRow("preflight", 2, +((Date.now() - tPre) / 1000).toFixed(1), [], { causes: pf.report.split("\n") });
  process.exit(2);
}
if (checkOnly) { console.error(`[job] ${name}: every step's preflight passed here in ${((Date.now() - tPre) / 1000).toFixed(1)} s (--check: nothing run)`); process.exit(0); }

let current: ReturnType<typeof Bun.spawn> | null = null;
let stopping = "";
for (const sig of ["SIGINT", "SIGTERM", "SIGHUP"] as const)
  process.on(sig, () => { if (stopping) { current?.kill("SIGKILL"); return; } stopping = sig; console.error(`[job] ${sig}: stopping the running step, no further steps`); current?.kill(sig); });

const t0 = Date.now();
const steps: { argv: string[]; code: number; seconds: number }[] = [];
let code = 0;
for (const [i, argv] of recipe.steps.entries()) {
  if (stopping) { code = 130; break; }
  console.error(`\n[job] step ${i + 1}/${recipe.steps.length}: bun ${argv.join(" ")}`);
  const s0 = Date.now();
  // its own process group: a terminal Ctrl-C reaches only this runner, which forwards it once (a second copy straight
  // from the terminal would make the tool kill its servers at once instead of stopping them cleanly)
  current = Bun.spawn([process.execPath, ...argv], { cwd: ROOT, stdio: ["ignore", "inherit", "inherit"], env: { ...process.env, MCHYPER_JOB: job }, detached: true } as any);
  const c = await current.exited;
  current = null;
  steps.push({ argv, code: c, seconds: +((Date.now() - s0) / 1000).toFixed(1) });
  if (c !== 0) { code = c; console.error(`[job] step ${i + 1} exited ${c}; stopping (each tool's log is under .runs/logs/)`); break; }
}
const status = code === 0 ? "ok" : stopping ? "interrupted" : "failed";
const line = writeJobRow(status, code, +((Date.now() - t0) / 1000).toFixed(1), steps);
console.error(`\n[job] ${name} ${status} in ${line.seconds} s: ${steps.map((s, i) => `step ${i + 1} exit ${s.code} (${s.seconds} s)`).join(", ")}`);
process.exit(code);
