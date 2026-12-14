// density/run.ts: times vanilla 1.21.1 terrain noise (the overworld density-function
// router) per chunk, single-threaded on one pinned core, with a bit-exact checksum any
// faster evaluator must match. See DensityBench.java for what is measured.
//
//   bun tools/density/run.ts [--nodes] [--seed 12345] [--size 32] [--repeats 5] [--warmup 3] [--no-wait]
//   bun tools/density/run.ts --nodes        list the router's density-function node types/counts
//   bun tools/density/run.ts --dump <file> [--compare <other.dump>]
//                                           write the noise fill as u16 block-name indices
//                                           (+ <file>.names.txt sidecar; see README.md) and,
//                                           with --compare, diff it against another dump in
//                                           that format (tools/density/compare.ts)
//   bun tools/density/run.ts --compiled     stock fill, plus the compiled-router point evaluator (see CompiledRouter.java)
//   bun tools/density/run.ts --fill compiled|stock|ab [--aquifer stock]
//                                           the real noise fill per side (CompiledFill; the compiled side also replaces
//                                           the aquifer, CompiledAquifer, unless --aquifer stock)
//   bun tools/density/run.ts --calcite      the same square through Calcite's worldgen (terrain_1211 example of the fork
//                                           pinned in tools/manifest.toml [calcite], built with its pinned [cargo]
//                                           profile `dist`; AGPL: fetched and built at run time, never vendored)
//   bun tools/density/run.ts --profile      async-profiler (itimer) over the whole JVM run, collapsed stacks to .runs/density/profile.collapsed
//   bun tools/density/run.ts --jar <server-...-srg.jar> [--libs <libraries dir>]
//
// Vanilla (Mojang-named -srg jar + libraries/): --jar (or $MCHYPER_DENSITY_JAR) with its libraries/ (derived from the
// jar's libraries/net/minecraft/server/<ver>/ path, or --libs / $MCHYPER_DENSITY_LIBS); otherwise the NeoForge
// installer pinned in tools/manifest.toml, run once with --installServer into the shared cache (its tree carries the
// same srg jar). No local pack folder is assumed: on a fresh VM the same command fetches what it needs. JDK: the pinned
// release Mojang ships 1.21.1 with. Each timing run appends a row to results/density-<date>.jsonl (median ns/chunk,
// checksum, compiled speedup when --compiled) in `finally`, with its status. Pinned core: $MCHYPER_DENSITY_CORE.
import { parseArgs } from "node:util";
import { existsSync, mkdirSync, readdirSync, rmSync, statSync, renameSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { ROOT, CACHE, jdk, jdkTool, javaForMc, asmJar, asyncProfiler, download, gameJar } from "../lib/fetch.ts";
import { loaderPin, manifest, cargoProfile } from "../lib/manifest.ts";
import { exec } from "../lib/proc.ts";
import { main, causeOf, type Run } from "../lib/run.ts";
import { home } from "../lib/pack.ts";
import { parseSummary, requireTiming } from "./summary.ts";
import { which } from "../lib/machine.ts";

const MC = "1.21.1"; // the version DensityBench.java is written against
const NEOFORGE = "neoforge-21.1.268"; // tools/manifest.toml [loaders]: the fetched tree's srg jar (ATM10's loader release)

const { values: a, positionals } = parseArgs({
  options: {
    nodes: { type: "boolean", default: false },
    compiled: { type: "boolean", default: false },
    calcite: { type: "boolean", default: false },
    fill: { type: "string" }, // compiled | stock | ab (implies --compiled for the sides to exist)
    aquifer: { type: "string" }, // compiled (default) | stock: whether the compiled fill also replaces the aquifer (CompiledAquifer)
    profile: { type: "boolean", default: false },
    seed: { type: "string", default: "12345" },
    size: { type: "string", default: "32" },
    repeats: { type: "string", default: "5" },
    warmup: { type: "string", default: "3" },
    heap: { type: "string", default: "4G" },
    dump: { type: "string" },
    compare: { type: "string" },
    jar: { type: "string" },
    libs: { type: "string" },
    "no-wait": { type: "boolean", default: false },
  },
  allowPositionals: true,
});
// The JVM runs with cwd=.runs/density (below), so absolutize against the caller's cwd.
const dumpPath = a.dump ? resolve(a.dump) : undefined;
const comparePath = a.compare ? resolve(a.compare) : undefined;
if (a.fill && !["ab", "compiled", "stock"].includes(a.fill)) { console.error(`--fill must be ab, compiled or stock, got ${a.fill}`); process.exit(2); }
if (a.aquifer && !["compiled", "stock"].includes(a.aquifer)) { console.error(`--aquifer must be compiled or stock, got ${a.aquifer}`); process.exit(2); }
const explicitJar = a.jar ?? process.env.MCHYPER_DENSITY_JAR;
const explicitLibs = a.libs ?? process.env.MCHYPER_DENSITY_LIBS;

/** libraries/ for a jar at libraries/net/minecraft/server/<ver>/<jar>, else the jar's own dir. */
function libsForJar(jar: string): string {
  const derived = resolve(dirname(jar), "../../../..");
  return existsSync(join(derived, "net", "minecraft", "server")) ? derived : dirname(jar);
}

/** The pinned NeoForge installer, run once into the shared cache; its tree's srg jar is vanilla with Mojang names. */
async function installedJar(run: Run, java: string): Promise<{ jar: string; libs: string }> {
  const dir = join(CACHE, "density", NEOFORGE);
  const libs = join(dir, "libraries");
  const found = () => findFile(join(libs, "net", "minecraft", "server"), /-srg\.jar$/);
  let jar = found();
  if (!jar) {
    const pin = loaderPin(NEOFORGE);
    const installer = await download(pin.url, join(CACHE, "density", `${NEOFORGE}-installer.jar`), pin);
    run.log(`installing ${NEOFORGE} server files into ${dir} (one-off, downloads libraries)`);
    const part = `${dir}.part-${process.pid}`;
    rmSync(part, { recursive: true, force: true });
    mkdirSync(part, { recursive: true });
    const child = run.spawn("neoforge-install", [java, "-jar", installer, "--installServer", part], { cwd: part, quiet: true });
    const e = await child.exited;
    if (e.code !== 0) throw new Error(`NeoForge --installServer failed: ${child.describeExit()}`);
    rmSync(dir, { recursive: true, force: true });
    renameSync(part, dir);
    jar = found();
  }
  if (!jar) throw new Error(`NeoForge install at ${dir} produced no -srg jar under libraries/net/minecraft/server`);
  return { jar, libs };
}

function findFile(dir: string, re: RegExp): string | undefined {
  if (!existsSync(dir)) return undefined;
  for (const ent of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, ent.name);
    if (ent.isDirectory()) { const hit = findFile(p, re); if (hit) return hit; }
    else if (re.test(ent.name)) return p;
  }
  return undefined;
}

