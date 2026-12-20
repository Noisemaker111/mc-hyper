// Command: `bun tools/constructor-loop.ts RUN [--require-clean] | BASE FULL [CHECK ...]` — Inspect or compare saved startup evidence.
// compute: coordinator — read saved runs locally and let pack-blockers place replays.
import assert from "node:assert/strict";
import {basename, join, resolve} from "node:path";
import {parseArgs} from "node:util";
import { exec, finding, main, need, step, verify } from "../lib/run";
import {loadRun, losses, replayArgs, review, sameInputs} from "./lib/constructor-loop";
import {formatProgress, selectGroup, startupSummary} from "./lib/constructor-results";

await main("constructor-loop", async (args) => {
  const {values,positionals} = parseArgs({args, allowPositionals:true, options:{
    replay:{type:"string"}, match:{type:"string"}, json:{type:"string"}, "require-clean":{type:"boolean"},
    "require-no-loss":{type:"boolean"},
  }});
  if (positionals.length === 1 || values["require-clean"]) {
    assert(positionals.length === 1 && !values.match && !values.replay && !values.json && !values["require-no-loss"],
      "Use RUN [--require-clean] for a saved report or BASE FULL for a comparison");
    const run = await step("read saved startup evidence", () => loadRun(resolve(positionals[0])));
    const summary = startupSummary(run.stats, run.suppressed, run.focused ? undefined : run.dir);
    console.log(run.focused ? "Selected subset only" : "Isolated constructor results");
    console.log(formatProgress(run.stats));
    for (const group of run.families.slice(0,5))
      console.log(group.jars.length + "/" + run.stats.jarsWithFailure.value, "failing jars", group.name);
    console.log(summary.text);
    if (!summary.clean) finding(summary.text.split("\n")[0]);
    await verify("saved attempts and progress checked", () => run.stats.attemptedConstructors.value > 0);
    if (values["require-clean"]) {
      await verify("all attempted constructors in an unfiltered run returned cleanly", () =>
        run.focused ? "A subset cannot establish clean startup across the attempted population" :
        summary.clean || summary.text.split("\n")[0]);
    }
    return;
  }
  await need("two complete runs and optional follow-ups", () =>
    (positionals.length >= 2 && (!values.match || values.replay) && (!values.replay || positionals.length === 2)) ||
    "BASE FULL [CHECK ... | --replay DEMAND [--match TEXT]] [--json NEW_FILE]");
  if (values.json) assert(!await Bun.file(values.json).exists(), "Choose a new output file");
  const [base, run, ...checks] = await step("read saved evidence", () =>
    Promise.all(positionals.map(p => loadRun(resolve(p)))));
  assert(!base.focused && !run.focused, "Use unfiltered baselines");
  sameInputs(base, run);
  const lost = losses(base, run);
  if (lost.rows.length) finding(lost.rows.length + " callers lost returns, clean starts or registrations against the baseline");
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
  if (values["require-no-loss"]) {
    await verify("full comparison has no lost returns, clean starts or registrations", () =>
      !lost.rows.length && reports.every(r => !r.now.rows.length));
  }
  await verify("caller identities and matched inputs checked", () =>
    total > 0 && reports.every(r => r.covered > 0 || lost.rows.length === 0));
}, {scopeByArgs:true});
