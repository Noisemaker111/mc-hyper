/**
 * `bun tools/jvm-record.ts [target]` — boot a real server on real HotSpot and record every native it calls.
 *
 * A JVMTI agent (tools/lib/jvm-record-agent.c) names each native as HotSpot binds it and has runtime-hook
 * (https://github.com/Noisemaker111/runtime-hook) hook it before its first call. The result is
 * docs/jvm-trace/<target>.json: the natives in the order they were first called, how often, and what the
 * first calls passed and returned. `bun tools/jvm-gaps.ts` reads it, and runs here when recording ends.
 *
 * Targets: vanilla-1.21.1 (default), fabric-1.21.1. The server runs from a throwaway copy on a free port,
 * with intrinsic natives off and no CDS, so that no native is replaced by compiled code or skipped by an
 * archived heap. (A -Xint boot records the same JDK natives and takes eight times as long.)
 * Netty's native transport is turned off in server.properties: blood-jvm loads no native libraries, so the
 * NIO path is the contract it has to meet.
 * Object arguments are recorded only as null or not: their contents live in the Java heap.
 */
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createServer } from "node:net";
import { which } from "./lib/machine.ts";
import { linkTree } from "./lib/proc.ts";

const MMT = process.env.MMT_HOME ?? join(homedir(), ".mmt");
const root = resolve(import.meta.dirname, "..");
const SAMPLES = 3;

function need(path: string, how = "install it with mmt"): string {
  if (!existsSync(path)) throw new Error(`jvm-record: missing ${path} (${how})`);
  return path;
}

function newest(prefix: string): string {
  const worlds = need(join(MMT, "mc-hyper/worlds"));
  const found = readdirSync(worlds).filter((d) => d.startsWith(prefix) && existsSync(join(worlds, d, "READY")));
  if (!found.length) throw new Error(`jvm-record: no READY world ${prefix}* under ${worlds}`);
  return join(worlds, found.sort((a, b) => statSync(join(worlds, b)).mtimeMs - statSync(join(worlds, a)).mtimeMs)[0]);
}

const TARGETS: Record<string, () => { dir: string; launch: string[]; files: [string, string][] }> = {
  "vanilla-1.21.1": () => ({ dir: newest("vanilla-1.21.1-"), launch: ["-jar", "server.jar", "nogui"], files: [["server.jar", need(join(MMT, "mc-hyper/vanilla/1.21.1/server.jar"))]] }),
  "fabric-1.21.1": () => ({ dir: need(join(MMT, "packs/loaders/fabric-server-1.21.1")), launch: ["-jar", "fabric-server-launch.jar", "nogui"], files: [] }),
};

/** A private copy of the server directory; the immutable libraries and mods are hard-linked. */
function stage(source: string, files: [string, string][], port: number): string {
  const dir = mkdtempSync(join(tmpdir(), "jvm-record-"));
  for (const name of readdirSync(source)) {
    if (name === "libraries" || name === "versions" || name === "mods") linkTree(join(source, name), join(dir, name));
    else if (name !== "logs") cpSync(join(source, name), join(dir, name), { recursive: true });
  }
  for (const [name, from] of files) if (!existsSync(join(dir, name))) cpSync(from, join(dir, name), { dereference: true });
  writeFileSync(join(dir, "eula.txt"), "eula=true\n");
  const properties = existsSync(join(dir, "server.properties")) ? readFileSync(join(dir, "server.properties"), "utf8") : "";
  const ours: Record<string, string> = { "server-port": String(port), "server-ip": "127.0.0.1", "online-mode": "false", "enable-rcon": "false", "enable-query": "false", "use-native-transport": "false" };
  const kept = properties.split("\n").filter((l) => !(l.split("=")[0] in ours));
  writeFileSync(join(dir, "server.properties"), [...kept, ...Object.entries(ours).map(([k, v]) => `${k}=${v}`)].join("\n") + "\n");
  return dir;
}

function freePort(): Promise<number> {
  return new Promise((done) => {
    const server = createServer().listen(0, "127.0.0.1", () => {
      const { port } = server.address() as { port: number };
      server.close(() => done(port));
    });
  });
}

