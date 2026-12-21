// Client accelerator (client/accel): build the agent jars, and test them headless against the real game classes (no window, no GPU).
//
//   bun tools/client-accel.ts build [--version 26.3]           -> ~/.mmt/client/accel/<hash>/hyper-client.jar + hyper-client-boot.jar
//   bun tools/client-accel.ts test [--version 26.3] [--trials 40] [--iters 2000]
//       every model the game defines (LayerDefinitions.createRoots), random poses, three consumer kinds: stock vs fast byte for byte,
//       then ns per vertex over a farm's mob mix and a storage room's block entities. Prints JSON lines; exit 1 on any differing byte.
//
// In a bench run: client-bench.ts configs with `accel` add -javaagent:hyper-client.jar=out=<run>/accel.jsonl (counters + what it found).
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, rmSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { CACHE, download, fetchClient, fetchJdk, IS_WIN, versionJson } from "./client-fetch.ts";

const REPO = join(import.meta.dir, "..");
const SRC = join(REPO, "client", "accel");
const sep = IS_WIN ? ";" : ":";
const log = (s: string) => console.log(`[client-accel ${new Date().toLocaleTimeString("en-US", { timeZone: "America/Detroit" })}] ${s}`);

function walk(d: string): string[] {
  return readdirSync(d).flatMap((n) => {
    const p = join(d, n);
    return statSync(p).isDirectory() ? walk(p) : [p];
  });
}

function run(cmd: string[], opts: { cwd?: string } = {}) {
  const r = Bun.spawnSync(cmd, { stdout: "pipe", stderr: "pipe", cwd: opts.cwd });
  if (r.exitCode !== 0) throw new Error(`${cmd.slice(0, 2).join(" ")} failed:\n${r.stderr.toString()}${r.stdout.toString()}`);
  return r.stdout.toString();
}

async function asmJars(): Promise<string[]> {
  const asm = ["asm", "asm-tree", "asm-commons"].map((a) => `org/ow2/asm/${a}/9.10.1/${a}-9.10.1.jar`);
  return Promise.all(asm.map((rel) => download(`https://repo1.maven.org/maven2/${rel}`, join(CACHE, "libraries", rel))));
}

/** Builds (or reuses, keyed by source hash) the agent jar (agent + template + shaded ASM) and the boot jar (Bridge, on the boot class path). */
export async function buildAccel(javaExe: string): Promise<{ agent: string; boot: string }> {
  const files = ["src", "boot", "tpl", "stub", "relocate"].flatMap((d) => walk(join(SRC, d))).filter((f) => f.endsWith(".java")).sort();
  const h = createHash("sha1");
  for (const f of files) h.update(f.slice(SRC.length)).update(await Bun.file(f).text());
  const out = join(CACHE, "accel", h.digest("hex").slice(0, 12));
  const agent = join(out, "hyper-client.jar"), boot = join(out, "hyper-client-boot.jar");
  if (existsSync(agent) && existsSync(boot)) return { agent, boot };
  const bin = dirname(javaExe);
  const javac = join(bin, IS_WIN ? "javac.exe" : "javac"), jar = join(bin, IS_WIN ? "jar.exe" : "jar");
  const asm = await asmJars();
  const joml = walk(join(CACHE, "libraries", "org", "joml")).find((f) => /joml-[\d.]+\.jar$/.test(f));
  if (!joml) throw new Error("no JOML jar in the client library cache; run a client fetch first");
  rmSync(out, { recursive: true, force: true });
  const of = (d: string) => files.filter((f) => f.startsWith(join(SRC, d) + (IS_WIN ? "\\" : "/")));
  // Java 17: every game version this agent can match (the 11-argument vertex call is 1.21+) runs on 17 or newer.
  const jv = ["--release", "17", "-nowarn", "-Xlint:-options"];
  run([javac, ...jv, "-d", join(out, "boot"), ...of("boot")]);
  // Template: compiled against the stubs (remapped at runtime to the classes found by structure), never loaded as a class itself.
  run([javac, ...jv, "-cp", [join(out, "boot"), joml].join(sep), "-d", join(out, "tpl"), ...of("stub"), ...of("tpl")]);
  run([javac, ...jv, "-cp", [join(out, "boot"), ...asm].join(sep), "-d", join(out, "agent"), ...of("src")]);
  run([javac, "-nowarn", "-cp", asm.join(sep), "-d", join(out, "reloc"), ...of("relocate")]);
  run([javaExe, "-cp", [join(out, "reloc"), ...asm].join(sep), "Relocate", join(out, "shaded"), join(out, "agent"), ...asm]);
  mkdirSync(join(out, "shaded", "hyperclient", "tpl"), { recursive: true });
  await Bun.write(join(out, "shaded", "hyperclient", "tpl", "PartFast.class"), Bun.file(join(out, "tpl", "hyperclient", "tpl", "PartFast.class")));
  const manifest = join(out, "MANIFEST.MF");
  await Bun.write(manifest, "Premain-Class: hyperclient.Agent\n");
  run([jar, "cf", boot, "-C", join(out, "boot"), "."]);
  run([jar, "cfm", agent, manifest, "-C", join(out, "shaded"), "."]);
  for (const d of ["agent", "reloc", "shaded", "tpl"]) rmSync(join(out, d), { recursive: true, force: true });
  // boot/ classes stay: the headless test compiles against them.
  return { agent, boot };
}

