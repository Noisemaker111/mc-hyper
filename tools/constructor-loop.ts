// Command: `bun tools/constructor-loop.ts BASE FULL [CHECK ...]` — Trace lost returns, clean starts and registrations through saved runs.
import assert from "node:assert/strict";
import {basename, join, resolve} from "node:path";
import {parseArgs} from "node:util";
import { exec, main, need, step, verify } from "../lib/run";
import {loadRun, losses, replayArgs, review, sameInputs} from "./lib/constructor-loop";
import {selectGroup} from "./lib/constructor-results";

main("constructor-loop", async (args) => {
  const {values,positionals} = parseArgs({args, allowPositionals:true, options:{
    replay:{type:"string"}, match:{type:"string"}, json:{type:"string"},
  }});
  await need("two complete runs and optional follow-ups", () =>
    (positionals.length >= 2 && (!values.match || values.replay) && (!values.replay || positionals.length === 2)) ||
    "BASE FULL [CHECK ... | --replay DEMAND [--match TEXT]] [--json NEW_FILE]");
  if (values.json) assert(!await Bun.file(values.json).exists(), "Choose a new output file");
  const [base, run, ...checks] = await step("read saved evidence", () =>
    Promise.all(positionals.map(p => loadRun(resolve(p)))));
  assert(!base.focused && !run.focused, "Use unfiltered baselines");
  sameInputs(base, run);
  const lost = losses(base, run);
  const total = run.stats.attemptedConstructors.value;
  console.log("Compared", total, "attempts.", lost.rows.length, "distinct callers flagged.",
    lost.returns, "lost returns,", lost.clean, "lost clean starts,", lost.writers, "callers missing", lost.missing, "registration entries.");
  if (JSON.stringify(base.mode) !== JSON.stringify(run.mode))
    console.log("Baseline execution settings differ. Treat changes as observations, not attribution.");
  const groups = new Map<string, number[]>();
  for (const row of lost.rows) {
    const cause = row.after === "returned" ? row.newInit?.[0] ?? "changed registrations" : row.after;
    if (!groups.has(cause)) groups.set(cause, []);
    groups.get(cause)!.push(row.jar);
  }
  const ranked = [...groups].sort((a,b) => b[1].length - a[1].length);
  for (const [why, ids] of ranked.slice(0,10))
    console.log(ids.length + "/" + lost.rows.length, why.slice(0,115), "jars", [...new Set(ids)].slice(0,12).join(","));
  if (values.replay) {
    const argv = replayArgs(run, lost, resolve(values.replay), values.match);
    const patterns = argv.flatMap((v,i) => v === "--match" ? [argv[i+1]] : []);
    const expected = selectGroup(run.rows, run.errors, patterns);
    console.log("Matching callers including controls", expected.attempts + "/" + total);
    const root = resolve(import.meta.dir,"..");
    const result = await step("replay on verified inputs", () =>
      exec([process.execPath,join(import.meta.dir,"pack-blockers.ts"),...argv],{cwd:root}));
    const dir = result.out.match(/^Evidence (constructors-[\w-]+)\r?$/m)?.[1];
    assert(dir, "Missing replay directory");
    const fresh = await loadRun(join(root,".runs",dir));
    assert.deepEqual(fresh.mode,run.mode,"Execution mode drift");
    assert.deepEqual(fresh.rows.map(r => [r.jar,r.owner]), expected.selected.map(r => [r.jar,r.owner]),
      "Replayed a different cohort");
    checks.push(fresh);
  }
  const reports = checks.map(check => {
    sameInputs(base,check);
    const result = review(base,run,check);
    const modeChanged = JSON.stringify(run.mode) !== JSON.stringify(check.mode);
    const label = basename(check.dir);
    console.log(label, modeChanged ? "(different execution settings)" : "(same execution settings)",
      result.covered + "/" + lost.rows.length, "covered,", result.resolved.length, "no longer show those losses,",
      result.introduced.length, "newly affected. Missing registrations", result.prior.missing, "->", result.now.missing);
    return {label, mode:check.mode, modeChanged, ...result};
  });
  if (values.json) await Bun.write(values.json, JSON.stringify({base:base.dir, current:run.dir, baseMode:base.mode, mode:run.mode, lost, reports},null,2));
  await verify("caller identities and matched inputs checked", () =>
    total > 0 && reports.every(r => r.covered > 0 || lost.rows.length === 0));
});