/** The agent, rebuilt only when its source or the JDK changes. */
function agent(jdk: string): string {
  const source = join(root, "tools/lib/jvm-record-agent.c");
  const dir = join(homedir(), ".cache/mc-hyper/jvm-record");
  mkdirSync(dir, { recursive: true });
  const out = join(dir, `agent-${Bun.hash(readFileSync(source, "utf8") + jdk).toString(36)}.so`);
  if (!existsSync(out)) {
    const run = Bun.spawnSync(["clang", "-O2", "-shared", "-fPIC", `-I${jdk}/include`, `-I${jdk}/include/linux`, "-o", out, source, "-ldl"], { stderr: "pipe" });
    if (run.exitCode !== 0) throw new Error(`jvm-record: the agent does not compile:\n${run.stderr}`);
  }
  return out;
}

function lines(path: string): any[] {
  return readFileSync(path, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
}

export interface Recorded {
  method: string;
  static: boolean;
  library: string;
  symbol: string;
  calls: number;
  /** the first calls: Java arguments the registers held, and the result */
  samples: { in: unknown[]; out?: unknown }[];
}

export interface Trace {
  target: string;
  java: string;
  /** natives called, in the order of their first call */
  called: Recorded[];
  /** bound by HotSpot but never called before the server stopped */
  boundOnly: string[];
  /** bound, but runtime-hook would not patch the function, so its calls are unknown */
  unhooked: { method: string; why: string }[];
}

export function assemble(target: string, java: string, binds: any[], events: any[]): Trace {
  const list = events.findLast((e) => Array.isArray(e.hooks));
  const failed = events.find((e) => e.ok === false || e.ev === "error" || e.ev === "dropped");
  if (!list) throw new Error("jvm-record: the JVM ended without runtime-hook's counters (killed?)");
  if (failed) throw new Error(`jvm-record: the trace is incomplete: ${JSON.stringify(failed)}`);
  const summary = binds.find((b) => "early" in b);
  if (!summary || summary.lost) throw new Error("jvm-record: natives were bound that the agent never saw");
  // Object addresses differ every run; only whether there was an object is the program's doing.
  const value = (v: unknown) => (typeof v === "string" && v.startsWith("0x") ? (v === "0x0" ? null : "object") : v);
  const hooks = new Map<number, { methods: any[]; symbol: string; library: string }>();
  const unhooked: Trace["unhooked"] = [];
  const at = new Map<string, number>();
  for (const b of binds) {
    if (!b.class) continue;
    const reply = b.hook;
    const id = reply.ok ? reply.id : at.get(b.address);
    if (id === undefined) {
      unhooked.push({ method: `${b.class} ${b.name} ${b.desc}`, why: reply.error });
      continue;
    }
    at.set(b.address, id);
    // One C function may serve several methods (`initIDs` stubs); its calls belong to all of them.
    const hook = hooks.get(id) ?? hooks.set(id, { methods: [], symbol: reply.symbol, library: reply.module }).get(id)!;
    if (!hook.methods.some((m) => m.class === b.class && m.name === b.name && m.desc === b.desc)) hook.methods.push(b);
  }
  const first = new Map<number, number>();
  const calls = new Map<string, { hook: number; in: unknown[]; out?: unknown }>();
  for (const e of events) {
    if (e.ev !== "enter" && e.ev !== "leave") continue;
    if (!first.has(e.hook) || e.ts_ns < first.get(e.hook)!) first.set(e.hook, e.ts_ns);
    const key = `${e.hook}:${e.call}`;
    const call = calls.get(key) ?? calls.set(key, { hook: e.hook, in: [] }).get(key)!;
    if (e.ev === "enter") call.in = Object.entries(e.values).sort(([a], [b]) => Number(a.slice(1)) - Number(b.slice(1))).map(([, v]) => value(v));
    else if ("ret" in e.values) call.out = value(e.values.ret);
  }
  const counts = new Map<number, number>(list.hooks.map((h: any) => [h.id, h.calls]));
  const called: (Recorded & { at: number })[] = [];
  const boundOnly: string[] = [];
  for (const [id, hook] of hooks) {
    const samples = [...calls.values()].filter((c) => c.hook === id).slice(0, SAMPLES).map(({ hook: _, ...s }) => s);
    for (const m of hook.methods) {
      const method = `${m.class} ${m.name} ${m.desc}`;
      if (!counts.get(id)) boundOnly.push(method);
      else called.push({ method, static: m.static, library: hook.library, symbol: hook.symbol, calls: counts.get(id)!, samples, at: first.get(id)! });
    }
  }
  called.sort((a, b) => a.at - b.at || a.method.localeCompare(b.method));
  return { target, java, called: called.map(({ at: _, ...c }) => c), boundOnly: boundOnly.sort(), unhooked };
}

async function main() {
  const target = process.argv[2] ?? "vanilla-1.21.1";
  if (!(target in TARGETS)) throw new Error(`jvm-record: targets are ${Object.keys(TARGETS).join(", ")}`);
  const hookCli = which("runtime-hook") ?? need(join(homedir(), ".local/bin/runtime-hook"), "install runtime-hook: scripts/install.sh");
  const lib = Bun.spawnSync([hookCli, "lib"]).stdout.toString().trim();
  const jdk = need(join(MMT, "jdks/temurin-21-linux-x64"));
  const { dir: source, launch, files } = TARGETS[target]();
  const started = performance.now();
  const dir = stage(source, files, await freePort());
  const [binds, events, script] = ["binds.jsonl", "events.jsonl", "script.jsonl"].map((f) => join(dir, f));
  writeFileSync(script, "");
  const server = Bun.spawn([join(jdk, "bin/java"), "-Xshare:off", "-Xmx2G", "-XX:+UnlockDiagnosticVMOptions", "-XX:-InlineNatives", `-agentpath:${agent(jdk)}=${SAMPLES}`, ...launch], {
    cwd: dir,
    env: { ...process.env, LD_PRELOAD: lib, RUNTIME_HOOK_SCRIPT: script, RUNTIME_HOOK_OUT: events, RUNTIME_HOOK_PROGRAM: "java", JVM_RECORD_BINDS: binds },
    stdin: "pipe",
    stdout: "pipe",
    stderr: "inherit",
  });
  const deadline = setTimeout(() => server.kill("SIGKILL"), 20 * 60_000);
  let ready = false;
  let tail = "";
  for await (const chunk of server.stdout.pipeThrough(new TextDecoderStream())) {
    tail = (tail + chunk).slice(-4000);
    if (!ready && /Done \([\d.]+s\)!/.test(tail)) {
      ready = true;
      server.stdin.write("stop\n");
      server.stdin.flush();
    }
  }
  const status = await server.exited;
  clearTimeout(deadline);
  if (!ready || status !== 0) throw new Error(`jvm-record: the server ${ready ? "did not stop cleanly" : "never reported Done"} (exit ${status}); its directory is ${dir}\n${tail}`);

  const java = readFileSync(join(jdk, "release"), "utf8").match(/JAVA_RUNTIME_VERSION="([^"]+)"/)?.[1] ?? "21";
  const trace = assemble(target, java, lines(binds), lines(events));
  mkdirSync(join(root, "docs/jvm-trace"), { recursive: true });
  const row = (x: unknown) => `  ${JSON.stringify(x)}`;
  const array = (key: string, items: unknown[]) => ` ${JSON.stringify(key)}: [\n${items.map(row).join(",\n")}\n ]`;
  writeFileSync(join(root, `docs/jvm-trace/${target}.json`), `{\n "target": ${JSON.stringify(target)},\n "java": ${JSON.stringify(java)},\n${[array("called", trace.called), array("boundOnly", trace.boundOnly), array("unhooked", trace.unhooked)].join(",\n")}\n}\n`);
  rmSync(dir, { recursive: true, force: true });
  const calls = trace.called.reduce((n, c) => n + c.calls, 0);
  console.log(`jvm-record ${target}: ${trace.called.length} natives called (${calls} calls), ${trace.boundOnly.length} bound only, ${trace.unhooked.length} unhooked, ${((performance.now() - started) / 1000).toFixed(0)}s`);
  const gaps = Bun.spawnSync([process.execPath, join(root, "tools/jvm-gaps.ts")], { stdout: "inherit", stderr: "inherit" });
  process.exitCode = gaps.exitCode;
}

if (import.meta.main) await main();