// Vanilla 1.21.1's own library versions, first on the classpath so the pack tree's
// duplicate older copies (kept for mods) never win; everything else follows.
const PREFERRED = [
  "com/mojang/authlib/6.0.54/authlib-6.0.54.jar",
  "com/mojang/brigadier/1.3.10/brigadier-1.3.10.jar",
  "com/mojang/datafixerupper/8.0.16/datafixerupper-8.0.16.jar",
  "com/mojang/logging/1.2.7/logging-1.2.7.jar",
  "com/google/guava/guava/32.1.2-jre/guava-32.1.2-jre.jar",
  "com/google/guava/failureaccess/1.0.1/failureaccess-1.0.1.jar",
  "com/google/guava/listenablefuture/9999.0-empty-to-avoid-conflict-with-guava/listenablefuture-9999.0-empty-to-avoid-conflict-with-guava.jar",
  "com/google/code/gson/gson/2.10.1/gson-2.10.1.jar",
  "com/google/errorprone/error_prone_annotations/2.18.0/error_prone_annotations-2.18.0.jar",
  "com/google/j2objc/j2objc-annotations/2.8/j2objc-annotations-2.8.jar",
  "org/apache/commons/commons-lang3/3.14.0/commons-lang3-3.14.0.jar",
  "commons-io/commons-io/2.15.1/commons-io-2.15.1.jar",
  "it/unimi/dsi/fastutil/8.5.12/fastutil-8.5.12.jar",
  "org/apache/logging/log4j/log4j-api/2.22.1/log4j-api-2.22.1.jar",
  "org/apache/logging/log4j/log4j-core/2.22.1/log4j-core-2.22.1.jar",
  "org/slf4j/slf4j-api/2.0.9/slf4j-api-2.0.9.jar",
  "org/joml/joml/1.10.5/joml-1.10.5.jar",
  "org/lz4/lz4-java/1.8.0/lz4-java-1.8.0.jar",
  "com/github/oshi/oshi-core/6.4.10/oshi-core-6.4.10.jar",
  "io/netty/netty-buffer/4.1.97.Final/netty-buffer-4.1.97.Final.jar",
  "io/netty/netty-codec/4.1.97.Final/netty-codec-4.1.97.Final.jar",
  "io/netty/netty-common/4.1.97.Final/netty-common-4.1.97.Final.jar",
  "io/netty/netty-transport/4.1.97.Final/netty-transport-4.1.97.Final.jar",
  "io/netty/netty-resolver/4.1.97.Final/netty-resolver-4.1.97.Final.jar",
];

