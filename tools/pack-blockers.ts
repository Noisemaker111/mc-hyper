// compute: coordinator — verify local archives, then place the constructor test separately.
import assert from "node:assert/strict";
import { mkdtempSync, readdirSync, statSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { exec, finding, main, need, step, verify } from "../lib/run";
import { probeConstructors } from "./lib/constructor-pool";
import {serverPatch, verifiedGameFields} from "./lib/server-patch";
import {fieldProviders,numericProviders,patchedEnumCandidates} from "./lib/constructor-blockers";
import { loadRun } from "./lib/constructor-loop";
import { firstBatch, selectLanes, workerCounts } from "./lib/constructor-lanes";
import { zipEntries } from "./lib/jar";
import { attempts, compare, declarationLookup, missingClasses, selectGroup, formatProgress, platformErrors, progress, startupSummary, summarize, verifyArchives, type Attempt } from "./lib/constructor-results";

const root = resolve(import.meta.dir, "..");
const read = (dir: string, file: string) => Bun.file(join(dir, file)).text();
const sha = (bytes: string | Uint8Array) => new Bun.CryptoHasher("sha256").update(bytes).digest("hex");
const lines = (text: string) => text.split(/\r?\n/).filter(Boolean);

await main("pack-blockers", async args => {
  const {positionals, values} = parseArgs({args, allowPositionals: true, options: {
    "add-support":{type:"string",multiple:true}, "resume-from": {type:"string"}, "patched-game": {type:"string"}, "extend-missing": {type:"boolean"}, local: {type:"boolean"},
    "server-install": {type:"string"}, "extend-providers":{type:"boolean"},
    lane: {type:"string", multiple:true}, "first-batch":{type:"string", multiple:true},
    "enum-proof": {type:"string"}, interpreter: {type:"boolean"}, "support-class": {type:"string", multiple:true}, "execute-enums": {type:"boolean"},
    match: {type:"string", multiple:true}, enums: {type:"boolean"}, plan: {type:"boolean"},
    "same-mode":{type:"boolean"}, "reset-mode":{type:"boolean"},
    library: {type:"string", multiple:true}, compare: {type:"string"}, smoke: {type:"boolean"},
    launcher: {type:"string"}, focus: {type:"string"}, declarations: {type:"string"}, initializer: {type:"string"},
    "probe-binary": {type:"string"},
  }});
  await need("one api-demand run", () => positionals.length === 1 ||
    "bun tools/pack-blockers.ts DEMAND [--local [--resume-from INCOMPLETE_RUN] [--probe-binary EXE]] [--launcher VERSION.json] [--extend-missing | --extend-providers | --add-support INTERNAL_NAME ...] [--server-install ROOT] [--patched-game JAR] [--interpreter] [--execute-enums [--enum-proof RUN] [--support-class INTERNAL_NAME]...] [--library JAR_OR_DIR] [--smoke] [--compare RUN [--same-mode | --reset-mode] [--lane NAME ... | --first-batch NAME ... (requires --same-mode) | --focus TEXT | --initializer TEXT | [--enums] [--match TEXT]... [--plan]]]");
  const binary = values["probe-binary"] && resolve(values["probe-binary"]);
  if (binary) assert(values.local && !values.plan && statSync(binary).isFile(),
    "--probe-binary needs a local constructor test executable");
  const resume=values["resume-from"] && resolve(values["resume-from"]);
  if (resume) {
    assert(values.local && !values.plan && await Bun.file(join(resume,"checkpoints","identity")).exists(),
      "Resume needs --local and an interrupted checkpointed execution");
    assert(!await Bun.file(join(resume,"report.json")).exists(),"Already complete. Compare the saved report.");
  }
  const previous = values.compare && resolve(values.compare);
  const grouped = !!(values.enums || values.match);
  const focused = !!(values.focus || values.initializer || grouped || values.lane);
  if (values["first-batch"]) assert(!focused && values["same-mode"] && !values.smoke,
    "--first-batch requires an unfiltered --same-mode comparison");
  if (focused) assert(previous && !values.smoke && [values.focus, values.initializer, grouped, values.lane].filter(Boolean).length === 1,
    "Use --compare and one selection mode without --smoke");
  const saved = previous && (focused || values["same-mode"] || values["extend-missing"] || values["patched-game"] || values["server-install"] || values["extend-providers"] || values["add-support"]) ? await loadRun(previous) : undefined;
  if (saved) assert(!saved.focused, "Use a complete, unfiltered comparison as the baseline");
  if (values["same-mode"] || values["reset-mode"])
    assert(previous && !values.plan && !(values["same-mode"] && values["reset-mode"]),
      "Choose one of --same-mode or --reset-mode with --compare for an execution");
  const explicit = !!(values["execute-enums"] || values["support-class"] || values["enum-proof"]);
  if (values["same-mode"]) assert(!explicit && !values.interpreter && !values.smoke, "Do not override --same-mode");
  const inherit = saved && !values.plan && !values["reset-mode"] && !explicit ? saved.mode : undefined;
  if (inherit) {
    assert(["enums","declarations"].includes(inherit.execution), "Unknown saved execution mode");
    values.interpreter ||= inherit.interpreter;
    console.log("Reusing saved execution settings", inherit.execution, inherit.support.length, "support classes");
  }
  const execution = values["execute-enums"] || inherit?.execution === "enums" ? "enums" : undefined;
  let patch = values["patched-game"] ? resolve(values["patched-game"]) : inherit?.patch?.path;
  if (values["patched-game"]) assert(!values.plan && !values["same-mode"] && !values["reset-mode"],
    "Patched game is an execution change");
  const support = [...new Set(values["support-class"] ?? inherit?.support ?? [])];
  const install = values["server-install"] ? resolve(values["server-install"]) : inherit?.patch?.serverInstall;
  let evidence;
  let serverOwners:string[] = [];
  if (install) {
    assert(saved && execution && !values.plan && !values["reset-mode"] && !values["patched-game"] &&
      !values["enum-proof"] && !values.launcher && !values.library && !values["extend-missing"] && !saved.mode.enumDigest,
      "Server patch requires a pinned baseline with no separately transformed enum");
    if (values["server-install"]) assert(!values["same-mode"] && !saved.mode.patch && inherit,
      "Server provider selection changes execution mode. Use an unpatched baseline.");
    evidence = await serverPatch(install,saved.libraries,saved.declarations);
    patch = evidence.path;
    if (inherit?.patch) {
      assert.equal(inherit.patch.digest,evidence.digest,"Changed server patch");
      serverOwners = inherit.patch.owners;
    } else {
      const [digest,file] = saved.declarations.trimEnd().split("\t");
      const candidates = patchedEnumCandidates(saved,
        declarationLookup(await Bun.file(file).bytes(),digest),
        declarationLookup(await Bun.file(evidence.path).bytes(),evidence.digest),new Set(support));
      serverOwners = [...new Set(candidates.map(c=>c.owner))];
      assert(serverOwners.length,"No verified new enum methods");
      support.push(...serverOwners);
      console.log("Selected server patch additions",candidates);
    }
  }
  const trial = values["add-support"];
  if (trial) {
    assert(saved && inherit && execution && !values["same-mode"] && !values.smoke && !values.library &&
      !values.launcher && !values["patched-game"] && !values["server-install"] &&
      !values["extend-providers"] && !values["extend-missing"] && !values.interpreter,
      "Add support to an existing native-first execution only, without replacing its settings");
    const [digest,file] = saved.declarations.trimEnd().split("\t");
    const named = declarationLookup(await Bun.file(file).bytes(),digest);
    const patched = inherit.patch && declarationLookup(await Bun.file(inherit.patch.path).bytes(),inherit.patch.digest);
    for (const owner of trial) {
      assert(!support.includes(owner) && named(owner)?.name===owner,"Duplicate or unknown provider "+owner);
      const replacement=patched?.(owner);
      if (replacement) {
        assert.equal(replacement.name,owner,"Changed class owner");
        if (evidence) serverOwners=[...serverOwners,owner];
      }
      support.push(owner);
      console.log("Explicit trial",owner,replacement?"patched":"named");
    }
  }
  if (values["extend-providers"]) {
    assert(saved && inherit && execution && !values["same-mode"] && !values.smoke && !values["extend-missing"]
      && !values.launcher && !values.library && !values["patched-game"] && !values.interpreter,
      "Extend only the providers of an existing native-first game execution");
    const [digest,file] = saved.declarations.trimEnd().split("\t");
    const named = declarationLookup(await Bun.file(file).bytes(),digest,true);
    const fields = await verifiedGameFields(saved.libraries,digest);
    const extra = new Set(fieldProviders(saved,named,fields));
    const patchPin = evidence ?? inherit.patch;
    const patched = patchPin && declarationLookup(await Bun.file(patchPin.path).bytes(),patchPin.digest);
    for (const owner of numericProviders(saved,named,owner=>patched?.(owner))) extra.add(owner);
    if (patched && !install) {
      for (const c of patchedEnumCandidates(saved,named,patched,new Set(support))) extra.add(c.owner);
      for (const field of fields) {
        if (extra.has(field.owner)) assert(!patched(field.owner),"Unverified replacement for "+field.owner);
      }
    }
    const additions = [...extra].filter(owner=>!support.includes(owner));
    if (!additions.length && !values["server-install"]) {
      console.log("No new verified providers. Replaying this pack as an unchanged control.");
      assert.deepEqual(serverOwners, evidence ? inherit.patch?.owners : []);
    }
    support.push(...additions);
    console.log("Adding game providers for observed stops",additions);
  }
  if (values["extend-missing"]) {
    assert(saved && inherit && execution && !values["same-mode"] && !values.smoke,
      "Use --extend-missing with --compare and an existing game execution baseline");
    const [digest, file] = saved.declarations.trimEnd().split("\t");
    const lookup = declarationLookup(await Bun.file(file).bytes(), digest);
    const registry = await read(resolve(positionals[0]), "registry.tsv");
    const additions = missingClasses(saved.rows, lookup, registry).filter(n => !support.includes(n));
    assert(additions.length, "No new missing classes in pinned game");
    support.push(...additions);
  }
  assert(support.every(s => /^[\w$]+(?:\/[\w$]+)*$/.test(s)) && (!support.length || execution),
    "Use --support-class with an internal class name and --execute-enums");
  const enumProof = values["enum-proof"] ? resolve(values["enum-proof"]) : inherit?.enumDigest ? previous : undefined;
  if (enumProof) assert(execution && previous, "--enum-proof requires --execute-enums and --compare");
  if (values.plan) assert(grouped && !values.interpreter && !execution && !values.library && !values.launcher && !values.declarations,
    "Use --plan with --compare and --enums or --match on existing inputs");
  const demand = resolve(positionals[0]);
  const manifest = await read(demand, "inputs.tsv");
  if (previous) assert.equal(sha(await read(previous, "inputs.tsv")), sha(manifest), "Different archive inputs");
  const inputs = lines(manifest);
  const hashes = new Set<string>();
  for (const [i, line] of inputs.entries()) {
    const [id, hash, file] = line.split("\t");
    assert(Number(id) === i + 1 && /^[0-9a-f]{64}$/.test(hash) && file && !hashes.has(hash));
    hashes.add(hash);
  }
  let groupSummary: Omit<ReturnType<typeof selectGroup>, "selected"> | undefined;
  async function select(rows: Attempt[]) {
    assert(saved, "Missing verified baseline");
    let lookup;
    if (values.enums) {
      const [digest, file] = saved.declarations.trimEnd().split("\t");
      assert(file, "Missing declaration pin");
      lookup = declarationLookup(await Bun.file(file).bytes(), digest);
    }
    const report = summarize(rows, inputs.length);
    const {selected, ...summary} = selectGroup(rows, saved.errors, values.match ?? [], lookup);
    groupSummary = summary;
    const total = report.attemptedJars;
    for (const g of summary.groups) console.log(g.name, g.jars + "/" + total, "jars,",
      g.terminalJars + "/" + report.failedJars, "terminal,", g.initializerJars + "/" + total, "initializer");
    console.log("Union", summary.jars + "/" + total, "jars,", summary.terminalJars + "/" + report.failedJars,
      "terminal matches,", summary.failedJars + "/" + report.failedJars, "failed for any reason,",
      summary.attempts + "/" + saved.stats.attemptedConstructors.value,
      "attempts,", summary.withWrites + "/" + summary.attempts, "already recorded writes");
    return selected;
  }
  if (values.plan && saved) {
    console.log("Saved execution", saved.mode.execution, saved.mode.interpreter ? "interpreter" : "native-first",
      saved.mode.support.length, "support classes, transformed enum", saved.mode.enumDigest ?? "none");
    const selected = await select(saved.rows);
    await verify("saved observations only, no constructor execution", () => selected.length > 0);
    return;
  }
  const out = mkdtempSync(join(root, ".runs", "constructors-"));
  console.log("Evidence", out);
  const aliases = new Set(lines(await read(demand, "duplicates.txt")));
  await Bun.write(join(out, "inputs.tsv"), manifest);
  const libraries = new Map<string, string>();
  async function include(path: string, expected?: string) {
    const bytes = await Bun.file(path).bytes();
    if (expected) assert.equal(new Bun.CryptoHasher("sha1").update(bytes).digest("hex"), expected, path);
    const hash = sha(bytes);
    if (!hashes.has(hash) && !libraries.has(hash)) libraries.set(hash, path);
  }
  await step("pin ordered supporting libraries", async () => {
    if (previous && !values.launcher && !values.library) {
      for (const row of lines(await read(previous, "libraries.tsv"))) {
        const [hash, path] = row.split("\t");
        await include(path);
        assert.equal(libraries.get(hash), path, "Changed supporting library " + path);
      }
    }
    if (values.launcher) {
      const version = resolve(values.launcher);
      const base = resolve(version, "../../../libraries");
      for (const {downloads} of (await Bun.file(version).json()).libraries) {
        const artifact = downloads.artifact;
        assert(artifact?.sha1 && artifact.path && !artifact.path.includes(".."));
        await include(join(base, artifact.path), artifact.sha1);
      }
    }
    for (const arg of values.library ?? []) {
      const path = resolve(arg);
      if (statSync(path).isDirectory()) {
        const files = readdirSync(path, {recursive:true, encoding:"utf8"}).filter(f => /\.(jar|jmod)$/i.test(f)).sort();
        assert(files.length, "Empty library directory " + path);
        for (const file of files) await include(join(path, file));
      } else await include(path);
    }
    const pinned = [...libraries].map(row => row.join("\t")).join("\n");
    if (previous && await Bun.file(join(previous, "libraries.tsv")).exists()) {
      const same = pinned === await read(previous, "libraries.tsv");
      console.log("Same supporting libraries:", same);
      if (focused) assert(same, "Focus requires unchanged libraries");
    }
    await Bun.write(join(out, "libraries.tsv"), pinned);
  });
  // Keep declarations out of the executable class path and service index.
  const previousDeclarations = previous && await Bun.file(join(previous, "declarations.tsv")).exists()
    ? await read(previous, "declarations.tsv") : undefined;
  const declarations = values.declarations ? resolve(values.declarations) : previousDeclarations?.split("\t")[1];
  let declarationDigest: string | undefined;
  if (declarations) {
    declarationDigest = sha(await Bun.file(declarations).bytes());
    const pin = declarationDigest + "\t" + declarations;
    if (previousDeclarations) assert.equal(pin, previousDeclarations, "Changed declaration archive");
    console.log("Pinned declarations:", declarationDigest, previous && !previousDeclarations ? "(added input)" : "");
    await Bun.write(join(out, "declarations.tsv"), pin);
  }
  if (execution) {
    assert(declarationDigest, "Game execution requires pinned game bytecode via --declarations or --compare");
    console.log("Executable scope", execution, "from verified game archive", declarationDigest);
    await Bun.write(join(out, "executable-enums.sha256"), declarationDigest);
    if (support.length) {
      console.log("Additional game bytecode", support);
      await Bun.write(join(out, "support-classes.txt"), support.join("\n"));
    }
  }
  let transformation;
  if (enumProof) {
    // A saved constructor run carries its own verified copy. Replays must
    // keep that bytecode even when the original Java work directory is gone.
    const saved = await Bun.file(join(enumProof, "report.json")).exists();
    transformation = saved ? JSON.parse(await read(enumProof, "report.json")).transformation
      : JSON.parse(await read(enumProof, "enum.json"));
    assert(transformation, "Missing enum transformation");
    const {owner, classDigest, inputDigest, libraryDigest} = transformation;
    assert(/^[\w$]+(?:\/[\w$]+)+$/.test(owner) && !support.includes(owner), "Invalid or duplicate enum provider");
    assert.equal(inputDigest, sha(manifest), "Changed enum providers");
    assert.equal(libraryDigest, sha(await read(out, "libraries.tsv")), "Changed enum libraries");
    assert.equal(transformation.declarationDigest, declarationDigest, "Changed enum base");
    const bytes = await Bun.file(saved ? join(enumProof, "enum.class") : join(enumProof, "result", owner + ".class")).bytes();
    assert.equal(sha(bytes), classDigest, "Changed transformed enum");
    await Bun.write(join(out, "enum.class"), bytes);
    const {values, original} = transformation;
    assert(Array.isArray(values) && Array.isArray(original) && original.length > 0 && values.length > original.length);
    assert.deepEqual(values.slice(0, original.length), original);
    assert(values.every((v, i) => /^VALUE [^\s]+ [0-9]+ [^\r\n]+$/.test(v) && v.split(" ")[2] === String(i)),
      "Invalid enum observation");
    assert.equal(new Set(values.map(v => v.split(" ")[1])).size, values.length, "Duplicate enum value");
    await Bun.write(join(out, "enum-values.txt"), values.join("\n"));
    await Bun.write(join(out, "enum.tsv"), [owner, classDigest].join("\t"));
    console.log("Verified transformed enum", owner, classDigest);
  }
  let patchedGame;
  if (patch) {
    assert((transformation?.patchHash || evidence) && support.length, "Patched support requires a pinned loader proof and support classes");
    const bytes = await Bun.file(patch).bytes();
    const digest = sha(bytes);
    assert.equal(digest, evidence?.digest ?? transformation.patchHash, "Changed patched game archive");
    const entries = new Set(zipEntries(Buffer.from(bytes)).map(e => e.name));
    const owners = evidence ? serverOwners : support.filter(name => entries.has(name + ".class"));
    assert(owners.every(name=>entries.has(name+".class") && support.includes(name)), "Missing patch provider");
    assert(owners.length, "No selected classes in patched game");
    patchedGame = {path:patch, digest, owners, ...(evidence && {serverInstall:install,serverEvidence:evidence})};
    if (inherit?.patch && !trial && !values["extend-missing"] && !values["extend-providers"]) assert.deepEqual(patchedGame, inherit.patch, "Changed patched class selection");
    console.log("Patched game support", owners);
    await Bun.write(join(out, "patched-game.tsv"), [digest, patch, ...owners].join("\t"));
  }
  const sources = [
    join(process.env.MMT_ROOT ?? resolve(root, "../modding-accelerator"), "bench/oracle/parity/ApiDemand.java"),
    join(root, "tools/parity/ModConstructors.java"),
  ];
  const key = sha(manifest + (await exec(["java", "--version"], {quiet:true})).out +
    (await Promise.all(sources.map(path => Bun.file(path).text()))).join("\n"));
  const cache = join(demand, "constructors-" + key + ".json");
  let before: Attempt[] | undefined;
  const selected = await step("verify archive hashes and locate @Mod classes", async () => {
    const warm = await Bun.file(cache).exists();
    const entries = join(out, "entrypoints.tsv");
    if (warm) {
      // The source/JDK/manifest key already pins the scanner. Reverify
      // contents in bounded parallel streams without recompiling the scanner.
      await verifyArchives(inputs, checked => {
        if (checked % 100 === 0 || checked === inputs.length) console.log("Verified", checked + "/" + inputs.length, "archives");
      });
    } else {
      await exec(["javac", "-d", out, ...sources]);
      await exec(["java", "-Xmx768m", "-cp", out, "ModConstructors", join(out, "inputs.tsv"), entries]);
    }
    const data = warm ? await Bun.file(cache).json() : {rows: await Bun.file(entries).text()};
    if (warm) assert.equal(data.digest, sha(data.rows), "Damaged annotation cache");
    else await Bun.write(cache, JSON.stringify({rows: data.rows, digest:sha(data.rows)}));
    const rows = lines(data.rows);
    const ambiguous = rows.filter(row => aliases.has(row.split("\t")[1]));
    await Bun.write(join(out, "ambiguous.tsv"), ambiguous.join("\n"));
    const unique = rows.filter(row => !aliases.has(row.split("\t")[1]));
    console.log(inputs.length, "jars,", libraries.size, "libraries,", rows.length, "annotated,", ambiguous.length, "ambiguous");
    assert(unique.length && new Set(unique).size === unique.length, "No unique candidates or duplicate rows");
    const candidates = values.smoke ? unique.slice(0, 12) : unique;
    if (saved) {
      assert.deepEqual(saved.rows.map(r=>r.jar+"\t"+r.owner),candidates,"Changed baseline entrypoints");
      before = saved.rows;
    } else if (previous) before = attempts(await read(previous, "attempts.tsv"), candidates);
    if (values.lane && saved) {
      before = selectLanes(saved.rows, saved.errors, values.lane);
      return before.map(row => row.jar + "\t" + row.owner);
    }
    if (grouped && previous && before) {
      before = await select(before);
      return before.map(row => row.jar + "\t" + row.owner);
    }
    if (values.initializer && previous && before) {
      before = platformErrors(saved!.errors, before, values.initializer).matching!;
      assert(before.length, "No previous initializer errors matched");
      return before.map(row => row.jar + "\t" + row.owner);
    }
    if (values.focus && before) {
      const pattern = values.focus;
      before = before.filter(row => row.status === "failed" && row.error.includes(pattern));
      assert(before.length, "No previous failures matched focus");
      return before.map(row => row.jar + "\t" + row.owner);
    }
    return candidates;
  });
  await Bun.write(join(out, "selected.tsv"), selected.join("\n") + "\n");
  const first = saved && values["first-batch"] && firstBatch(saved.rows,saved.errors,values["first-batch"]);
  if (first) await Bun.write(join(out,"first-batch.txt"),first);
  if (values.local) await Bun.write(join(out,"checkpoint-source.txt"),resume ?? "");
  await step("run isolated constructors", () => probeConstructors(out, !!values.interpreter, values.local, binary));
  const probeBinary = await read(out, "probe-binary.sha256");
  assert(/^[a-f0-9]{64}$/.test(probeBinary), "Invalid constructor executable fingerprint");
  const output = await read(out, "attempts.tsv");
  const rows = attempts(output, selected);
  const assignments = await read(out, "workers.tsv");
  console.log("Attempted jars by worker",workerCounts(rows,assignments));
  const initializers = await read(out, "initializers.tsv");
  const suppressed = platformErrors(initializers, rows);
  const report = summarize(rows, inputs.length);
  await verify("all requested classes accounted for with observed execution", () => report.attemptedJars > 0);
  let previousProgress;
  if (before && previous) {
    const selectedSet = new Set(selected);
    const priorErrors = join(previous, "initializers.tsv");
    let history;
    if (await Bun.file(priorErrors).exists()) {
      const subset = lines(await Bun.file(priorErrors).text()).filter(row =>
        selectedSet.has(row.split("\t", 2).join("\t")));
      history = {before:subset.join("\n"), after:initializers};
      previousProgress = progress(summarize(before, inputs.length), platformErrors(history.before, before));
      console.log("Previous run, same selected entries");
      console.log(formatProgress(previousProgress));
    }
    const diff = compare(before, rows, history);
    await Bun.write(join(out, "changes.json"), JSON.stringify(diff, null, 2));
    const {changed, ...stats} = diff;
    console.log("Transitions", stats, "total changed", changed.length);
  }
  const totals = progress(report, suppressed);
  const summary = startupSummary(totals, suppressed, focused || values.smoke ? undefined : out);
  const {families} = report;
  await Bun.write(join(out, "report.json"), JSON.stringify({...report, resumedFrom:resume, progress:totals, previousProgress, suppressed, smoke:!!values.smoke,
    attemptsDigest:sha(output), probeBinary, workersDigest:sha(assignments), initializersDigest:sha(initializers), allAttemptsClean:summary.clean,
    groupSummary, interpreter:!!values.interpreter, execution, support, transformation, patchedGame, initializer:values.initializer,
    focus:values.focus, lane:values.lane, firstBatch:values["first-batch"], firstBatchDigest:first ? sha(first) : undefined,
    declarationDigest, inputDigest:sha(manifest), libraryDigest:sha(await read(out, "libraries.tsv"))}, null, 2));
  console.log(focused || values.smoke ? "Selected subset only" : "Isolated constructor results");
  console.log(summary.text);
  console.log(formatProgress(totals));
  console.log("Initializer owners among", report.attemptedJars, "attempted jars (overlap allowed):", suppressed.byOwner);
  for (const group of suppressed.first.slice(0, 5)) console.log(group.jars.length + "/" + report.attemptedJars, "jars first saw", group.error.slice(0, 150));
  for (const group of families.slice(0, 12)) console.log(group.jars.length + "/" + report.failedJars, "failing jars", group.name.slice(0, 155));
  console.log("Evidence", basename(out));
  if (!summary.clean) finding(summary.text.split("\n")[0]);
}, {scopeByArgs:true});
