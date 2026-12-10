// Builds and tests the MC Hyper Java agent: `bun agent/build.ts [build|test]` → build/mc-hyper.jar (Java 8 bytecode, ASM shaded to mchyper.shaded.asm).
import { $ } from "bun";
import { copyFileSync, existsSync, mkdirSync, readdirSync, rmSync, statSync } from "node:fs";
import { createHash } from "node:crypto";
import { homedir } from "node:os";
import { join, relative } from "node:path";

const root = join(import.meta.dir, "..");
const agent = import.meta.dir;
const out = join(root, "build");
const deps = join(root, ".runs", "deps");
const jdks = join(homedir(), ".mmt", "jdks");

/** Pinned build inputs. asm + asm-tree are shaded and relocated into the jar, so Forge/Fabric/Paper's own ASM never meets ours; asm-commons only runs the relocation. */
const ASM = "9.11.1";
const maven = (a: string) => `https://repo1.maven.org/maven2/org/ow2/asm/${a}/${ASM}/${a}-${ASM}.jar`;
const DEPS: Record<string, { url: string; sha256: string }> = {
  asm: { url: maven("asm"), sha256: "ae4e6e10d59d0a1500317764b21881ad883f8550e33c66e6142f7032c6fb566c" },
  "asm-tree": { url: maven("asm-tree"), sha256: "2b15c3c1b288a9fad3bb2cd6d988ba9521554914ed1f2a2029141fa3f483154a" },
  "asm-commons": { url: maven("asm-commons"), sha256: "6a5095ec53726156a78b2cd2efd45bc4e877754eca7c234f61224a53d6bfa661" },
};

/** Temurin JDK home under ~/.mmt/jdks (mmt fetches them; Java 8 via `mmt start-check --minecraft 1.12.2 --loader forge`). */
export function jdk(feature: number): string {
  const home = join(jdks, `temurin-${feature}-linux-x64`);
  if (!existsSync(join(home, "bin", "java"))) throw new Error(`JDK ${feature} missing at ${home}`);
  return home;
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

async function build(): Promise<string> {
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
  const jar = join(out, "mc-hyper.jar");
  await // Builds and tests the MC Hyper Java agent: `bun agent/build.ts [build|test]` → build/mc-hyper.jar (Java 8 bytecode, ASM shaded to mchyper.shaded.asm).
import { $ } from "bun";
import { copyFileSync, existsSync, mkdirSync, readdirSync, rmSync, statSync } from "node:fs";
import { createHash } from "node:crypto";
import { homedir } from "node:os";
import { join, relative } from "node:path";

const root = join(import.meta.dir, "..");
const agent = import.meta.dir;
const out = join(root, "build");
const deps = join(root, ".runs", "deps");
const jdks = join(homedir(), ".mmt", "jdks");

/** Pinned build inputs. asm + asm-tree are shaded and relocated into the jar, so Forge/Fabric/Paper's own ASM never meets ours; asm-commons only runs the relocation. */
const ASM = "9.11.1";
const maven = (a: string) => `https://repo1.maven.org/maven2/org/ow2/asm/${a}/${ASM}/${a}-${ASM}.jar`;
const DEPS: Record<string, { url: string; sha256: string }> = {
  asm: { url: maven("asm"), sha256: "ae4e6e10d59d0a1500317764b21881ad883f8550e33c66e6142f7032c6fb566c" },
  "asm-tree": { url: maven("asm-tree"), sha256: "2b15c3c1b288a9fad3bb2cd6d988ba9521554914ed1f2a2029141fa3f483154a" },
  "asm-commons": { url: maven("asm-commons"), sha256: "6a5095ec53726156a78b2cd2efd45bc4e877754eca7c234f61224a53d6bfa661" },
};

/** Temurin JDK home under ~/.mmt/jdks (mmt fetches them; Java 8 via `mmt start-check --minecraft 1.12.2 --loader forge`). */
export function jdk(feature: number): string {
  const home = join(jdks, `temurin-${feature}-linux-x64`);
  if (!existsSync(join(home, "bin", "java"))) throw new Error(`JDK ${feature} missing at ${home}`);
  return home;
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

async function build(): Promise<string> {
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
  const jar = join(out, "mc-hyper.jar");
${java} -cp ${tools}:${asm}:${commons} Pack ${jar} ${classes} ${join(agent, "src", "main", "resources")} ${asm} ${tree}`;
  // The agent loads libmchyper.so from next to its jar by default, so -javaagent:build/mc-hyper.jar alone runs native.
  const lib = join(root, "target", "release", "libmchyper.so");
  if (existsSync(lib)) copyFileSync(lib, join(out, "libmchyper.so"));
  else console.log("no target/release/libmchyper.so (cargo build --release -p mchyper): the agent will run compression stock");
  return jar;
}

async function test(jar: string) {
  const tests = join(out, "agent-test-classes");
  fresh(tests);
  await $`${join(jdk(17), "bin", "javac")} --release 8 -Xlint:-options -encoding UTF-8 -nowarn -d ${tests} -cp ${jar} ${javaFiles(join(agent, "src", "test", "java"))}`;
  // Every JVM runs the suite on the JDK-zlib reference backend, and on libmchyper.so when it is built (cargo build --release -p mchyper).
  const lib = join(root, "target", "release", "libmchyper.so");
  const backends = existsSync(lib) ? [[], [`-Dmchyper.native=${lib}`]] : [[]];
  if (!existsSync(lib)) console.log(`no ${relative(root, lib)}: native backend not tested`);
  let failed = 0;
  for (const f of [8, 17, 21, 25]) {
    for (const extra of backends) {
      const r = await $`${join(jdk(f), "bin", "java")} ${extra} -cp ${tests}:${jar} mchyper.test.Tests ${tests}`.nothrow();
      if (r.exitCode !== 0) failed++;
    }
  }
  if (failed) {
    console.error(`agent tests failed on ${failed} JVM(s)`);
    process.exit(1);
  }
}

const cmd = process.argv[2] ?? "build";
if (cmd !== "build" && cmd !== "test") throw new Error(`unknown command ${cmd}: build | test`);
const jar = await build();
console.log(`built ${relative(root, jar)} (${statSync(jar).size} bytes)`);
if (cmd === "test") await test(jar);