function allJars(dir: string): string[] {
  const out: string[] = [];
  for (const ent of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, ent.name);
    if (ent.isDirectory()) out.push(...allJars(p));
    else if (ent.name.endsWith(".jar") && statSync(p).size > 0) out.push(p);
  }
  return out.sort();
}

function classpath(jar: string, libs: string): string {
  const seen = new Set<string>();
  const parts: string[] = [];
  const add = (p: string) => { if (existsSync(p) && !seen.has(p)) { seen.add(p); parts.push(p); } };
  add(jar);
  for (const rel of PREFERRED) add(join(libs, rel));
  for (const j of allJars(libs)) add(j);
  return parts.join(":");
}

async function compile(java: string, cp: string, jar: string): Promise<string> {
  const src = join(ROOT, "tools", "density");
  const out = join(ROOT, ".runs", "density", `classes-${process.pid}`);
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  // The -srg jar carries no version.json, but SharedConstants.tryDetectVersion (needed before Bootstrap boots the
  // registries) reads one from the classpath. The sibling -extra jar has it; put just that file at the classes root.
  const extra = jar.replace(/-srg\.jar$/, "-extra.jar");
  if (existsSync(extra)) await exec([jdkTool(java, "jar"), "--extract", "--file", extra, "version.json"], { cwd: out });
  const srcs = readdirSync(src).filter((f) => f.endsWith(".java")).map((f) => join(src, f));
  await exec([jdkTool(java, "javac"), "-proc:none", "-cp", cp, "-d", out, ...srcs]);
  return out;
}

/** The pinned Calcite fork's terrain_1211 example, built once per commit with Calcite's measured profile (`dist`: its
 * `release` is opt-level 1, and timing a `--release` build was one of the runs lost on 2026-12-13). */
async function calciteTerrain(run: Run): Promise<string> {
  const { repo, commit } = manifest.calcite;
  const profile = cargoProfile("calcite");
  const dir = join(CACHE, "calcite", commit.slice(0, 12));
  const bin = join(dir, "target", profile, "examples", "terrain_1211");
  if (existsSync(bin)) return bin;
  if (!existsSync(join(dir, ".git"))) {
    run.log(`fetching Calcite ${commit.slice(0, 12)} from ${repo}`);
    mkdirSync(dir, { recursive: true });
    await exec(["git", "init", "-q"], { cwd: dir });
    await exec(["git", "fetch", "-q", "--depth", "1", repo, commit], { cwd: dir });
    await exec(["git", "checkout", "-q", "FETCH_HEAD"], { cwd: dir });
  }
  // Calcite's own one fetch step (its tools/vanilla.sh: pinned vanilla jar, JDK, datagen, decompile) that its build reads
  const version = readFileSync(join(dir, "vanilla.toml"), "utf8").match(/^version = "(.+)"$/m)?.[1];
  if (version && !existsSync(join(dir, ".vanilla", version, "generated"))) {
    run.log(`running Calcite's tools/vanilla.sh for ${version} (one-off: downloads and decompiles the vanilla server)`);
    const v = run.spawn("calcite-vanilla", ["bash", "tools/vanilla.sh"], { cwd: dir, quiet: true });
    if ((await v.exited).code !== 0) throw new Error(`Calcite's tools/vanilla.sh failed: ${v.describeExit()}`);
  }
  run.log(`cargo build --profile ${profile} -p calcite-worldgen --example terrain_1211 (Calcite ${commit.slice(0, 12)})`);
  const b = run.spawn("calcite-build", ["cargo", "build", "--profile", profile, "-q", "-p", "calcite-worldgen", "--example", "terrain_1211"], { cwd: dir, quiet: true });
  if ((await b.exited).code !== 0) throw new Error(`Calcite build failed: ${b.describeExit()}`);
  if (!existsSync(bin)) throw new Error(`Calcite built but ${bin} is missing`);
  return bin;
}

