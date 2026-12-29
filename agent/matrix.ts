// Multi-version Drop-in matrix: drops the identical `build/mc-hyper.jar` directly into `mods/` (no `-javaagent` flag)
// across real modded servers spanning Minecraft 1.12.2, 1.20.1, and 1.21.1 (Forge, NeoForge, Fabric, and ATM10).
// Fast correctness (`check`) is strictly separated from paired speed (`speed`).
//
//   bun agent/matrix.ts list
//   bun agent/matrix.ts check <target> [--jar path] [--out file.json] [--json]
//   bun agent/matrix.ts speed <target> [--pairs 2] [--jar path] [--out file.json] [--json]
//   bun agent/matrix.ts sum <dir>
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { connect } from "node:net";
import { homedir, tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { folder, installed, javaFor, stacks, type Stack } from "../truth-pack/server/folders.ts";
import { packPrepare, resolvePack } from "../tools/lib/pack.ts";

const ROOT = resolve(import.meta.dir, "..");
const PACKS_DIR = join(homedir(), ".mmt", "packs");

type TargetSpec =
  | { kind: "stack"; era: string; stack: () => Stack; heapGb: number; silenceSec: number }
  | { kind: "pack"; era: string; pack: string; mc: string; heapGb: number; silenceSec: number }
  | { kind: "mrpack"; era: string; pack: string; mc: string; url: string; sha1: string; heapGb: number; silenceSec: number };

const FORGE_1_12_2: Stack = {
  mc: "1.12.2",
  loader: "forge",
  server: {
    url: "https://piston-data.mojang.com/v1/objects/886945bfb2b978778c3a0288fd7fab09d315b25f/server.jar",
    hash: "886945bfb2b978778c3a0288fd7fab09d315b25f",
  },
  installer: {
    url: "https://maven.minecraftforge.net/net/minecraftforge/forge/1.12.2-14.23.5.2864/forge-1.12.2-14.23.5.2864-installer.jar",
    hash: "b5ec0016c292830f2325e39417d1ec4d9e166cab",
  },
  files: [],
};

const TARGETS: Record<string, TargetSpec> = {
  // Fast multi-version loader stacks (PR gate)
  "forge-1.12.2": { kind: "stack", era: "Forge 1.12.2 (Java 8)", stack: () => FORGE_1_12_2, heapGb: 2, silenceSec: 180 },
  "forge-1.20.1": { kind: "stack", era: "Forge 1.20.1 (Java 17, 6 mods)", stack: () => stacks()["forge-1.20.1"]!, heapGb: 3, silenceSec: 240 },
  "neoforge-1.21.1": { kind: "stack", era: "NeoForge 1.21.1 (Java 21, 13 mods)", stack: () => stacks()["neoforge-1.21.1"]!, heapGb: 3, silenceSec: 240 },
  "fabric-1.21.1": { kind: "stack", era: "Fabric 1.21.1 (Java 21, 12 mods)", stack: () => stacks()["fabric-1.21.1"]!, heapGb: 3, silenceSec: 240 },
  // Real full modpacks across 1.12.2 / 1.20.1 / 1.21.1 (Forge, NeoForge, Fabric)
  "rlcraft-1.12.2": { kind: "pack", era: "RLCraft 2.9.3 (Forge 1.12.2, Java 8)", pack: "rlcraft-2.9.3", mc: "1.12.2", heapGb: 4, silenceSec: 360 },
  "atm9-1.20.1": { kind: "pack", era: "ATM9 1.1.1 (Forge 1.20.1, Java 17)", pack: "atm9-1.1.1", mc: "1.20.1", heapGb: 6, silenceSec: 420 },
  "atm10-1.21.1": { kind: "pack", era: "ATM10 8.7 (NeoForge 1.21.1, Java 21)", pack: "atm10-8.7", mc: "1.21.1", heapGb: 6, silenceSec: 420 },
  "cobblemon-fabric-1.21.1": {
    kind: "mrpack",
    era: "Cobblemon Official [Fabric] 1.8.4 (1.21.1, Java 21)",
    pack: "cobblemon-fabric-1.8.4",
    mc: "1.21.1",
    url: "https://cdn.modrinth.com/data/5FFgwNNP/versions/YQpPe5Iu/Cobblemon%20Official%20Modpack%20%5BFabric%5D%201.8.4.mrpack",
    sha1: "1205bf29d5f7d9c33aa040f8999eb5e28189a074",
    heapGb: 4,
    silenceSec: 300,
  },
};

async function freePort(): Promise<number> {
  for (let p = 26400; p < 26700; p++) {
    const busy = await new Promise<boolean>((res) => {
      const s = connect({ host: "127.0.0.1", port: p });
      s.once("connect", () => { s.destroy(); res(true); });
      s.once("error", () => res(false));
    });
    if (!busy) return p;
  }
  throw new Error("no free port in 26400-26699");
}

function launchArgs(dir: string, loader: string): string[] {
  const unixArgs = [...new Bun.Glob("libraries/net/*/**/unix_args.txt").scanSync({ cwd: dir, followSymlinks: true })][0];
  if (unixArgs) return [`@${unixArgs}`, "nogui"];
  if (loader === "fabric") return ["-jar", "fabric-server-launch.jar", "nogui"];
  const legacyForge = readdirSync(dir).find((f) => /^forge-.*\.jar$/i.test(f) && !f.includes("installer"));
  if (legacyForge) return ["-jar", legacyForge, "nogui"];
  if (existsSync(join(dir, "server.jar"))) return ["-jar", "server.jar", "nogui"];
  throw new Error(`cannot find server launch target in ${dir}`);
}

/** Normalized ERROR/FATAL/SEVERE and exception headers so Stock and Drop-in logs can be diffed cleanly. */
function logErrors(log: string): string[] {
  const out = new Set<string>();
  for (const line of log.split("\n")) {
    if (!/\b(ERROR|FATAL|SEVERE)\b|^\S*(Exception|Error)\b|Caused by:/.test(line)) continue;
    if (/\[mc-hyper\]/.test(line)) continue;
    out.add(
      line
        .replace(/^\[[^\]]*\]\s*/, "")
        .replace(/\[\d\d:\d\d:\d\d[^\]]*\]/g, "")
        .replace(/\d{2}:\d\d:\d\d/g, "")
        .replace(/@[0-9a-f]{4,}/g, "@*")
        .replace(/\b\d{3,}\b/g, "#")
        .trim(),
    );
  }
  return [...out].sort();
}