async function test(version: string, trials: number, iters: number) {
  const v = await versionJson(version);
  const java = await fetchJdk(v.javaVersion?.majorVersion ?? 21);
  const client = await fetchClient(v);
  const { agent, boot } = await buildAccel(java);
  const bin = dirname(java);
  const tdir = join(dirname(agent), `test-${process.pid}`);
  const javac = join(bin, IS_WIN ? "javac.exe" : "javac");
  try {
    const cp = [...client.classpath, boot].join(sep);
    run([javac, "-nowarn", "-cp", cp, "-d", tdir, ...walk(join(SRC, "test")).filter((f) => f.endsWith(".java"))]);
    log(`agent ${agent}`);
    const p = Bun.spawn([java, `-javaagent:${agent}=boot=${boot}`, `-Djava.library.path=${client.natives}`, `-Dorg.lwjgl.librarypath=${client.natives}`,
      "-Xmx2G", "-XX:ActiveProcessorCount=2", "-cp", [tdir, ...client.classpath].join(sep), "hyperclient.test.ModelTest", String(trials), String(iters)],
      { stdout: "pipe", stderr: "pipe" });
    let bad = false;
    const lines: string[] = [];
    const errs = (async () => {
      for await (const c of p.stderr as ReadableStream<Uint8Array>) for (const l of new TextDecoder().decode(c).split("\n")) if (/Exception|Error|at hyper|Caused/.test(l)) lines.push(l);
    })();
    let buf = "";
    const dec = new TextDecoder();
    for await (const c of p.stdout as ReadableStream<Uint8Array>) {
      buf += dec.decode(c, { stream: true });
      let nl;
      while ((nl = buf.indexOf("\n")) >= 0) {
        const raw = buf.slice(0, nl).trim();
        buf = buf.slice(nl + 1);
        // The game's bootstrap routes System.out through its logger ("[time] [main/INFO]: [STDOUT]: {...}").
        const at = raw.indexOf("{");
        if (at < 0) continue;
        const l = raw.slice(at);
        console.log(l);
        const j = JSON.parse(l);
        if (j.parity && (j.parity.differingBytes > 0 || j.parity.partsRefused > 0)) bad = true;
      }
    }
    await errs;
    const code = await p.exited;
    if (lines.length) console.log(lines.slice(0, 30).join("\n"));
    if (code !== 0 || bad) {
      log(`FAILED (exit ${code}${bad ? ", differing bytes or refused parts" : ""})`);
      process.exit(1);
    }
    log("ok: fast path byte-identical to stock on every model");
  } finally {
    rmSync(tdir, { recursive: true, force: true });
  }
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  const get = (k: string, d: string) => (args.includes(`--${k}`) ? args[args.indexOf(`--${k}`) + 1] : d);
  const cmd = args[0] ?? "help";
  if (cmd === "build") {
    const v = await versionJson(get("version", "26.3"));
    console.log(JSON.stringify(await buildAccel(await fetchJdk(v.javaVersion?.majorVersion ?? 21))));
  } else if (cmd === "test") await test(get("version", "26.3"), +get("trials", "40"), +get("iters", "2000"));
  else console.log((await Bun.file(import.meta.path).text()).split("\n").filter((l) => l.startsWith("//")).join("\n"));
}