await main("density", () => {
  if (positionals.length) throw new Error(`unknown args: ${positionals.join(" ")}`);
  if (a.compare && !a.dump) throw new Error("--compare needs --dump (the Java fill to diff against)");
  const files = [];
  if (explicitJar) files.push({ path: home(explicitJar), what: "vanilla -srg jar (--jar)", fix: "point --jar at libraries/net/minecraft/server/<ver>/server-<ver>-srg.jar of a NeoForge install, or drop --jar to fetch the pinned one" });
  if (explicitLibs) files.push({ path: home(explicitLibs), what: "libraries tree (--libs)", fix: "point --libs at the install's libraries/" });
  if (comparePath) files.push({ path: comparePath, what: "dump to compare against (--compare)", fix: "write it first with --dump" });
  return { jdks: [javaForMc(MC)], files, bins: [...(a.profile ? ["tar"] : []), ...(a.calcite ? ["git", "jq", "curl", "unzip", "bash"] : [])], cargo: a.calcite, vanilla: a.calcite ? [MC] : [], diskGb: a.calcite ? 4 : 1 };
}, async (run) => {
  const java = jdk(javaForMc(MC));
  const { jar, libs } = explicitJar
    ? { jar: home(explicitJar), libs: explicitLibs ? home(explicitLibs) : libsForJar(home(explicitJar)) }
    : await installedJar(run, java);
  // ASM (the compiler's bytecode emitter, CompiledRouter.java) rides on the classpath in every mode so the harness
  // sources always compile the same way; stock timing and checksum paths do not reference it.
  // Calcite reads worldgen data (data/minecraft/worldgen/...), which NeoForge keeps out of the -srg classes jar: give it
  // Mojang's pinned 1.21.1 game jar, the same data the srg jar's game was built from
  if (a.calcite) return calciteRun(run, await gameJar(MC));
  const cp = classpath(jar, libs) + ":" + (await asmJar());
  const classes = await compile(java, cp, jar);
  run.log(`vanilla ${jar}`);
  run.log(`jdk     ${java}`);
  const core = process.env.MCHYPER_DENSITY_CORE ?? String(Math.max(0, run.machine.cores - 1));
  const taskset = which("taskset");
  const workdir = join(ROOT, ".runs", "density");
  mkdirSync(workdir, { recursive: true }); // vanilla's logger drops logs/ in the cwd; keep it out of the repo
  const profFile = join(workdir, "profile.collapsed");
  const apLib = a.profile ? (await asyncProfiler()).lib : "";
  if (a.profile) rmSync(profFile, { force: true });
  await run.lease({ wait: !a["no-wait"] });
  const benchArgs = [
    `-Xmx${a.heap}`,
    ...(process.env.MCHYPER_NOPRUNE ? ["-Dmchyper.compiled.noprune=true"] : []),
    ...(process.env.MCHYPER_BISECT ? [`-Dmchyper.compiled.bisect=${process.env.MCHYPER_BISECT}`] : []),
    ...(process.env.MCHYPER_DEBUG_REJECTS ? ["-Dmchyper.compiled.debugrejects=true"] : []),
    // --fill compiled|stock|ab: which noise-fill sides run in this JVM (CompiledFill); the point evaluator is skipped
    ...(a.fill ? [`-Dmchyper.fill=${a.fill}`, "-Dmchyper.fill.nopoints=true"] : []),
    // --aquifer stock: the compiled fill keeps every stock aquifer (the A/B of CompiledAquifer alone)
    ...(a.aquifer ? [`-Dmchyper.fill.aquifer=${a.aquifer}`] : []),
    ...(a.profile ? [`-agentpath:${apLib}=start,event=itimer,interval=1ms,sig,threads,file=${profFile},format=collapsed`] : []),
    "-cp", `${classes}:${cp}`, "mchyper.density.DensityBench",
    "--seed", a.seed!, "--size", a.size!, "--repeats", a.repeats!, "--warmup", a.warmup!,
    ...(a.nodes ? ["--nodes"] : []),
    ...(dumpPath ? ["--dump", dumpPath] : []),
    ...(a.compiled || a.fill ? ["--compiled"] : []),
  ];
  run.log(a.nodes ? "listing router nodes" : `timing on core ${core}${taskset ? "" : " (no taskset on this machine: unpinned)"}`);
  const row: Record<string, unknown> = { mc: MC, mode: a.nodes ? "nodes" : a.fill ? `fill-${a.fill}${a.aquifer === "stock" ? "-stock-aquifer" : ""}` : a.compiled ? "compiled" : "stock", seed: a.seed, size: Number(a.size), repeats: Number(a.repeats), warmup: Number(a.warmup), core: taskset ? Number(core) : null, java, jar };
  let status = "failed";
  let child;
  try {
    child = run.spawn("density", taskset ? [taskset, "-c", core, java, ...benchArgs] : [java, ...benchArgs], { cwd: workdir, stdout: true });
    const e = await child.exited;
    if (e.code !== 0) throw new Error(`DensityBench failed: ${child.describeExit()}`);
    Object.assign(row, parseSummary(child.lines));
    if (!a.nodes && !dumpPath) requireTiming(row);
    rmSync(join(ROOT, ".runs", "density", `classes-${process.pid}`), { recursive: true, force: true });
    status = "ok";
  } catch (e) {
    status = run.stopping ? "interrupted" : "failed";
    row.cause = causeOf(e);
    throw e;
  } finally {
    if (!a.nodes && !dumpPath) run.row(`density-${new Date().toISOString().slice(0, 10)}.jsonl`, { ...row, status });
  }
  if (a.profile) run.log(existsSync(profFile) ? `profile: ${profFile}` : `profile: no file written to ${profFile} (profiler stop?)`);
  if (dumpPath && comparePath) {
    const cmp = run.spawn("compare", [process.execPath, join(ROOT, "tools", "density", "compare.ts"), dumpPath, comparePath, "--size", a.size!], { cwd: ROOT, stdout: true });
    const e = await cmp.exited;
    return e.code ?? 2; // 1 = mismatches found, 2 = compare failed
  }
});

