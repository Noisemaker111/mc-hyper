// Runs a list of bench/oracle commands one after another (each waits for a calm box by itself), logging to one file,
// and keeps going past a failed step. Usage: bun tools/queue.ts <plan.txt>   (one argument list per line, # comments)
// Steps run from this checkout, so a step never starts while tools/ or native/ has uncommitted edits: it waits for the
// commit (watching git's index) and logs the commit each step ran on. 2026-12-10: a queue started mid-edit burned 11
// steps in two seconds on a half-applied change.
import { appendFileSync, watch } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { $ } from "bun";

// bun tools/queue.ts <plan.txt> [--from N]   (N = 1-based step to resume at after the queue was stopped)
const [planFile, , fromArg] = process.argv.slice(2);
const from = process.argv.includes("--from") ? Number(fromArg) : 1;
const log = planFile.replace(/\.txt$/, ".log");
const ROOT = resolve(dirname(Bun.main), "..");
const gitDir = (await $`git -C ${ROOT} rev-parse --absolute-git-dir`.text()).trim();
const dirty = async () => (await $`git -C ${ROOT} status --porcelain -- crates tools native`.text()).trim();

async function waitForCleanTree() {
  for (let i = 0; ; i++) {
    const d = await dirty();
    if (!d) return;
    if (i === 0) appendFileSync(log, `waiting for uncommitted edits to be committed:\n${d}\n`);
    await new Promise<void>((res) => {
      const w = watch(gitDir, () => { w.close(); clearTimeout(t); res(); });
      const t = setTimeout(() => { w.close(); res(); }, 30_000); // recheck: an edit can be reverted without touching the index; watch-run: ok
    });
  }
}

// Stopping the queue stops the running step the way Ctrl-C would: forward the signal and wait for its own cleanup
// (it stops its server and bot scopes), then exit. Run it as a unit with KillMode=mixed so only this process gets the
// signal: systemd-run --user --unit=mchyper-track3-queue -p KillMode=mixed -p TimeoutStopSec=300 bun tools/queue.ts plan.txt
let current: ReturnType<typeof Bun.spawn> | null = null;
for (const sig of ["SIGTERM", "SIGINT", "SIGHUP"] as const)
  process.on(sig, async () => {
    appendFileSync(log, `\n=== ${sig}: stopping the current step and its servers\n`);
    if (current) { current.kill(sig); await current.exited; }
    appendFileSync(log, `=== QUEUE STOPPED ${new Date().toISOString()}\n`);
    process.exit(143);
  });

const lines = (await Bun.file(planFile).text()).split("\n").map((l) => l.trim()).filter((l) => l && !l.startsWith("#"));
for (const [i, line] of lines.entries()) {
  if (i + 1 < from) continue;
  await waitForCleanTree();
  const head = (await $`git -C ${ROOT} rev-parse --short HEAD`.text()).trim();
  const argv = line.split(/\s+/);
  appendFileSync(log, `\n=== [${i + 1}/${lines.length}] ${new Date().toISOString()} @${head} bun ${line}\n`);
  const p = (current = Bun.spawn(["bun", ...argv], { cwd: ROOT, stdout: "pipe", stderr: "pipe" }));
  const pump = async (s: ReadableStream<Uint8Array>) => { for await (const c of s) appendFileSync(log, c); };
  await Promise.all([pump(p.stdout), pump(p.stderr), p.exited]);
  appendFileSync(log, `=== exit ${p.exitCode}\n`);
}
appendFileSync(log, `\n=== QUEUE DONE ${new Date().toISOString()}\n`);
