// A job's steps asked for their preflight before any of them runs (tools/job.ts). Each step is its own tool process in
// MCHYPER_PREFLIGHT_ONLY mode (tools/lib/run.ts main()): exit 0 when it could run, exit 2 with an @@mchyper-preflight
// verdict line when not. The decision and the report come from the same pass: the first Colab run (2026-12-14) decided
// "cannot run" on one pass and re-ran the steps to show why, and the re-run passed, so it printed no cause at all.
import { ROOT } from "./machine.ts";

export interface StepPreflight {
  argv: string[];
  ok: boolean;
  code: number | null;
  signal: string | null;
  verdict: { missing: string[]; other: number } | null; // null: the step ended without reaching its preflight verdict
  output: string; // everything it printed (stderr then stdout), without the verdict line
}

export function preflightSteps(steps: string[][], env: Record<string, string | undefined> = process.env, cwd = ROOT): StepPreflight[] {
  const uniq = [...new Map(steps.filter((a) => a[0].endsWith(".ts")).map((a) => [JSON.stringify(a), a])).values()]; // an interleaved recipe repeats steps
  return uniq.map((argv) => {
    const r = Bun.spawnSync([process.execPath, ...argv], { cwd, stdout: "pipe", stderr: "pipe", env: { ...env, MCHYPER_PREFLIGHT_ONLY: "1" } });
    const out = r.stdout.toString(), err = r.stderr.toString();
    const m = out.match(/^@@mchyper-preflight (.*)$/m);
    let verdict: StepPreflight["verdict"] = null;
    try { if (m) verdict = JSON.parse(m[1]); } catch {}
    const output = (err + out.replace(/^@@mchyper-preflight .*\n?/m, "")).trimEnd();
    return { argv, ok: r.exitCode === 0, code: r.exitCode, signal: r.signalCode ?? null, verdict, output };
  });
}

/** Programs any failing step reported missing (what a disposable machine can install). */
export const missingOf = (rs: StepPreflight[]) => [...new Set(rs.filter((r) => !r.ok).flatMap((r) => r.verdict?.missing ?? []))];

/** Every failing step, with what it said; a step that ended without a verdict is named with its exit and output. */
export function preflightReport(rs: StepPreflight[]): string {
  const lines: string[] = [];
  for (const r of rs.filter((x) => !x.ok)) {
    const how = r.signal ? `killed by ${r.signal}` : `exit ${r.code}`;
    lines.push(`step bun ${r.argv.join(" ")}: ${r.verdict ? `preflight failed (${how})` : `ended before its preflight verdict (${how})`}`);
    const out = r.output.split("\n").filter(Boolean);
    const shown = r.verdict ? out : out.slice(-30);
    lines.push(...(shown.length ? shown.map((l) => `  ${l}`) : ["  (it printed nothing)"]));
  }
  return lines.join("\n");
}

/**
 * The job's preflight phase: ask every step; if programs are missing, `install` them (tools/lib/machine.ts
 * installMissing on a disposable machine) and ask once more. `report` always describes the pass that decided.
 */
export function preflightJob(steps: string[][], install: (bins: string[]) => string[], env: Record<string, string | undefined> = process.env, cwd = ROOT) {
  let pre = preflightSteps(steps, env, cwd);
  const missing = missingOf(pre);
  if (missing.length && install(missing).length < missing.length) pre = preflightSteps(steps, { ...env, PATH: process.env.PATH }, cwd);
  return { ok: pre.every((r) => r.ok), pre, report: preflightReport(pre) };
}