function countMismatches(manifest: any): number {
  if (!manifest || typeof manifest !== "object") return 0;
  let total = 0;
  const walk = (v: any) => {
    if (!v || typeof v !== "object") return;
    if (Array.isArray(v)) { for (const x of v) walk(x); return; }
    for (const [k, val] of Object.entries(v)) {
      if ((k === "mismatches" || k === "mismatch") && typeof val === "number") total += val;
      else walk(val);
    }
  };
  walk(manifest);
  return total;
}

interface SideRun {
  mode: "stock" | "dropin";
  started: boolean;
  stoppedCleanly: boolean;
  exitCode: number | null;
  doneMs: number | null;
  lifeMs: number;
  cpuMs: number;
  maxRssMb: number;
  startedFrom: string | null;
  notRunning: string | null;
  engineOff: string | null;
  mismatches: number;
  errors: string[];
  error?: string;
}

async function fetchChecked(url: string, dest: string, sha1: string) {
  if (existsSync(dest)) return;
  mkdirSync(dirname(dest), { recursive: true });
  const part = `${dest}.${crypto.randomUUID()}`;
  const r = spawnSync("curl", ["-fsSL", "--retry", "3", "-A", "mc-hyper/1.0 (https://github.com/Noisemaker111/mc-hyper)", "-o", part, url], { encoding: "utf8" });
  if (r.status !== 0) throw new Error(`${url}: ${r.stderr}`);
  const got = createHash("sha1").update(readFileSync(part)).digest("hex");
  if (got !== sha1) { rmSync(part, { force: true }); throw new Error(`${url}: sha1 ${got} != ${sha1}`); }
  cpSync(part, dest);
  rmSync(part, { force: true });
}

