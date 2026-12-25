#!/usr/bin/env bun
// Runs the plugin corpus one plugin (plus what it depends on) per server and groups what stops them by cause.
// Fetch the corpus with tools/plugin-corpus.ts. Two engines:
//   JAVA_HOME=<jdk 21> bun tools/plugin-replay.ts --java [name...]
//       The host code on the JDK, no server: about 8 s a plugin. For the edit loop on the server-side Java.
//   JAVA_HOME=<jdk 21> bun tools/plugin-replay.ts --server <mchyper-blood> [name...]
//       The built server, the real answer. A full sweep takes minutes: start it detached.
// `--failing <regex>` runs only the plugins whose last recorded cause matches; `--resume` only those this build
// has not run yet. Longest runs start first.
// Logs and results (merged by plugin) land in ~/.cache/mc-hyper/replay-{java,blood}.
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { availableParallelism, homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { linkTree } from "./lib/proc.ts";
import { freePort, Rcon } from "./lib/server.ts";

const args = process.argv.slice(2);
const option = (name: string, fallback: string) => {
  const at = args.indexOf(name);
  return at < 0 ? fallback : args.splice(at, 2)[1];
};
const java = args.includes("--java") && args.splice(args.indexOf("--java"), 1).length > 0;
const server = option("--server", "");
const failing = option("--failing", "");
// Skip what this very build already ran: how a sweep longer than one command's limit finishes.
const resume = args.includes("--resume") && args.splice(args.indexOf("--resume"), 1).length > 0;
// About three quarters of the cores; a JVM uses two, a server one.
const jobs = Number(option("--jobs", String(Math.max(1, Math.floor(availableParallelism() * (java ? 0.6 : 0.75))))));
if (!server && !java) throw new Error("name an engine: --java, or --server <mchyper-blood>");
const paper = process.env.MC_PAPER_1211_DIR ?? join(homedir(), ".mmt/mc-hyper/paper/1.21.1");
const corpus = join(homedir(), ".cache/mc-hyper/corpus");
const cache = join(homedir(), ".cache/mc-hyper");
const out = join(cache, java ? "replay-java" : "replay-blood");
mkdirSync(out, { recursive: true });
const resultsFile = join(out, "results.json");
const known: Record<string, Result> = existsSync(resultsFile) ? JSON.parse(readFileSync(resultsFile, "utf8")) : {};

/** The host compiled for the JDK, rebuilt only when its sources change. */
function hostClasses(): string {
  const source = join(import.meta.dir, "../blood-server/bukkit-host");
  const hash = new Bun.CryptoHasher("sha256");
  for (const f of readdirSync(source, { recursive: true, withFileTypes: true })
    .filter((e) => e.isFile()).map((e) => join(e.parentPath, e.name)).sort()) hash.update(f).update(readFileSync(f));
  const built = join(cache, "host-java", hash.digest("hex").slice(0, 16) + ".jar");
  if (!existsSync(built)) {
    rmSync(join(cache, "host-java"), { recursive: true, force: true });
    mkdirSync(join(cache, "host-java"), { recursive: true });
    const classes = join(cache, "host-java/classes");
    const p = Bun.spawnSync([process.execPath, join(source, "generate.ts"), "--java-classes", classes], { stdout: "ignore", stderr: "pipe" });
    if (p.exitCode !== 0) throw new Error(`the host does not compile:\n${p.stderr}`);
    // A jar, not a folder: the JDK's shared class archive refuses folders on the class path.
    const packed = Bun.spawnSync([join(process.env.JAVA_HOME ?? "", "bin/jar"), "cf", built, "-C", classes, "."]);
    if (packed.exitCode !== 0) throw new Error(`jar failed:\n${packed.stderr}`);
  }
  return built;
}
const jars = (dir: string) => readdirSync(dir, { recursive: true, encoding: "utf8" }).filter((f) => f.endsWith(".jar")).sort().map((f) => join(dir, f));
// The server jar before the libraries, so its own copies of library classes win, as Paperclip orders them.
const classpath = java ? [hostClasses(), ...jars(join(paper, "versions")), ...jars(join(paper, "libraries"))].join(":") : "";

type Plugin = { file: string; name: string; depends: string[] };
const read = (jar: string, entry: string) => Bun.spawnSync(["unzip", "-p", join(corpus, jar), entry]).stdout.toString();

/** `plugin.yml`'s name and hard dependencies, or Paper's `paper-plugin.yml`. */
function describe(file: string): Plugin | null {
  const paperYml = read(file, "paper-plugin.yml");
  const text = paperYml || read(file, "plugin.yml");
  if (!text) return null;
  const yml = Bun.YAML.parse(text) as any;
  const depends = paperYml
    ? Object.entries(yml.dependencies?.server ?? {}).filter(([, d]: any) => d?.required !== false).map(([n]) => n)
    : [yml.depend ?? []].flat();
  return { file, name: String(yml.name), depends: depends.map(String) };
}

const all = readdirSync(corpus).filter((f) => f.endsWith(".jar")).sort().flatMap((f) => describe(f) ?? []);
const byName = new Map(all.map((p) => [p.name, p]));
const needs = (p: Plugin, seen = new Map<string, Plugin>()) => {
  seen.set(p.name, p);
  for (const d of p.depends) {
    const found = byName.get(d);
    if (found && !seen.has(d)) needs(found, seen);
  }
  return [...seen.values()];
};

type Result = { plugin: string; outcome: "clean" | "errors" | "failed" | "no-server"; cause: string; seconds: number; build?: string };

/** One line that names why, with the parts that differ between plugins taken out. */
function cause(log: string, name: string): string {
  // Every boot logs that the console's native colour library cannot load; it stops nothing.
  // A wrapper exception says nothing: the line naming its cause follows it.
  const lines = log.split("\n").filter((l) => !/jansi|StatusConsoleListener|(InvocationTargetException|ExceptionInInitializerError)\s*$/.test(l));
  const find = (re: RegExp) => lines.map((l) => l.match(re)?.[0]).find(Boolean);
  return (
    find(/MC Hyper does not implement [\w.$<>]+/) ??
    find(/Unknown dependency [^"]*|missing dependenc[^"]*/i) ??
    find(/(NoSuchMethod|NoSuchField|MethodNotFound|FieldNotFound|ClassNotFound|UnsatisfiedLink|AbstractMethod|IncompatibleClassChange|VerifyError|UnsupportedOperation|NoClassDefFound)\w*(Error|Exception)?[^\n]{0,140}/) ??
    find(/\b[\w.$]+(Exception|Error)\b[^\n]{0,140}/) ??
    find(new RegExp(`plugin ${name.replace(/[^\w]/g, ".")} [^\n]{0,160}`)) ??
    "no line says why"
  ).replace(/0x[0-9a-f]+|@[0-9a-f]{4,}|\/tmp\/[^\s:]+/g, "_");
}

/** A fresh server folder holding the plugin and what it needs, dependencies first. */
function folder(p: Plugin) {
  const work = mkdtempSync(join(tmpdir(), "plugin-replay-"));
  const dir = join(work, "server");
  mkdirSync(join(dir, "plugins"), { recursive: true });
  for (const name of ["libraries", "versions"]) linkTree(join(paper, name), join(dir, name));
  const plugins = needs(p).reverse().map((each) => {
    copyFileSync(join(corpus, each.file), join(dir, "plugins", each.file));
    return join(dir, "plugins", each.file);
  });
  writeFileSync(join(dir, "eula.txt"), "eula=true\n");
  return { work, dir, plugins };
}

/** Reads one run's log: did it enable, and if not or with complaints, why. */
function judge(p: Plugin, log: string, up: boolean, started: number): Result {
  writeFileSync(join(out, p.file.replace(/\.jar$/, ".log")), log);
  const seconds = Math.round((performance.now() - started) / 1000);
  // A version may hold spaces (`1.7.2 [build 152]`).
  const enabled = new RegExp(`plugin ${p.name.replace(/[^\w]/g, ".")} v[^\\n]*?: enabled`).test(log);
  const stop = log.indexOf(`Disabling ${p.name}`);
  // A plugin that reports its own errors, or gives up and disables itself, did not enable cleanly.
  const booted = log.slice(0, stop < 0 ? log.length : stop);
  const complained = /\[(ERROR|SEVERE)\/|\[(error|severe)\/|Exception\b|Error:/.test(booted.replace(/^.*(jansi|StatusConsoleListener).*$/gm, ""));
  const outcome = !up ? "no-server" : !enabled ? "failed" : complained ? "errors" : "clean";
  return { plugin: p.name, outcome, cause: outcome === "clean" ? "" : cause(log, p.name), seconds };
}

async function onJava(p: Plugin): Promise<Result> {
  const { work, dir, plugins } = folder(p);
  writeFileSync(join(dir, "server.properties"), "online-mode=false\n");
  const started = performance.now();
  // blood-jvm does not verify bytecode, and the shadowed CraftBukkit classes would not pass: matched here.
  // The first run writes the loaded classes to an archive; the rest map it and start several seconds sooner.
  const child = Bun.spawn([join(process.env.JAVA_HOME ?? "", "bin/java"), `-XX:SharedArchiveFile=${classpath.split(":")[0]}.jsa`,
    "-XX:+AutoCreateSharedArchive", "-Xlog:cds=off", "-Xlog:dynamic=off", "-XX:+UnlockDiagnosticVMOptions", "-XX:-BytecodeVerificationRemote", "-XX:-BytecodeVerificationLocal", "-XX:ActiveProcessorCount=2", "-XX:TieredStopAtLevel=1",
    "-Xmx1g", "-cp", classpath, "mchyper.JavaHarness", join(dir, "plugins"), "true", ...plugins], { cwd: dir, stdout: "pipe", stderr: "pipe" });
  const limit = setTimeout(() => child.kill(9), 60_000);
  const [stdout, stderr] = await Promise.all([new Response(child.stdout).text(), new Response(child.stderr).text()]);
  await child.exited;
  clearTimeout(limit);
  rmSync(work, { recursive: true, force: true });
  return judge(p, stdout + stderr, true, started);
}

async function onBlood(p: Plugin, job: number): Promise<Result> {
  const { work, dir } = folder(p);
  const port = await freePort(25600 + job * 10, 25609 + job * 10);
  writeFileSync(join(dir, "server.properties"),
    `server-port=${port}\nserver-ip=127.0.0.1\nonline-mode=false\nenable-rcon=true\nrcon.port=${port + 1}\nrcon.password=mchyper\n`);
  const started = performance.now();
  const child = Bun.spawn([server, "--pack", dir], { cwd: dir, stdout: "pipe", stderr: "pipe" });
  let log = "";
  const ready = Promise.withResolvers<boolean>();
  const drain = async (stream: ReadableStream<Uint8Array>) => {
    for await (const chunk of stream) {
      log += new TextDecoder().decode(chunk);
      if (/^READY /m.test(log)) ready.resolve(true);
    }
  };
  const drained = Promise.all([drain(child.stdout), drain(child.stderr)]);
  // Bounds the boot and the stop alike.
  const limit = setTimeout(() => child.kill(9), 240_000);
  let up = false;
  try {
    up = await Promise.race([ready.promise, child.exited.then(() => false)]);
    if (up) {
      const rcon = await Rcon.connect(port + 1, "mchyper");
      // Each command is answered on a tick, so scheduled first-tick tasks have run before the stop.
      for (let i = 0; i < 20; i++) await Promise.race([rcon.cmd("list"), child.exited]);
      await Promise.race([rcon.cmd("stop"), child.exited]);
      await child.exited;
      rcon.close();
    }
  } catch {
    // The log says what happened.
  } finally {
    clearTimeout(limit);
    child.kill(9);
    await drained;
    rmSync(work, { recursive: true, force: true });
  }
  return judge(p, log, up, started);
}

const build = java ? classpath.split(":")[0] : `${server} ${statSync(server).mtimeMs}`;
const queue = all
  .filter((p) => !resume || known[p.name]?.build !== build)
  .filter((p) => (args.length ? args.includes(p.name) : !failing || new RegExp(failing).test(known[p.name]?.cause ?? "")))
  .sort((x, y) => (known[y.name]?.seconds ?? 999) - (known[x.name]?.seconds ?? 999));
if (!queue.length) console.log("nothing to run");
const results: Result[] = [];
const began = performance.now();
await Promise.all(Array.from({ length: jobs }, async (_, job) => {
  for (let p = queue.shift(); p; p = queue.shift()) {
    const r = java ? await onJava(p) : await onBlood(p, job);
    r.build = build;
    results.push(r);
    known[r.plugin] = r;
    writeFileSync(resultsFile, JSON.stringify(known, null, 1));
    console.log(`${r.outcome.padEnd(9)} ${String(r.seconds).padStart(3)} s  ${r.plugin}  ${r.cause}`);
  }
}));
results.sort((a, b) => a.plugin.localeCompare(b.plugin));
const count = (o: Result["outcome"]) => results.filter((r) => r.outcome === o).length;
console.log(`\n${results.length} plugins in ${Math.round((performance.now() - began) / 1000)} s: ${count("clean")} enable cleanly, ${count("errors")} enable with errors, ${count("failed")} do not enable, ${count("no-server")} stop the server starting`);
const causes = new Map<string, string[]>();
for (const r of results) if (r.cause) causes.set(r.cause, [...(causes.get(r.cause) ?? []), r.plugin]);
for (const [why, who] of [...causes].sort((a, b) => b[1].length - a[1].length)) console.log(`${String(who.length).padStart(3)}  ${why}  [${who.join(", ")}]`);
// What the JDK runs cleanly and the built server does not is the VM's or the server's, not the host's.
const javaFile = join(cache, "replay-java/results.json");
if (!java && existsSync(javaFile)) {
  const onJdk: Record<string, Result> = JSON.parse(readFileSync(javaFile, "utf8"));
  const ours = results.filter((r) => r.outcome !== "clean" && onJdk[r.plugin]?.outcome === "clean").map((r) => r.plugin);
  console.log(`\nclean on the JDK but not here (${ours.length}): ${ours.join(", ")}`);
}
