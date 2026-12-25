// Builds and tests the MC Hyper Java agent: `bun agent/build.ts [build|test|bench|families]` → build/mc-hyper.jar, the one-file drop-in (loader entry points around the engine jar, which holds the agent, shaded ASM and the Blood library).
import { $ } from "bun";
import { copyFileSync, cpSync, existsSync, mkdirSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { cpus, homedir, loadavg } from "node:os";
import { dirname, join, relative, resolve } from "node:path";
import { jdk as javaBin } from "../tools/lib/fetch.ts";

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

async function dep(name: string): Promise<string> {
  const d = DEPS[name];
  mkdirSync(deps, { recursive: true });
  const file = join(deps, d.url.split("/").pop()!);
  if (!existsSync(file)) {
    const res = await fetch(d.url);
    if (!res.ok) throw new Error(`${d.url}: HTTP ${res.status}`);
    await Bun.write(file, await res.arrayBuffer());
  }
  const sum = createHash("sha256").update(new Uint8Array(await Bun.file(file).arrayBuffer())).digest("hex");
  if (sum !== d.sha256) throw new Error(`${file}: sha256 ${sum} != pinned ${d.sha256}; delete it and rebuild`);
  return file;
}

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

/** The Blood engine library (blood-dropin/), compiled for x86-64-v3 Linux. It goes inside the jar, so the drop-in is one file. */
async function engine(): Promise<string> {
  const lib = join(out, "libmchyper.so");
  const blood = Bun.which("blood") ?? join(homedir(), ".blood", "bin", "blood");
  await $`${blood} --db ${join(homedir(), ".cache", "mc-hyper", "dropin-db")} build dropin --release --emit cdylib -o ${lib}`.cwd(join(root, "blood-dropin"));
  return lib;
}

async function build(): Promise<string> {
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
  const lib = await engine();
  await $`${java} -cp ${tools}:${asm}:${commons} Pack ${jar} ${classes} ${join(agent, "src", "main", "resources")} ${lib} ${asm} ${tree}`;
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
  await $`${javac} --release 17 -encoding UTF-8 -nowarn -d ${classes} -cp ${classes}:${stubs} ${["Attach", "FabricStart", "ModLauncherStart"].map((c) => join(src, "launch", "mchyper", "launch", `${c}.java`))}`;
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
async function bench(libraries: string, region: string, families: boolean) {
  const jars = [...new Bun.Glob("**/*.jar").scanSync({ cwd: libraries, absolute: true, followSymlinks: true })];
  const game = jars.find((j) => /-srg\.jar$/.test(j));
  if (!game) throw new Error(`no server-*-srg.jar under ${libraries}`);
  const classes = join(out, "bench-classes");
  fresh(classes);
  const cp = [classes, join(out, "agent-classes"), game, ...jars.filter((j) => !j.includes("/net/minecraft/"))].join(":");
  await $`${join(jdk(21), "bin", "javac")} -nowarn -d ${classes} -cp ${cp} ${javaFiles(join(agent, "bench"))}`.quiet();
  const java = join(jdk(21), "bin", "java"), lib = join(out, "libmchyper.so");
  if (families) return storage(java, game, jars, classes, region);
  const open = "--add-exports=java.base/sun.nio.ch=ALL-UNNAMED"; // Native reads direct buffer addresses
  console.log(`machine load ${loadavg()[0].toFixed(1)} on ${cpus().length} threads (each pair is interleaved: compare ratios, not times)`);
  await $`${java} ${open} -cp ${cp} NoiseBench ${lib}`.cwd(out); // the game's logger writes logs/ where it runs
  await $`${java} ${open} -cp ${cp} ZipBench ${lib} ${resolve(region)}`.cwd(out);
}

/** The storage family through the game's own code: plain Java, then the same with the drop-in added, alternating. Exits 1 when content differs. */
async function storage(java: string, game: string, jars: string[], classes: string, region: string) {
  console.log(`machine load ${loadavg()[0].toFixed(1)} on ${cpus().length} threads (compare ratios, not times)`);
  const game1 = [classes, game, ...jars.filter((j) => !j.includes("/net/minecraft/"))].join(":");
  const rows: Record<string, { chunks: number; load: number; save: number; digest: string; bytes: number }[]> = { stock: [], dropin: [] };
  for (let round = 0; round < 2; round++) for (const side of ["stock", "dropin"]) {
    const agentArg = side === "dropin" ? [`-javaagent:${join(out, "mc-hyper.jar")}=out=${join(out, "bench-out")}`] : [];
    const text = await $`${java} -Xmx2G ${agentArg} -cp ${game1} StorageBench ${resolve(region)}`.cwd(out).quiet().text();
    const m = /RESULT (\d+) (\d+) (\d+) (\S+) (\d+)/.exec(text);
    if (!m) throw new Error(`${side}: no result\n${text.slice(-1500)}`);
    rows[side].push({ chunks: +m[1], load: +m[2], save: +m[3], digest: m[4], bytes: +m[5] });
  }
  const digests = new Set([...rows.stock, ...rows.dropin].map((r) => r.digest));
  const same = digests.size === 1 && !digests.has("CONTENT-CHANGED");
  const best = (side: string, k: "load" | "save") => Math.min(...rows[side].map((r) => r[k])) / 1000;
  const applied = JSON.parse(await Bun.file(join(out, "bench-out", "manifest.json")).text());
  console.log(`family          plain Java   with drop-in   speed-up   (${rows.stock[0].chunks} real chunks, us per chunk, best of 2 alternating runs)`);
  for (const [name, k] of [["chunk load", "load"], ["chunk save", "save"]] as const)
    console.log(`${name.padEnd(14)} ${best("stock", k).toFixed(0).padStart(8)} us ${best("dropin", k).toFixed(0).padStart(11)} us ${(best("stock", k) / best("dropin", k)).toFixed(2).padStart(9)}x`);
  console.log(`content after 6 rewrites: ${same ? "identical" : "DIFFERENT"}; file ${rows.stock[0].bytes} -> ${rows.dropin[0].bytes} bytes; patched calls ${JSON.stringify(applied.shadow.filter((x: { id: string }) => x.id.startsWith("chunk-")))}`);
  if (!same) process.exit(1);
}

const cmd = process.argv[2] ?? "build";
if (!["build", "test", "bench", "families"].includes(cmd)) throw new Error(`unknown command ${cmd}: build | test | bench LIBRARIES REGION | families LIBRARIES REGION`);
if ((cmd === "bench" || cmd === "families") && process.argv.length < 5) throw new Error(cmd + " needs LIBRARIES (an installed server's libraries folder) and REGION (a .mca file)");
const jar = await build();
console.log(`built ${relative(root, jar)} (${statSync(jar).size} bytes)`);
if (cmd === "test") await test(jar);
if (cmd === "bench" || cmd === "families") await bench(process.argv[3], process.argv[4], cmd === "families");