/** Installs a Modrinth .mrpack Fabric server once into ~/.mmt/packs/<name>/server, verifying every file by SHA-1. */
async function resolveMrpack(spec: Extract<TargetSpec, { kind: "mrpack" }>): Promise<string> {
  const base = join(PACKS_DIR, spec.pack);
  const server = join(base, "server");
  if (existsSync(join(server, "fabric-server-launch.jar")) && existsSync(join(server, "mods"))) return server;
  rmSync(server, { recursive: true, force: true });
  mkdirSync(server, { recursive: true });
  const mrpack = join(base, "pack.mrpack");
  await fetchChecked(spec.url, mrpack, spec.sha1);
  const unpacked = mkdtempSync(join(tmpdir(), "mchyper-mrpack-"));
  try {
    const uz = spawnSync("unzip", ["-q", "-o", mrpack, "-d", unpacked], { encoding: "utf8" });
    if (uz.status !== 0) throw new Error(`unzip ${mrpack}: ${uz.stderr}`);
    const index = JSON.parse(readFileSync(join(unpacked, "modrinth.index.json"), "utf8")) as {
      dependencies: Record<string, string>;
      files: { path: string; env?: { server?: string }; downloads: string[]; hashes: { sha1: string } }[];
    };
    const fabricVer = index.dependencies["fabric-loader"];
    if (!fabricVer) throw new Error(`${spec.pack}: no fabric-loader dependency in modrinth.index.json`);
    const fabricBase = stacks()["fabric-1.21.1"]!;
    const installer = join(base, "fabric-installer.jar");
    await fetchChecked(fabricBase.installer!.url, installer, fabricBase.installer!.hash);
    await fetchChecked(fabricBase.server.url, join(server, "server.jar"), fabricBase.server.hash);
    const inst = spawnSync(javaFor(spec.mc), ["-jar", installer, "server", "-dir", server, "-mcversion", spec.mc, "-loader", fabricVer], { cwd: server, encoding: "utf8" });
    if (inst.status !== 0) throw new Error(`fabric installer failed:\n${(inst.stdout + inst.stderr).slice(-2000)}`);
    for (const f of index.files) {
      if (f.env?.server === "unsupported" || !f.downloads[0]) continue;
      await fetchChecked(f.downloads[0], join(server, f.path), f.hashes.sha1);
    }
    for (const ov of ["overrides", "server-overrides"]) {
      if (existsSync(join(unpacked, ov))) cpSync(join(unpacked, ov), server, { recursive: true, force: true });
    }
  } finally {
    rmSync(unpacked, { recursive: true, force: true });
  }
  return server;
}

async function prepareDir(spec: TargetSpec, dir: string, port: number, jar?: string): Promise<{ java: string; launch: string[]; modCount: number }> {
  const settings: Record<string, string | number | boolean> = {
    "server-port": port,
    "server-ip": "127.0.0.1",
    "online-mode": false,
    "level-seed": "mchyper",
    "view-distance": 6,
    "simulation-distance": 6,
    "network-compression-threshold": 0,
    "spawn-protection": 0,
    "enable-rcon": false,
    "enable-query": false,
    "max-players": 4,
    "sync-chunk-writes": false,
  };
  let java: string;
  let loader = "neoforge";
  if (spec.kind === "stack") {
    const s = spec.stack();
    loader = s.loader;
    installed(s);
    folder(s, dir, settings, "matrixBot");
    java = javaFor(s.mc);
  } else {
    const src = spec.kind === "pack" ? await resolvePack(spec.pack) : await resolveMrpack(spec);
    loader = spec.kind === "mrpack" ? "fabric" : "neoforge";
    mkdirSync(dir, { recursive: true });
    await packPrepare(src)(dir);
    writeFileSync(join(dir, "eula.txt"), "eula=true\n");
    writeFileSync(join(dir, "server.properties"), Object.entries(settings).map(([k, v]) => `${k}=${v}\n`).join(""));
    java = javaFor(spec.mc);
  }
  mkdirSync(join(dir, "mods"), { recursive: true });
  const modCount = readdirSync(join(dir, "mods")).filter((f) => f.endsWith(".jar")).length;
  if (jar) {
    // Drop the identical mc-hyper.jar directly into mods/ — NEVER pass -javaagent.
    cpSync(jar, join(dir, "mods", "mc-hyper.jar"));
  }
  return { java, launch: launchArgs(dir, loader), modCount };
}