/** --calcite: the same seed and square through Calcite's terrain fill in exact 1.21.1 double semantics (`--exact`), on
 * the same pinned core, reading the same srg jar's worldgen data; one row like the Java modes'. */
async function calciteRun(run: Run, jar: string) {
  const bin = await calciteTerrain(run);
  const core = process.env.MCHYPER_DENSITY_CORE ?? String(Math.max(0, run.machine.cores - 1));
  const taskset = which("taskset");
  await run.lease({ wait: !a["no-wait"] });
  const argv = [bin, "--jar", jar, "--seed", a.seed!, "--size", a.size!, "--repeats", a.repeats!, "--warmup", a.warmup!, "--exact", ...(dumpPath ? ["--dump", dumpPath] : [])];
  const row: Record<string, unknown> = { mc: MC, mode: "calcite", calcite: manifest.calcite.commit.slice(0, 12), profile: cargoProfile("calcite"), seed: a.seed, size: Number(a.size), repeats: Number(a.repeats), warmup: Number(a.warmup), core: taskset ? Number(core) : null, jar };
  let status = "failed";
  try {
    const child = run.spawn("calcite", taskset ? [taskset, "-c", core, ...argv] : argv, { cwd: join(ROOT, ".runs", "density"), stdout: true });
    const e = await child.exited;
    if (e.code !== 0) throw new Error(`terrain_1211 failed: ${child.describeExit()}`);
    Object.assign(row, parseSummary(child.lines));
    if (!dumpPath) requireTiming(row);
    status = "ok";
  } catch (e) {
    status = run.stopping ? "interrupted" : "failed";
    row.cause = causeOf(e);
    throw e;
  } finally {
    if (!dumpPath) run.row(`density-${new Date().toISOString().slice(0, 10)}.jsonl`, { ...row, status });
  }
}
