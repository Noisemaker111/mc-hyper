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
//   bun tools/density/run.ts --profile      async-profiler (itimer) over the whole JVM run, collapsed stacks to .runs/density/profile.collapsed
//   bun tools/density/run.ts --jar <server-...-srg.jar> [--libs <libraries dir>]
//
// Vanilla (Mojang-named -srg jar + libraries/) resolution, in order: --jar /
// $MCHYPER_DENSITY_JAR (pass it in on a bare sandbox; libraries derived from its
// libraries/net/minecraft/server/<ver>/ path, or --libs / $MCHYPER_DENSITY_LIBS), the
// installed ATM10 server tree, then fetched: the NeoForge 21.1.268 installer run with
// --installServer into the shared cache (its tree carries the same srg jar). JDK 21 comes
// from ensureJdk in tools/lib/fetch.ts when present (fetches Temurin on a bare sandbox),
// else jdk(). Nothing here needs systemd or a server: the box lease is a lock file and
// the JVM is a plain pinned child. Pinned core: $MCHYPER_DENSITY_CORE.
import { parseArgs } from "node:util";
import { existsSync, mkdirSync, readdirSync, rmSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { $ } from "bun";
import { ROOT, CACHE, jdk } from "../lib/fetch.ts";
import { waitForQuietBox, releaseBox } from "../lib/launch.ts";

const log = (m: string) => console.error(`[density ${new Date().toLocaleTimeString("en-US", { hour12: false })}] ${m}`);
const { values: a, positionals } = parseArgs({
  options: {
    nodes: { type: "boolean", default: false },
    compiled: { type: "boolean", default: false },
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
if (positionals.length) throw new Error(`unknown args: ${positionals.join(" ")}`);
if (a.compare && !a.dump) throw new Error("--compare needs --dump (the Java fill to diff against)");
// The JVM runs with cwd=.runs/density (below), so absolutize against the caller's cwd.
const dumpPath = a.dump ? resolve(a.dump) : undefined;
const comparePath = a.compare ? resolve(a.compare) : undefined;

const home = (p: string) => resolve(p.replace(/^~(?=\/)/, process.env.HOME!));
// ensureJdk (fetches Temurin when ~/.mmt/jdks lacks it) landed in fetch.ts after this
// branch forked; use it when the tree provides it, else the local-only jdk() lookup.
const fetchMod: any = await import("../lib/fetch.ts");
const java: string = fetchMod.ensureJdk ? await fetchMod.ensureJdk(21) : jdk(21);
const javac = resolve(dirname(java), "javac");
const jarTool = resolve(dirname(java), "jar");

const NEOFORGE = "21.1.268"; // the fetched-fallback installer (ATM10's loader release)

/** libraries/ for a jar at libraries/net/minecraft/server/<ver>/<jar>, else the jar's own dir. */
function libsForJar(jar: string): string {
  const derived = resolve(dirname(jar), "../../../..");
  return existsSync(join(derived, "net", "minecraft", "server")) ? derived : dirname(jar);
}

/** Fetched fallback: install NeoForge into the shared cache and use its tree's srg jar. */
async function installedJar(): Promise<{ jar: string; libs: string }> {
  const dir = join(CACHE, "density", `neoforge-${NEOFORGE}`);
  const libs = join(dir, "libraries");
  const found = () => findFile(join(libs, "net", "minecraft", "server"), /-srg\.jar$/);
  let jar = found();
  if (!jar) {
    const installer = join(CACHE, "density", `neoforge-${NEOFORGE}-installer.jar`);
    if (!existsSync(installer)) {
      mkdirSync(dirname(installer), { recursive: true });
      log(`fetching NeoForge ${NEOFORGE} installer (no local vanilla jar; network needed once)`);
      const res = await fetch(`https://maven.neoforged.net/releases/net/neoforged/neoforge/${NEOFORGE}/neoforge-${NEOFORGE}-installer.jar`);
      if (!res.ok) throw new Error(`NeoForge installer fetch: ${res.status}`);
      await Bun.write(installer + ".part", Buffer.from(await res.arrayBuffer()));
      await $`mv ${installer + ".part"} ${installer}`.quiet();
    }
    log(`installing NeoForge ${NEOFORGE} server files into ${dir} (one-off, downloads libraries)`);
    mkdirSync(dir, { recursive: true });
    const proc = Bun.spawn([java, "-jar", installer, "--installServer", dir], { stdout: "inherit", stderr: "inherit" });
    if ((await proc.exited) !== 0) throw new Error("NeoForge --installServer failed");
    jar = found();
  }
  if (!jar) throw new Error(`NeoForge install at ${dir} produced no -srg jar under libraries/net/minecraft/server`);
  return { jar, libs };
}

/** Pass-in (--jar/env) first, then the installed ATM10 tree, then fetched. */
async function resolveVanilla(): Promise<{ jar: string; libs: string }> {
  const explicit = a.jar ?? process.env.MCHYPER_DENSITY_JAR;
  if (explicit) {
    const jar = home(explicit);
    const libs = a.libs ?? process.env.MCHYPER_DENSITY_LIBS ? home(a.libs ?? process.env.MCHYPER_DENSITY_LIBS!) : libsForJar(jar);
    if (!existsSync(jar)) throw new Error(`no vanilla jar at ${jar} (--jar)`);
    if (!existsSync(libs)) throw new Error(`no libraries tree at ${libs} (--libs)`);
    return { jar, libs };
  }
  const libs = home(process.env.MCHYPER_DENSITY_LIBS ?? "~/.mmt/packs/atm10-8.7/server/libraries");
  const jar = findFile(join(libs, "net", "minecraft", "server"), /-srg\.jar$/);
  if (jar) return { jar, libs };
  return installedJar();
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

/** version.json out of the sibling -extra jar, via the JDK jar tool (no unzip needed). */
async function extractVersion(extra: string, out: string) {
  if (!existsSync(extra)) return;
  const p = Bun.spawn([jarTool, "--extract", "--file", extra, "version.json"], { cwd: out, stdout: "ignore", stderr: "ignore" });
  if ((await p.exited) !== 0 || !existsSync(join(out, "version.json")))
    await $`unzip -p ${extra} version.json > ${join(out, "version.json")}`.quiet();
}

async function compile(cp: string, jar: string, extraCp = ""): Promise<string> {
  const src = join(ROOT, "tools", "density");
  const out = join(ROOT, ".runs", "density", "classes");
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  // The -srg jar carries no version.json, but SharedConstants.tryDetectVersion (needed
  // before Bootstrap boots the registries) reads one from the classpath. The sibling
  // -extra jar has it; put just that file at the classes root.
  await extractVersion(jar.replace(/-srg\.jar$/, "-extra.jar"), out);
  const srcs = readdirSync(src).filter((f) => f.endsWith(".java")).map((f) => join(src, f));
  await $`${javac} -proc:none -cp ${extraCp ? `${cp}:${extraCp}` : cp} -d ${out} ${srcs}`.quiet();
  return out;
}

const { jar, libs } = await resolveVanilla();
// ASM (the compiler's bytecode emitter, CompiledRouter.java) rides on the compile/runtime
// classpath in every mode so the harness sources always compile the same way; stock timing
// and checksum code paths do not reference it. Cached by fetch.ts after one download.
const asm = fetchMod.asmJar ? await fetchMod.asmJar() : join(CACHE, "lib", "asm-9.7.1.jar");
const cp = classpath(jar, libs) + ":" + asm;
const classes = await compile(cp, jar);
log(`vanilla ${jar}`);
log(`jdk     ${java}`);

const core = process.env.MCHYPER_DENSITY_CORE ?? String(Math.max(0, (await import("node:os")).cpus().length - 1));
const taskset = (await $`which taskset`.quiet().nothrow().text()).trim();

try {
  await waitForQuietBox(log, !!a["no-wait"]);
  const workdir = join(ROOT, ".runs", "density");
  mkdirSync(workdir, { recursive: true }); // vanilla's logger drops logs/ in the cwd; keep it out of the repo
  const profFile = join(workdir, "profile.collapsed");
  let apLib = "";
  if (a.profile) {
    const ap = fetchMod.asyncProfiler ? await fetchMod.asyncProfiler() : null;
    if (!ap) throw new Error("--profile needs asyncProfiler() from tools/lib/fetch.ts");
    apLib = ap.lib;
    rmSync(profFile, { force: true });
  }
  const benchArgs = [
    `-Xmx${a.heap}`,
    ...(process.env.MCHYPER_NOPRUNE ? ["-Dmchyper.compiled.noprune=true"] : []),
    ...(process.env.MCHYPER_BISECT ? [`-Dmchyper.compiled.bisect=${process.env.MCHYPER_BISECT}`] : []),
    ...(process.env.MCHYPER_DEBUG_REJECTS ? ["-Dmchyper.compiled.debugrejects=true"] : []),
    ...(a.profile ? [`-agentpath:${apLib}=start,event=itimer,interval=1ms,sig,threads,file=${profFile},format=collapsed`] : []),
    "-cp", `${classes}:${cp}`, "mchyper.density.DensityBench",
    "--seed", a.seed!, "--size", a.size!, "--repeats", a.repeats!, "--warmup", a.warmup!,
    ...(a.nodes ? ["--nodes"] : []),
    ...(dumpPath ? ["--dump", dumpPath] : []),
    ...(a.compiled ? ["--compiled"] : []),
  ];
  log(a.nodes ? "listing router nodes" : `timing on core ${core}${taskset ? "" : " (no taskset on this box)"}`);
  const cmd = taskset ? [taskset, "-c", core, java, ...benchArgs] : [java, ...benchArgs];
  const proc = Bun.spawn(cmd, { cwd: workdir, stdout: "inherit", stderr: "inherit" });
  const code = await proc.exited;
  if (code !== 0) throw new Error(`DensityBench exited ${code}`);
  if (dumpPath && comparePath) {
    const cmp = Bun.spawn([process.execPath, join(ROOT, "tools", "density", "compare.ts"), dumpPath, comparePath, "--size", a.size!], {
      stdout: "inherit", stderr: "inherit",
    });
    const cmpCode = await cmp.exited;
    if (cmpCode !== 0) process.exitCode = cmpCode; // 1 = mismatches found, 2 = compare failed
  }
  if (a.profile) log(existsSync(profFile) ? `profile: ${profFile}` : `profile: no file written to ${profFile} (profiler stop?)`);
} finally {
  releaseBox();
}