async function runOnce(name: string, spec: TargetSpec, mode: "stock" | "dropin", jar?: string, gameplay = false): Promise<{ run: SideRun; modCount: number }> {
  const dir = mkdtempSync(join(tmpdir(), `mchyper-matrix-${name}-${mode}-`));
  const port = await freePort();
  try {
    const { java, launch, modCount } = await prepareDir(spec, dir, port, mode === "dropin" ? jar : undefined);
    const argv = [java, `-Xms1G`, `-Xmx${spec.heapGb}G`, "-Djava.awt.headless=true", ...launch];
    const t0 = performance.now();
    const proc = Bun.spawn(argv, { cwd: dir, stdin: "pipe", stdout: "pipe", stderr: "pipe" });
    let log = "";
    let lastOutput = Date.now();
    let started = false;
    let doneMs: number | null = null;
    let stopSent = false;
    let error: string | undefined;

    const sendCmd = (cmd: string) => {
      proc.stdin.write(cmd + "\n");
      proc.stdin.flush();
    };

    const runGameplayThenStop = async () => {
      const is112 = name === "forge-1.12.2";
      // Warmed gameplay workload: force-load & generate 13x13 chunks (1.20+/1.21+), boost random ticks,
      // spawn a crowd of ticking mobs, let the server tick for 20s, flush full chunk saves to disk, then stop.
      sendCmd("gamerule randomTickSpeed 20");
      if (!is112) {
        sendCmd("forceload add -96 -96 96 96");
        for (let i = 0; i < 40; i++) sendCmd(`summon zombie ${(i % 8) * 3 - 12} 90 ${Math.floor(i / 8) * 3 - 8}`);
      } else {
        sendCmd("fill -16 70 -16 16 76 16 minecraft:stone");
        for (let i = 0; i < 40; i++) sendCmd(`summon minecraft:zombie ${(i % 8) * 3 - 12} 90 ${Math.floor(i / 8) * 3 - 8}`);
      }
      await Bun.sleep(20000);
      sendCmd("save-all flush");
      await Bun.sleep(4000);
      sendCmd("stop");
    };

    const drain = async (stream: ReadableStream<Uint8Array>) => {
      const reader = stream.getReader();
      const dec = new TextDecoder();
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        const chunk = dec.decode(value, { stream: true });
        log += chunk;
        lastOutput = Date.now();
        if (!started && /Done \([\d.]+s\)!/.test(log)) {
          started = true;
          doneMs = Math.round(performance.now() - t0);
          if (!stopSent) {
            stopSent = true;
            if (gameplay) void runGameplayThenStop();
            else sendCmd("stop");
          }
        }
      }
    };

    const pOut = drain(proc.stdout);
    const pErr = drain(proc.stderr);
    const timer = setInterval(() => {
      const idleSec = (Date.now() - lastOutput) / 1000;
      const limit = started ? 90 : spec.silenceSec;
      if (idleSec > limit) {
        error = started ? `did not exit within ${limit}s after stop` : `log silent for ${limit}s before Done`;
        proc.kill("SIGKILL");
      }
    }, 1000);

    const exitCode = await proc.exited;
    clearInterval(timer);
    await Promise.all([pOut, pErr]);
    const lifeMs = Math.round(performance.now() - t0);
    const ru = proc.resourceUsage();
    const cpuMs = ru ? Math.round(Number(ru.cpuTime.total) / 1000) : lifeMs;
    const maxRssMb = ru ? Math.round(ru.maxRSS / (1024 * 1024)) : 0;

    if (existsSync(join(dir, "logs", "latest.log"))) {
      log += "\n" + readFileSync(join(dir, "logs", "latest.log"), "utf8");
    }

    const startedMatch = log.match(/\[mc-hyper\] started from ([^\r\n]+)/);
    const notRunningMatch = log.match(/\[mc-hyper\] NOT RUNNING[^\r\n]*/);
    const engineOffMatch = log.match(/\[mc-hyper\] ENGINE OFF[^\r\n]*/);
    const mfPath = join(dir, "mc-hyper", "manifest.json");
    const manifest = existsSync(mfPath) ? JSON.parse(readFileSync(mfPath, "utf8")) : null;

    if (!started && !error) error = `server exited (code ${exitCode}) before Done`;
    return {
      modCount,
      run: {
        mode,
        started,
        stoppedCleanly: exitCode === 0,
        exitCode,
        doneMs,
        lifeMs,
        cpuMs,
        maxRssMb,
        startedFrom: startedMatch ? startedMatch[1].trim() : null,
        notRunning: notRunningMatch ? notRunningMatch[0].trim() : null,
        engineOff: engineOffMatch ? engineOffMatch[0].trim() : null,
        mismatches: countMismatches(manifest),
        errors: logErrors(log),
        ...(error && { error }),
      },
    };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

interface CheckResult {
  kind: "check";
  target: string;
  era: string;
  jarSha1: string;
  modCount: number;
  pass: boolean;
  attached: boolean;
  reason: string;
  newErrors: string[];
  stock: SideRun;
  dropin: SideRun;
}

interface SpeedResult {
  kind: "speed";
  target: string;
  era: string;
  jarSha1: string;
  modCount: number;
  pairs: { stock: SideRun; dropin: SideRun }[];
  ratio: { done: number; life: number; cpu: number };
}

const geoMean = (xs: number[]) => Math.exp(xs.reduce((a, b) => a + Math.log(b), 0) / xs.length);

const { values: opts, positionals } = parseArgs({
  args: process.argv.slice(2),
  allowPositionals: true,
  options: {
    jar: { type: "string" },
    out: { type: "string" },
    pairs: { type: "string", default: "2" },
    json: { type: "boolean", default: false },
  },
});

const [cmd, targetName] = positionals;

if (cmd === "list") {
  for (const [k, v] of Object.entries(TARGETS)) console.log(`${k.padEnd(18)} ${v.era}`);
  process.exit(0);
}

if (cmd === "sum") {
  if (!targetName) throw new Error("bun agent/matrix.ts sum <dir>");
  const files = [...new Bun.Glob("**/*.json").scanSync({ cwd: targetName, absolute: true })].sort();
  if (!files.length) throw new Error(`no matrix results under ${targetName}`);
  const rows = files.map((f) => JSON.parse(readFileSync(f, "utf8")) as CheckResult | SpeedResult);
  console.log("| Target | Era | Mods | Attach (`mods/`) | Stock | Drop-in | Status |");
  console.log("|---|---|---:|---|---:|---:|---|");
  for (const r of rows) {
    if (r.kind === "check") {
      const attach = r.dropin.startedFrom ? `yes (${r.dropin.startedFrom})` : r.dropin.notRunning ? "refused" : "no";
      const sDone = r.stock.doneMs != null ? `${(r.stock.doneMs / 1000).toFixed(1)}s` : "fail";
      const dDone = r.dropin.doneMs != null ? `${(r.dropin.doneMs / 1000).toFixed(1)}s` : "fail";
      console.log(`| \`${r.target}\` | ${r.era} | ${r.modCount} | ${attach} | ${sDone} | ${dDone} | ${r.pass ? "PASS" : `FAIL: ${r.reason}`} |`);
    } else {
      console.log(`| \`${r.target}\` | ${r.era} | ${r.modCount} | speed (${r.pairs.length} pairs) | — | — | done ${r.ratio.done.toFixed(2)}x, cpu ${r.ratio.cpu.toFixed(2)}x |`);
    }
  }
  process.exit(0);
}

const spec = TARGETS[targetName ?? ""];
if (!spec || (cmd !== "check" && cmd !== "speed")) {
  throw new Error(`usage: bun agent/matrix.ts <list|check|speed|sum> <${Object.keys(TARGETS).join("|")}>`);
}

const jarPath = resolve(opts.jar ?? process.env.MCHYPER_JAR ?? join(ROOT, "build", "mc-hyper.jar"));
if (!existsSync(jarPath)) throw new Error(`missing drop-in jar: ${jarPath} (run: bun agent/build.ts build)`);
const jarSha1 = createHash("sha1").update(readFileSync(jarPath)).digest("hex").slice(0, 12);

if (cmd === "check") {
  const { run: stock, modCount } = await runOnce(targetName!, spec, "stock");
  const { run: dropin } = await runOnce(targetName!, spec, "dropin", jarPath);
  const stockSet = new Set(stock.errors);
  const newErrors = dropin.errors.filter((e) => !stockSet.has(e));
  const attached = Boolean(dropin.startedFrom) && !dropin.notRunning && !dropin.engineOff;
  const reasons: string[] = [];
  if (!stock.started || !stock.stoppedCleanly) reasons.push(`stock failed (${stock.error ?? `exit ${stock.exitCode}`})`);
  if (!dropin.started || !dropin.stoppedCleanly) reasons.push(`drop-in failed (${dropin.error ?? `exit ${dropin.exitCode}`})`);
  if (dropin.notRunning) reasons.push(dropin.notRunning);
  if (dropin.engineOff) reasons.push(dropin.engineOff);
  if (!attached && !dropin.notRunning && !dropin.engineOff) reasons.push("did not self-attach from mods/ (no [mc-hyper] started from line)");
  if (newErrors.length) reasons.push(`${newErrors.length} new log error(s)`);
  if (dropin.mismatches > 0) reasons.push(`${dropin.mismatches} shadow mismatch(es)`);

  const result: CheckResult = {
    kind: "check",
    target: targetName!,
    era: spec.era,
    jarSha1,
    modCount,
    pass: reasons.length === 0,
    attached,
    reason: reasons.join("; ") || "ok",
    newErrors,
    stock,
    dropin,
  };
  if (opts.out) {
    mkdirSync(resolve(opts.out, ".."), { recursive: true });
    writeFileSync(opts.out, JSON.stringify(result, null, 2));
  }
  if (opts.json) {
    console.log(JSON.stringify(result));
  } else {
    console.log(`${result.pass ? "PASS" : "FAIL"} ${result.target} (${result.era}, ${modCount} mods, jar ${jarSha1})`);
    console.log(`  stock:   done=${stock.doneMs ?? "n/a"}ms life=${stock.lifeMs}ms cpu=${stock.cpuMs}ms rss=${stock.maxRssMb}MB exit=${stock.exitCode}`);
    console.log(`  drop-in: done=${dropin.doneMs ?? "n/a"}ms life=${dropin.lifeMs}ms cpu=${dropin.cpuMs}ms rss=${dropin.maxRssMb}MB exit=${dropin.exitCode} attach=${dropin.startedFrom ?? "NONE"}`);
    if (newErrors.length) console.log(`  new errors:\n    ${newErrors.slice(0, 10).join("\n    ")}`);
    if (!result.pass) console.log(`  reason: ${result.reason}`);
  }
  process.exit(result.pass ? 0 : 1);
}

if (cmd === "speed") {
  const n = Math.max(1, Number(opts.pairs));
  const pairs: { stock: SideRun; dropin: SideRun }[] = [];
  let modCount = 0;
  for (let i = 0; i < n; i++) {
    const first = i % 2 === 0 ? "stock" : "dropin";
    const second = first === "stock" ? "dropin" : "stock";
    const r1 = await runOnce(targetName!, spec, first, jarPath, true);
    const r2 = await runOnce(targetName!, spec, second, jarPath, true);
    modCount = r1.modCount;
    const stock = first === "stock" ? r1.run : r2.run;
    const dropin = first === "dropin" ? r1.run : r2.run;
    if (!stock.started || !dropin.started) throw new Error(`pair ${i + 1} did not start cleanly`);
    if (!dropin.startedFrom || dropin.notRunning || dropin.engineOff) throw new Error(`pair ${i + 1}: drop-in did not attach from mods/`);
    pairs.push({ stock, dropin });
    console.log(`pair ${i + 1}/${n}: done ${(stock.doneMs! / 1000).toFixed(2)}s vs ${(dropin.doneMs! / 1000).toFixed(2)}s (${(stock.doneMs! / dropin.doneMs!).toFixed(2)}x) | cpu ${(stock.cpuMs / 1000).toFixed(2)}s vs ${(dropin.cpuMs / 1000).toFixed(2)}s (${(stock.cpuMs / dropin.cpuMs).toFixed(2)}x)`);
  }
  const result: SpeedResult = {
    kind: "speed",
    target: targetName!,
    era: spec.era,
    jarSha1,
    modCount,
    pairs,
    ratio: {
      done: geoMean(pairs.map((p) => p.stock.doneMs! / p.dropin.doneMs!)),
      life: geoMean(pairs.map((p) => p.stock.lifeMs / p.dropin.lifeMs)),
      cpu: geoMean(pairs.map((p) => p.stock.cpuMs / p.dropin.cpuMs)),
    },
  };
  if (opts.out) {
    mkdirSync(resolve(opts.out, ".."), { recursive: true });
    writeFileSync(opts.out, JSON.stringify(result, null, 2));
  }
  if (opts.json) {
    console.log(JSON.stringify(result));
  } else {
    console.log(`SPEED ${result.target} (${n} pairs, jar ${jarSha1}): done=${result.ratio.done.toFixed(2)}x life=${result.ratio.life.toFixed(2)}x cpu=${result.ratio.cpu.toFixed(2)}x`);
  }
  process.exit(0);
}
