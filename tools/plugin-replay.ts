#!/usr/bin/env bun
// Boots the built server once per corpus plugin (with the plugins it depends on), several at a time, and
// groups what stops them by cause. Fetch the corpus with tools/plugin-corpus.ts.
//   JAVA_HOME=<jdk 21> bun tools/plugin-replay.ts --server <mchyper-blood> [--jobs 6] [name...]
// Takes minutes: start it detached. Full logs and results.json land in ~/.cache/mc-hyper/replay.
import { copyFileSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { linkTree } from "./lib/proc.ts";
import { freePort, Rcon } from "./lib/server.ts";

const args = process.argv.slice(2);
const option = (name: string, fallback: string) => {
  const at = args.indexOf(name);
  return at < 0 ? fallback : args.splice(at, 2)[1];
};
const server = option("--server", "");
const jobs = Number(option("--jobs", "6"));
if (!server) throw new Error("name the built server: --server <mchyper-blood>");
const paper = process.env.MC_PAPER_1211_DIR ?? join(homedir(), ".mmt/mc-hyper/paper/1.21.1");
const corpus = join(homedir(), ".cache/mc-hyper/corpus");
const out = join(homedir(), ".cache/mc-hyper/replay");
mkdirSync(out, { recursive: true });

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

type Result = { plugin: string; outcome: "clean" | "errors" | "failed" | "no-server"; cause: string; seconds: number };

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

async function boot(p: Plugin, job: number): Promise<Result> {
  const work = mkdtempSync(join(tmpdir(), "plugin-replay-"));
  const dir = join(work, "server");
  mkdirSync(join(dir, "plugins"), { recursive: true });
  for (const name of ["libraries", "versions"]) linkTree(join(paper, name), join(dir, name));
  for (const each of needs(p)) copyFileSync(join(corpus, each.file), join(dir, "plugins", each.file));
  writeFileSync(join(dir, "eula.txt"), "eula=true\n");
  // Each job probes its own ports: two picks in one process would name the same free one.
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
  const limit = setTimeout(() => child.kill(9), 90_000);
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
  writeFileSync(join(out, p.file.replace(/\.jar$/, ".log")), log);
  const seconds = Math.round((performance.now() - started) / 1000);
  const enabled = new RegExp(`plugin ${p.name.replace(/[^\w]/g, ".")} v\\S+: enabled`).test(log);
  const stop = log.indexOf(`Disabling ${p.name}`);
  // A plugin that reports its own errors, or gives up and disables itself, did not enable cleanly.
  const booted = log.slice(0, stop < 0 ? log.length : stop);
  const complained = /\[(ERROR|SEVERE)\/|\[(error|severe)\/|Exception\b|Error:/.test(booted.replace(/^.*(jansi|StatusConsoleListener).*$/gm, ""));
  const outcome = !up ? "no-server" : !enabled ? "failed" : complained ? "errors" : "clean";
  return { plugin: p.name, outcome, cause: outcome === "clean" ? "" : cause(log, p.name), seconds };
}

const queue = args.length ? all.filter((p) => args.includes(p.name)) : [...all];
const results: Result[] = [];
await Promise.all(Array.from({ length: jobs }, async (_, job) => {
  for (let p = queue.shift(); p; p = queue.shift()) {
    const r = await boot(p, job);
    results.push(r);
    console.log(`${r.outcome.padEnd(9)} ${String(r.seconds).padStart(3)} s  ${r.plugin}  ${r.cause}`);
  }
}));
results.sort((a, b) => a.plugin.localeCompare(b.plugin));
writeFileSync(join(out, args.length ? "results-some.json" : "results.json"), JSON.stringify(results, null, 1));
const count = (o: Result["outcome"]) => results.filter((r) => r.outcome === o).length;
console.log(`\n${results.length} plugins: ${count("clean")} enable cleanly, ${count("errors")} enable with errors, ${count("failed")} do not enable, ${count("no-server")} stop the server starting`);
const causes = new Map<string, string[]>();
for (const r of results) if (r.cause) causes.set(r.cause, [...(causes.get(r.cause) ?? []), r.plugin]);
for (const [why, who] of [...causes].sort((a, b) => b[1].length - a[1].length)) console.log(`${String(who.length).padStart(3)}  ${why}  [${who.join(", ")}]`);
