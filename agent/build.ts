// Builds and tests the MC Hyper Java agent: `bun agent/build.ts [build|test|bench|families|client|tune]` → build/mc-hyper.jar, the one-file drop-in (loader entry points around the engine jar, which holds the agent, shaded ASM and the Blood library).
import { $ } from "bun";
import { copyFileSync, cpSync, existsSync, mkdirSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { cpus, homedir, loadavg } from "node:os";
import { dirname, join, relative, resolve } from "node:path";
import { CACHE, download, jdk as javaBin, pinnedFile } from "../tools/lib/fetch.ts";

const root = join(import.meta.dir, "..");
const agent = import.meta.dir;
const out = join(root, "build");
const deps = join(root, ".runs", "deps");

/** Pinned build inputs. asm + asm-tree are shaded and relocated into the jar, so Forge/Fabric/Paper's own ASM never meets ours; asm-commons only runs the relocation. */
const ASM = "9.11.1";
const maven = (a: string) => `https://repo1.maven.org/maven2/org/ow2/asm/${a}/${ASM}/${a}-${ASM}.jar`;
const DEPS: Record<string, { url: string; sha256: string }> = {
  asm: { url: maven("asm"), sha256: "ae4e6e10d59d0a1500317764b21881ad883f8550e33c66e6142f7032c6fb566c" },
  "asm-tree": { url: maven("asm-tree"), sha256: "2b15c3c1b288a9fad3bb2cd6d988ba9521554914ed1f2a2029141fa3f483154a" },
  "asm-commons": { url: maven("asm-commons"), sha256: "6a5095ec53726156a78b2cd2efd45bc4e877754eca7c234f61224a53d6bfa661" },
};

/** Temurin JDK home (the folder holding bin/java): tools/lib/fetch.ts finds it under ~/.mmt/jdks or downloads it. */
export function jdk(feature: number): string {
  return dirname(dirname(javaBin(feature)));
}

const dep = (name: string) => download(DEPS[name].url, join(deps, DEPS[name].url.split("/").pop()!), DEPS[name]);

function javaFiles(dir: string): string[] {
  const found: string[] = [];
  for (const e of readdirSync(dir)) {
    const p = join(dir, e);
    if (statSync(p).isDirectory()) found.push(...javaFiles(p));
    else if (e.endsWith(".java")) found.push(p);
  }
  return found;
}

function fresh(dir: string) {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
}

const WINDOWS_LIBS = ["msvcrt", "vcruntime", "ucrt", "oldnames", "legacy_stdio_definitions", "legacy_stdio_wide_specifiers", "kernel32", "bcrypt", "ws2_32", "synchronization"];
/**
 * The folder of import libraries lld-link needs to make a Windows DLL on Linux: Microsoft's C runtime and Windows' own, fetched
 * from Microsoft by xwin once a machine (a minute; 10 MB of its 1.7 GB is kept). On Windows itself the MSVC environment provides LIB.
 */
async function windowsLibs(): Promise<string> {
  const dir = join(CACHE, "windows-libs");
  if (existsSync(dir)) return dir;
  const work = `${dir}.part-${process.pid}`, kept = join(work, "kept");
  fresh(kept);
  try {
    console.error("[fetch] Windows import libraries, once for this machine");
    await $`tar -xzf ${await pinnedFile("xwin-0.10.0-x86_64-linux.tar.gz")} -C ${work} --strip-components=1`;
    await $`./xwin --accept-license --arch x86_64 --cache-dir cache splat --output sdk`.cwd(work).quiet();
    for (const from of ["crt/lib/x86_64", "sdk/lib/um/x86_64", "sdk/lib/ucrt/x86_64"].map((d) => join(work, "sdk", d)))
      for (const f of readdirSync(from)) { const n = WINDOWS_LIBS.find((l) => f.toLowerCase() === `${l}.lib`); if (n) copyFileSync(join(from, f), join(kept, `${n}.lib`)); }
    const missing = WINDOWS_LIBS.filter((n) => !existsSync(join(kept, `${n}.lib`)));
    if (missing.length) throw new Error(`xwin brought no ${missing.join(", ")}`);
    if (!existsSync(dir)) renameSync(kept, dir);
  } finally { rmSync(work, { recursive: true, force: true }); }
  return dir;
}

/** Which way every branch of the Blood engine goes in the game's own benches: the build lays its code out by it. Made by `tune`; a function changed since is built without. */
const TUNED = join(root, "blood-dropin", "engine.profdata");

/** The Blood engine library (blood-dropin/) for x86-64-v3 Linux and Windows. Both go inside the jar, so the drop-in is one file. `counting`: a Linux library that counts its branches into that folder. */
async function engine(counting?: string): Promise<{ linux: string; windows: string }> {
  const linux = join(out, "libmchyper.so"), windows = join(out, "mchyper.dll");
  const blood = Bun.which("blood") ?? join(homedir(), ".blood", "bin", "blood");
  const onWindows = process.platform === "win32";
  const env = onWindows ? process.env : { ...process.env, LIB: await windowsLibs() };
  const src = join(root, "blood-dropin");
  await $`${blood} pkg fetch`.cwd(root).quiet(); // the disk cleaner may have taken the shared package cache
  await Promise.all([
    $`${blood} --db ${join(root, ".runs", "dropin-db")} build dropin --release --emit cdylib --pgo ${counting ? `generate=${counting}` : `use=${TUNED}`} -o ${linux}`.cwd(src),
    $`${blood} --db ${join(root, ".runs", "dropin-win-db")} build dropin --release --emit cdylib ${counting ? [] : ["--pgo", `use=${TUNED}`]} --target x86_64-pc-windows-msvc -o ${windows}`.env(env).cwd(src),
  ]);
  return { linux, windows };
}

async function build(counting?: string): Promise<string> {
  mkdirSync(out, { recursive: true });
  const asm = await dep("asm"), tree = await dep("asm-tree"), commons = await dep("asm-commons");
  const javac = join(jdk(17), "bin", "javac"), java = join(jdk(17), "bin", "java");
  const classes = join(out, "agent-classes"), tools = join(out, "agent-tools");
  fresh(classes);
  fresh(tools);
  // Java 8 bytecode so one jar loads on 1.12.2 (Java 8) through 26.x (Java 25).
  await $`${javac} --release 8 -Xlint:-options -encoding UTF-8 -nowarn -d ${classes} -cp ${asm}:${tree} ${javaFiles(join(agent, "src", "main", "java"))}`;
  // The module-aware transformer only loads on Java 9+.
  await $`${javac} --release 9 -encoding UTF-8 -nowarn -d ${classes} -cp ${classes}:${asm}:${tree} ${javaFiles(join(agent, "src", "java9"))}`;
  await $`${javac} -encoding UTF-8 -d ${tools} -cp ${asm}:${commons} ${join(agent, "tools", "Pack.java")}`;
  const jar = join(out, "mc-hyper-engine.jar");
  const lib = await engine(counting);
  // Classes that must live in the game's own packages: compiled against stubs, packed as data, defined beside the game's by bridge/Wire.
  const resources = join(out, "agent-resources"), gameStubs = join(out, "game-stubs"), game = join(out, "game-classes");
  for (const d of [resources, gameStubs, game]) fresh(d);
  cpSync(join(agent, "src", "main", "resources"), resources, { recursive: true });
  await $`${javac} --release 9 -nowarn -d ${gameStubs} ${javaFiles(join(agent, "src", "game-stubs"))}`.quiet();
  await $`${javac} --release 9 -encoding UTF-8 -nowarn -d ${game} -cp ${gameStubs}:${classes} ${javaFiles(join(agent, "src", "game"))}`.quiet();
  mkdirSync(join(resources, "mchyper", "game"), { recursive: true });
  const beside = [...new Bun.Glob("**/*.class").scanSync({ cwd: game })].sort();
  for (const f of beside) copyFileSync(join(game, f), join(resources, "mchyper", "game", f.split("/").pop()!.replace(".class", ".bin")));
  writeFileSync(join(resources, "mchyper", "game", "index.txt"), beside.map((f) => f.split("/").pop()!.replace(".class", "\n")).join("")); // GameClasses defines a class with every one inside it
  await $`${java} -cp ${tools}:${asm}:${commons} Pack ${jar} ${classes} ${resources} ${lib.linux} ${lib.windows} ${asm} ${tree}`;
  await dropin(jar);
  return jar;
}

/** build/mc-hyper.jar, the one file a player adds: loader entry points and agent manifest around the nested engine jar. */
async function dropin(engineJar: string): Promise<string> {
  const stubs = join(out, "launch-stubs"), classes = join(out, "launch-classes"), src = join(agent, "src");
  fresh(stubs);
  fresh(classes);
  const javac = join(jdk(17), "bin", "javac");
  await $`${javac} --release 8 -Xlint:-options -nowarn -d ${stubs} ${javaFiles(join(src, "stubs"))}`;
  // Boot runs on Java 8 as a -javaagent; the doors that start themselves need Java 16's Unix sockets.
  await $`${javac} --release 8 -Xlint:-options -encoding UTF-8 -nowarn -d ${classes} -cp ${stubs} ${join(src, "launch", "mchyper", "launch", "Boot.java")}`;
  await $`${javac} --release 17 -encoding UTF-8 -nowarn -d ${classes} -cp ${classes}:${stubs} ${["Attach", "AttachFrom", "FabricStart", "ModLauncherStart"].map((c) => join(src, "launch", "mchyper", "launch", `${c}.java`))}`;
  cpSync(join(src, "launch-resources"), classes, { recursive: true });
  copyFileSync(engineJar, join(classes, "mc-hyper-engine.jar"));
  const mf = join(out, "mc-hyper.mf");
  writeFileSync(mf, [
    "Premain-Class: mchyper.launch.Boot", "Agent-Class: mchyper.launch.Boot", "Can-Retransform-Classes: true",
    "Automatic-Module-Name: mchyper.launch", "Implementation-Title: mc-hyper", "",
  ].join("\n"));
  const jar = join(out, "mc-hyper.jar");
  await $`${join(jdk(17), "bin", "jar")} --create --file ${jar} --manifest ${mf} --date=2026-01-01T00:00:00Z -C ${classes} .`;
  return jar;
}

/** Writes TUNED: every server family's bench once over a library that counts, then the counts in one file. Needs LLVM 19's profile runtime and tools (Debian: libclang-rt-19-dev, llvm-19). */
async function tune(libraries: string, region: string) {
  const counts = join(out, "tune");
  fresh(counts);
  await build(counts);
  await bench(libraries, region, [], true);
  // --sparse leaves out what never ran: the client's kernels are not cold, only not in these benches
  await $`llvm-profdata-19 merge --sparse -o ${TUNED} ${readdirSync(counts).map((f) => join(counts, f))}`;
  console.log(`wrote ${relative(root, TUNED)} (${statSync(TUNED).size} bytes)`);
}

async function test(jar: string) {
  const tests = join(out, "agent-test-classes");
  fresh(tests);
  await $`${join(jdk(17), "bin", "javac")} --release 8 -Xlint:-options -encoding UTF-8 -nowarn -d ${tests} -cp ${jar}:${join(out, "agent-classes")} ${javaFiles(join(agent, "src", "test", "java"))}`;
  // The tracking worlds are Java 17 class files, as the game's are: their entries are nestmates of the sweep class, so the
  // accessors (hidden nestmates) read private fields as they do in the game. Only Java 15+ runs load them (by name).
  const fixture = join(agent, "src", "test", "java", "mchyper", "test", "fixture");
  await $`${join(jdk(17), "bin", "javac")} --release 17 -encoding UTF-8 -nowarn -d ${tests} -cp ${tests}:${jar} ${join(fixture, "TrackWorld.java")} ${join(fixture, "TrackHookWorld.java")} ${join(fixture, "TrackDecoy.java")}`;
  // A real modded tracker class captured from a running server (see Tests.moddedTracker): kept as bytes, not compiled.
  for (const bin of ["atm10-tracked-entity.bin", "atm10-vec3.bin"]) copyFileSync(join(fixture, bin), join(tests, "mchyper", "test", "fixture", bin));
  // A test agent (mchyper.test.TestAgent) hands Instrumentation to tracking pass 2, which retransforms the fixture entity class.
  const testAgent = join(out, "test-agent.jar");
  writeFileSync(join(out, "test-agent.mf"), "Premain-Class: mchyper.test.TestAgent\nCan-Retransform-Classes: true\n");
  await $`${join(jdk(17), "bin", "jar")} cfm ${testAgent} ${join(out, "test-agent.mf")} -C ${tests} mchyper/test/TestAgent.class`;
  // Every JVM runs the suite on the JDK-zlib reference backend and on the Blood library.
  const lib = join(out, "libmchyper.so");
  let failed = 0;
  const runs = [8, 17, 21, 25].flatMap((f) => [[], [`-Dmchyper.native=${lib}`, ...(f > 8 ? ["--add-exports=java.base/sun.nio.ch=ALL-UNNAMED"] : [])]].map((extra) => ({ f, extra })));
  await Promise.all(runs.map(async ({ f, extra }) => {
    const r = await $`${join(jdk(f), "bin", "java")} ${extra} -javaagent:${testAgent} -cp ${tests}:${jar} mchyper.test.TestMain ${tests}`.nothrow().quiet();
    console.log(`Java ${f} ${extra.length ? "Blood" : "reference"}: ${r.exitCode === 0 ? "ok" : "FAILED"}\n${r.stdout.toString().trim().split("\n").slice(r.exitCode === 0 ? -1 : -25).join("\n")}${r.exitCode === 0 ? "" : "\n" + r.stderr.toString().slice(-2000)}`);
    if (r.exitCode !== 0) failed++;
  }));
  if (failed) {
    console.error(`agent tests failed on ${failed} JVM(s)`);
    process.exit(1);
  }
}

/** Times the Blood kernels against the real game's own classes. LIBRARIES is an installed NeoForge server's libraries folder, REGION a saved .mca. */
async function bench(libraries: string, region: string, only?: string[], counting = false) {
  const jars = [...new Bun.Glob("**/*.jar").scanSync({ cwd: libraries, absolute: true, followSymlinks: true })];
  const game = jars.find((j) => /-srg\.jar$/.test(j));
  if (!game) throw new Error(`no server-*-srg.jar under ${libraries}`);
  const classes = join(out, "bench-classes");
  fresh(classes);
  const cp = [classes, join(out, "agent-classes"), game, ...jars.filter((j) => !j.includes("/net/minecraft/"))].join(":");
  await $`${join(jdk(21), "bin", "javac")} -nowarn -d ${classes} -cp ${cp} ${javaFiles(join(agent, "bench"))}`.quiet();
  const java = join(jdk(21), "bin", "java"), lib = join(out, "libmchyper.so");
  if (only) {
    // -extra.jar holds the game's data and language files, which Bootstrap reads.
    const base = [classes, game, game.replace(/-srg\.jar$/, "-extra.jar"), ...jars.filter((j) => !j.includes("/net/minecraft/"))].join(":");
    // The packet path includes a NeoForge handler, and movement asks NeoForge's level for entity parts: both run on NeoForge's build of the game.
    const patched = jars.find((j) => /neoforge-[^/]*-server\.jar$/.test(j));
<<<<<<< HEAD
    const neoforge = ["WireFamily", "MovementFamily", "SurroundingsFamily", "NearFamily", "PackFamily", "PathFamily", "SpreadFamily", "TickFamily", "BrainFamily"];
    return families(java, (name) => (neoforge.includes(name) && patched ? patched + ":" : "") + base, join(agent, "bench"), libraries, region, only, counting);
=======
    const neoforge = ["WireFamily", "MovementFamily", "SurroundingsFamily", "NearFamily", "PackFamily", "SaveFamily", "PathFamily", "TickFamily", "BrainFamily"];
    return families(java, (name) => (neoforge.includes(name) && patched ? patched + ":" : "") + base, join(agent, "bench"), libraries, region, only);
>>>>>>> 8e8c54cdc5489bac03f2a8e33920860e275b9c8b
  }
  const open = "--add-exports=java.base/sun.nio.ch=ALL-UNNAMED"; // Native reads direct buffer addresses
  console.log(`machine load ${loadavg()[0].toFixed(1)} on ${cpus().length} threads (each pair is interleaved: compare ratios, not times)`);
  await $`${java} ${open} -cp ${cp} NoiseBench ${lib}`.cwd(out); // the game's logger writes logs/ where it runs
  await $`${java} ${open} -cp ${cp} ZipBench ${lib} ${resolve(region)}`.cwd(out);
}

/**
 * The same for the client: every agent/bench-client/*Family.java on NeoForge's build of the client. CLIENT is a folder with an installed client's libraries
 * (the game's own among them) and Sodium's jar, in any layout. When agent/client.ts kept every class of a start there (`--options dump=all`), those are used:
 * the code as the client ran it, with Sodium's mixins in the game's classes.
 */
async function client(folder: string, region: string, only: string[]) {
  // not the game as Mojang ships it (versions/), whose classes have names like `com`, nor what a start copied (runs/)
  const all = [...new Bun.Glob("**/*.jar").scanSync({ cwd: folder, absolute: true, followSymlinks: true })].filter((j) => !/^(versions|runs)\//.test(relative(resolve(folder), j)));
  const one = (what: string, r: RegExp) => all.find((j) => r.test(j)) ?? (() => { throw new Error(`no ${what} under ${folder}`); })();
  const patched = one("neoforge-*-client.jar", /neoforge-[^/]*-client\.jar$/), game = one("client-*-srg.jar", /client-[^/]*-srg\.jar$/), extra = one("client-*-extra.jar", /client-[^/]*-extra\.jar$/);
  const inner = join(out, "client-mods");
  fresh(inner);
  for (const mod of all.filter((j) => /\/sodium-neoforge[^/]*\.jar$/.test(j))) await $`unzip -o -q -j ${mod} ${"META-INF/jarjar/*.jar"} -d ${inner}`;
  const classes = join(out, "bench-client-classes");
  fresh(classes);
  const mods = readdirSync(inner).map((f) => join(inner, f));
  if (!mods.length) throw new Error(`no sodium-neoforge jar under ${folder}`);
  const woven = join(resolve(folder), "runs", "dropin", "mc-hyper", "classes"), whole = existsSync(join(woven, "net/minecraft/server/Bootstrap.class"));
  if (!whole && only.includes("MeshFamily")) throw new Error(`MeshFamily needs the woven classes: bun agent/client.ts ${folder} dropin --options dump=all`);
  const cp = [classes, ...(whole ? [woven] : []), patched, game, extra, ...mods, ...all.filter((j) => !j.includes("/net/minecraft/") && !/-named\.jar$|\/client\.jar$|\/sodium-neoforge[^/]*$/.test(j))].join(":");
  const shared = ["Meter", "TrackingFamily", "LightingFamily", "MovementFamily"].map((f) => join(agent, "bench", f + ".java"));
  await $`${join(jdk(21), "bin", "javac")} -nowarn -d ${classes} -cp ${cp} ${shared} ${javaFiles(join(agent, "bench-client")).filter((f) => whole || !f.endsWith("/MeshFamily.java"))}`.quiet().catch((e) => { throw new Error(e.stderr.toString()); });
  return families(join(jdk(21), "bin", "java"), (name) => (name === "MeshFamily" && !whole ? "" : cp), join(agent, "bench-client"), folder, region, only);
}

/**
 * Every *Family.java in a folder of benches (or only those named), run as plain Java and with the drop-in jar, alternating. Each runs the game's own
 * code on fixed real inputs and prints `RESULT <family.part> <units> <CPU ns per unit> <wall ns per unit> <digest of everything the game would see> <heap bytes per unit>`.
 * Exits 1 when a digest differs or a patched family is not faster.
 */
async function families(java: string, classpath: (name: string) => string, benches: string, libraries: string, region: string, only: string[], counting = false) {
  const names = readdirSync(benches).filter((f) => f.endsWith("Family.java")).map((f) => f.slice(0, -5))
    .filter((n) => (!only.length || only.includes(n)) && classpath(n));
  if (!names.length) throw new Error(`no family matches ${only.join(", ")}`);
  console.log(`machine load ${loadavg()[0].toFixed(1)} on ${cpus().length} threads (times are CPU time of the working thread; the wall ratio also counts waiting for a core)`);
  console.log(`${"family".padEnd(36)} ${"plain Java".padStart(13)} ${"drop-in".padStart(13)} ${"speed-up".padStart(9)} ${"wall".padStart(7)}  outcome`);
  let bad = 0;
  // Three families at a time; within one, plain Java and the drop-in alternate under the same load.
  const queue = [...names];
  const work = async (name: string) => {
    const got = new Map<string, { units: number; stock: number; dropin: number; wall: { stock: number; dropin: number }; alloc: { stock: number; dropin: number }; digests: Set<string> }>();
    for (let round = 0; round < (counting ? 1 : 2); round++) for (const side of counting ? ["dropin"] as const : ["stock", "dropin"] as const) {
      const agentArg = side === "dropin" ? [`-javaagent:${join(out, "mc-hyper.jar")}=out=${join(out, "bench-out", name)}`] : [];
      const r = await $`${java} -Xmx3G ${agentArg} -cp ${classpath(name)} ${name} ${resolve(libraries)} ${resolve(region)}`.cwd(out).quiet().nothrow();
      const rows = [...r.stdout.toString().matchAll(/^RESULT (\S+) (\d+) (\d+) (\d+) (\S+) (\d+)$/gm)];
      if (r.exitCode !== 0 || !rows.length) throw new Error(`${name} ${side}: exit ${r.exitCode}\n${(r.stdout.toString() + r.stderr.toString()).slice(-2500)}`);
      if (round === 0) for (const [, w] of r.stdout.toString().matchAll(/^WIRE (.*)$/gm)) console.log(`  ${name} ${side}: average frame ${w} packet bytes`);
      for (const [, id, units, ns, wall, digest, alloc] of rows) {
        const g = got.get(id) ?? { units: +units, stock: Infinity, dropin: Infinity, wall: { stock: Infinity, dropin: Infinity }, alloc: { stock: Infinity, dropin: Infinity }, digests: new Set<string>() };
        g[side] = Math.min(g[side], +ns);
        g.wall[side] = Math.min(g.wall[side], +wall);
        g.alloc[side] = Math.min(g.alloc[side], +alloc);
        g.digests.add(digest);
        got.set(id, g);
      }
    }
    if (counting) { console.log(`counted ${[...got.keys()].join(", ")}`); return; }
    for (const [id, g] of got) {
      const same = g.digests.size === 1, faster = g.dropin < g.stock;
      if (!same || !faster) bad++;
      console.log(`${id.padEnd(36)} ${(g.stock / 1000).toFixed(1).padStart(10)} us ${(g.dropin / 1000).toFixed(1).padStart(10)} us ${(g.stock / g.dropin).toFixed(2).padStart(8)}x ${(g.wall.stock / g.wall.dropin).toFixed(2).padStart(6)}x  ${same ? "identical" : "DIFFERENT"}${faster ? "" : ", NOT FASTER"} (${g.units} units, ${g.alloc.stock} -> ${g.alloc.dropin} B allocated/unit)`);
    }
  };
  await Promise.all([0, 1, 2].map(async () => { for (let n; (n = queue.shift()); ) await work(n); }));
  if (bad) process.exit(1);
}

const cmd = process.argv[2] ?? "build";
if (!["build", "test", "bench", "families", "client", "tune"].includes(cmd)) throw new Error(`unknown command ${cmd}: build | test | bench LIBRARIES REGION | families LIBRARIES REGION [NAME...] | client CLIENT REGION [NAME...] | tune LIBRARIES REGION`);
if ((cmd === "bench" || cmd === "families" || cmd === "tune") && process.argv.length < 5) throw new Error(cmd + " needs LIBRARIES (an installed server's libraries folder) and REGION (a .mca file)");
if (cmd === "tune") await tune(process.argv[3], process.argv[4]);
const jar = await build();
console.log(`built ${relative(root, jar)} (${statSync(jar).size} bytes)`);
if (cmd === "test") await test(jar);
if (cmd === "client") {
  if (process.argv.length < 5) throw new Error("client needs CLIENT (a folder with the client's libraries and Sodium) and REGION (a .mca file)");
  await client(process.argv[3], process.argv[4], process.argv.slice(5));
}
if (cmd === "bench" || cmd === "families") await bench(process.argv[3], process.argv[4], cmd === "families" ? process.argv.slice(5) : undefined);
