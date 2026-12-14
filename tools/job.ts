// Runs a committed recipe (tools/jobs.ts) end to end on whatever machine it lands on:
//   bun tools/job.ts <recipe>          e.g. compute --need quiet,cpu:16g -- bun tools/job.ts chunk-ab
//   bun tools/job.ts --list
// The machine layer first: if this Bun is not the pinned one (a fresh VM's `curl bun.sh/install` gets the latest), the
// pinned Bun is fetched into ~/.bun-pinned and the job re-runs under it. Then every step runs as its own tool invocation
// with MCHYPER_JOB set, so every row it writes carries the job id (rows compare only within one job). Each tool does
// its own preflight in seconds before downloading anything. The job stops at the first failed step, writes one line to
// results/jobs-<date>.jsonl (recipe, steps, codes, seconds, machine) and exits with that step's code. Ctrl-C stops the
// running step the way the tool's own Ctrl-C does (its servers stop cleanly) and starts no further step.
import { existsSync, mkdirSync, chmodSync, renameSync, rmSync, appendFileSync } from "node:fs";
import { join } from "node:path";
import { RECIPES } from "./jobs.ts";
import { BUN_VERSION } from "./lib/manifest.ts";
import { ROOT, RESULTS, machine, describeMachine } from "./lib/machine.ts";
import { gitHead } from "./lib/run.ts";

const args = process.argv.slice(2);
const name = args.find((x) => !x.startsWith("-"));
if (args.includes("--list") || !name) {
  for (const [k, r] of Object.entries(RECIPES)) console.log(`${k.padEnd(18)} ${r.quiet ? "[quiet] " : ""}${r.about}`);
  process.exit(name || args.includes("--list") ? 0 : 2);
}
const recipe = RECIPES[name];
if (!recipe) { console.error(`no recipe ${name}; recipes: ${Object.keys(RECIPES).join(", ")}`); process.exit(2); }

/** Re-runs this job under the pinned Bun when another one started it (downloaded once; the official release zip). */
async function pinnedBun(): Promise<never | void> {
  if (Bun.version === BUN_VERSION) return;
  const dir = join(process.env.HOME ?? "/tmp", ".bun-pinned", BUN_VERSION);
  const bin = join(dir, "bun");
  if (!existsSync(bin)) {
    console.error(`[job] bun ${Bun.version} started this; fetching the pinned bun ${BUN_VERSION}`);
    const part = `${dir}.part-${process.pid}`;
    mkdirSync(part, { recursive: true });
    const zip = join(part, "bun.zip");
    const url = `https://github.com/oven-sh/bun/releases/download/bun-v${BUN_VERSION}/bun-linux-x64.zip`;
    for (const argv of [["curl", "-fsSL", "--retry", "3", "-o", zip, url], ["unzip", "-q", "-o", zip, "-d", part]]) {
      const r = Bun.spawnSync(argv, { stdout: "inherit", stderr: "inherit" });
      if (r.exitCode !== 0) { console.error(`[job] ${argv.join(" ")} failed (exit ${r.exitCode}); install it yourself: curl -fsSL https://bun.sh/install | bash -s bun-v${BUN_VERSION}`); process.exit(2); }
    }
    mkdirSync(dir, { recursive: true });
    renameSync(join(part, "bun-linux-x64", "bun"), bin);
    chmodSync(bin, 0o755);
    rmSync(part, { recursive: true, force: true });
  }
  const p = Bun.spawn([bin, ...process.argv.slice(1)], { stdio: ["inherit", "inherit", "inherit"] });
  for (const sig of ["SIGINT", "SIGTERM", "SIGHUP"] as const) process.on(sig, () => p.kill(sig));
  process.exit(await p.exited);
}
await pinnedBun();

const m = machine();
const stamp = new Date().toISOString().replace(/[-:]/g, "").replace(/\..*/, "").replace("T", "-");
const job = process.env.MCHYPER_JOB ?? `${name}-${stamp}-${m.id}`;
console.error(`[job] ${name}: ${recipe.about}`);
console.error(`[job] ${job} on ${describeMachine(m)}`);
if (recipe.quiet && !m.place && !process.env.MCHYPER_JOB_HERE)
  console.error(`[job] note: ${name} is a timed recipe; numbers count only from a machine to itself (compute --need quiet,cpu:16g -- bun tools/job.ts ${name})`);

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
const line = { at: new Date().toISOString(), job, recipe: name, status, code, seconds: +((Date.now() - t0) / 1000).toFixed(1), steps, git: gitHead(), machine: { id: m.id, cpu: m.cpu, cores: m.cores, memGb: m.memGb, kernel: m.kernel, systemd: m.systemd, container: m.container, place: m.place } };
mkdirSync(RESULTS, { recursive: true });
appendFileSync(join(RESULTS, `jobs-${new Date().toISOString().slice(0, 10)}.jsonl`), JSON.stringify(line) + "\n");
console.error(`\n[job] ${name} ${status} in ${line.seconds} s: ${steps.map((s, i) => `step ${i + 1} exit ${s.code} (${s.seconds} s)`).join(", ")}`);
process.exit(code);
