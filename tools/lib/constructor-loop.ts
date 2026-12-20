import assert from "node:assert/strict";
import {join} from "node:path";
import {workerCounts} from "./constructor-lanes";
import {attempts, compare, platformErrors, progress, summarize, type Attempt} from "./constructor-results";

const lines = (s: string) => s.split(/\r?\n/).filter(Boolean);
const hash = (s: string) => new Bun.CryptoHasher("sha256").update(s).digest("hex");
export const key = (r: Attempt) => r.jar + "\t" + r.owner;

export async function loadRun(dir: string) {
  const read = (name: string) => Bun.file(join(dir, name)).text();
  const [report, inputs, libraries, selected, output, errors] = await Promise.all([
    Bun.file(join(dir,"report.json")).json(), read("inputs.tsv"), read("libraries.tsv"),
    read("selected.tsv"), read("attempts.tsv"), read("initializers.tsv"),
  ]);
  assert.equal(hash(inputs), report.inputDigest, "Changed input manifest in " + dir);
  assert.equal(hash(libraries), report.libraryDigest, "Changed library manifest in " + dir);
  const binaryReceipt = Bun.file(join(dir, "probe-binary.sha256"));
  const probeBinary = await binaryReceipt.exists() ? await binaryReceipt.text() : undefined;
  assert.equal(probeBinary, report.probeBinary, "Changed executable fingerprint in " + dir);
  if (probeBinary !== undefined) assert(/^[a-f0-9]{64}$/.test(probeBinary), "Invalid executable fingerprint");
  const declarations = report.declarationDigest ? await read("declarations.tsv") : "";
  if (declarations) assert.equal(declarations.split("\t")[0], report.declarationDigest, "Changed game pin");
  // These files are the controls the Rust worker actually consumes. Checking
  // only report.json can make a changed provider list look like a same-mode run.
  const enabled = Bun.file(join(dir, "executable-enums.sha256"));
  if (report.execution === "enums") {
    assert(declarations && await enabled.exists(), "Missing game execution pin");
    assert.equal(await enabled.text(), report.declarationDigest, "Changed game execution pin");
  } else {
    assert(!await enabled.exists(), "Unexpected game execution pin");
  }
  const support = Bun.file(join(dir, "support-classes.txt"));
  if (report.support?.length) {
    assert(report.execution === "enums" && await support.exists(), "Missing support selection");
    assert.equal(await support.text(), report.support.join("\n"), "Changed support selection");
  } else {
    assert(!await support.exists(), "Unexpected support selection");
  }
  const rows = attempts(output, lines(selected));
  assert(!await Bun.file(join(dir,"nested","selected.tsv")).exists(),
    "Separate nested provider experiments cannot be compared as baseline runs");
  assert.equal(!!report.firstBatchDigest, !!report.firstBatch, "Missing first batch receipt");
  if (report.firstBatchDigest) {
    assert.equal(hash(await read("first-batch.txt")), report.firstBatchDigest, "Changed first batch");
  } else assert(!await Bun.file(join(dir,"first-batch.txt")).exists(), "Unexpected first batch");
  if (report.workersDigest !== undefined) {
    const assignments = await read("workers.tsv");
    assert.equal(hash(assignments), report.workersDigest, "Changed worker assignments");
    workerCounts(rows, assignments);
  }
  const total = lines(inputs).length;
  const suppressed = platformErrors(errors, rows);
  const result = summarize(rows, total);
  const stats = progress(result, suppressed);
  if (report.attemptsDigest !== undefined || report.initializersDigest !== undefined) {
    assert.equal(hash(output), report.attemptsDigest, "Changed constructor observations in " + dir);
    assert.equal(hash(errors), report.initializersDigest, "Changed initializer observations in " + dir);
  } else if (report.suppressed?.ranked) {
    // Older receipts can only check the saved groupings and counts.
    const legacy = platformErrors(errors, rows, undefined, true);
    assert.deepEqual(legacy.ranked, report.suppressed.ranked, "Changed initializer groups in " + dir);
    assert.deepEqual(legacy.first, report.suppressed.first, "Changed first initializer errors in " + dir);
  }
  assert.deepEqual(stats, report.progress, "Saved observations disagree with report in " + dir);
  const transformation = report.transformation;
  if (transformation) {
    assert.equal(report.execution, "enums");
    assert.equal(await read("enum.tsv"), [transformation.owner, transformation.classDigest].join("\t"));
    assert.equal(await read("enum-values.txt"), transformation.values.join("\n"));
    const bytes = await Bun.file(join(dir, "enum.class")).bytes();
    assert.equal(new Bun.CryptoHasher("sha256").update(bytes).digest("hex"), transformation.classDigest,
      "Changed transformed enum");
  } else {
    assert(!await Bun.file(join(dir, "enum.tsv")).exists(), "Missing transformation receipt");
  }
  const patch: {path:string, digest:string, owners:string[], serverInstall?:string,serverEvidence?:{
    digest:string,path:string,side:string,classes:number,libraryDigest:string,declarationDigest:string,
  }} | undefined = report.patchedGame;
  if (patch) {
    const proof = patch.serverEvidence;
    if (proof || patch.serverInstall) {
      assert(proof && patch.serverInstall && !transformation && proof.side==="server" && proof.classes>0 &&
        proof.libraryDigest===report.libraryDigest && proof.declarationDigest===report.declarationDigest &&
        proof.path===patch.path,"Changed server patch receipt");
    }
    assert(patch.path && patch.digest && patch.digest === (proof?.digest ?? transformation?.patchHash), "Incorrect patched game pin");
    assert(patch.owners.length && patch.owners.every(n => report.support.includes(n)), "Unexpected patched class");
    assert.equal(await read("patched-game.tsv"), [patch.digest,patch.path,...patch.owners].join("\t"), "Changed patched game selection");
  } else assert(!await Bun.file(join(dir,"patched-game.tsv")).exists(), "Missing patched game receipt");
  return {
    dir, rows, errors, inputs, libraries, declarations, stats, suppressed, probeBinary, families:result.families,
    mode: {interpreter: !!report.interpreter, execution: report.execution ?? "declarations", ...(patch && {patch}),
      support: (report.support ?? []) as string[], ...(transformation && {enumDigest: transformation.classDigest as string})},
    focused: !!(report.smoke || report.focus || report.lane || report.initializer || report.groupSummary),
  };
}

type Run = Awaited<ReturnType<typeof loadRun>>;
type Observed = Pick<Run, "rows" | "errors">;

export function sameInputs(a: Run, b: Run) {
  for (const name of ["inputs", "libraries", "declarations"] as const)
    assert(a[name] === b[name], "Different " + name + " in " + b.dir);
}

// A changed failure is still a failure. Keep losses separate from newcomers
// and compare writes to the original caller, including its overload.
export function losses(base: Observed, run: Observed) {
  const diff = compare(base.rows, run.rows, {before:base.errors, after:run.errors});
  const rows = diff.changed.filter(c => (c.before === "returned" && c.after !== "returned") ||
    (c.cleanBefore && !c.cleanAfter) || c.removedWrites?.length);
  return {rows, returns:diff.returnToFailure, clean:diff.cleanLosses,
    writers:diff.callersWithRemovedWrites, missing:rows.reduce((n,c) => n + (c.removedWrites?.length ?? 0), 0)};
}

export function subset(run: Observed, keys: Set<string>) {
  const rows = run.rows.filter(r => keys.has(key(r)));
  const errors = lines(run.errors).filter(s => keys.has(s.split("\t",2).join("\t"))).join("\n");
  return {rows, errors};
}

// A focused result can cover only some of the suspects. An omitted caller
// is never evidence of a recovery. Report newly introduced losses too.
export function review(base: Observed, run: Observed, check: Observed) {
  const seen = new Set(check.rows.map(key));
  const original = subset(base, seen);
  assert.equal(original.rows.length, check.rows.length, "Unknown or duplicate replay caller");
  const prior = losses(original, subset(run, seen));
  const now = losses(original, check);
  const ids = (rows: typeof prior.rows) => new Set(rows.map(r => r.jar + "\t" + r.owner));
  const oldKeys = ids(prior.rows), newKeys = ids(now.rows);
  const resolved = [...oldKeys].filter(k => !newKeys.has(k));
  const introduced = [...newKeys].filter(k => !oldKeys.has(k));
  return {covered: oldKeys.size, resolved, introduced, prior, now};
}

// Use the original error text, never a mod name. Multiple losses in a
// single family are one request. A clean return with missing writes has
// no error to filter on, so require a complete run in that case.
export function replayArgs(run: Pick<Run,"mode"|"dir">, diff: ReturnType<typeof losses>, demand: string, filter?: string) {
  const patterns = new Set<string>();
  for (const row of diff.rows) {
    const cause = row.after === "returned" ? row.newInit?.[0] : row.after;
    if (filter && !cause?.includes(filter)) continue;
    assert(cause, "Lost writes without a current error require a complete comparison");
    patterns.add(cause);
  }
  assert(patterns.size, "No matching regressions to replay");
  assert(["declarations","enums"].includes(run.mode.execution), "Unknown execution scope");
  assert(!run.mode.support.length || run.mode.execution === "enums", "Unexpected support classes");
  if (run.mode.patch?.serverInstall) return [demand,"--compare",run.dir,"--same-mode",
    ...[...patterns].flatMap(cause => ["--match",cause])];
  return [demand, "--compare", run.dir, ...(run.mode.interpreter ? ["--interpreter"] : []),
    ...(run.mode.execution === "enums" ? ["--execute-enums"] : []),
    ...(run.mode.enumDigest ? ["--enum-proof", run.dir] : []),
    ...(run.mode.patch ? ["--patched-game", run.mode.patch.path] : []),
    ...run.mode.support.flatMap(name => ["--support-class", name]),
    ...[...patterns].flatMap(cause => ["--match", cause])];
}
