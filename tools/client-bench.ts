// Client benchmark: real Minecraft clients (vanilla GL/Vulkan, Sodium, Sodium+Nvidium) on a seeded world and fixed camera path, per-frame JSONL + screenshot parity.
//
//   bun tools/client-bench.ts run [--version 26.3] [--configs a,b] [--repeats 2] [--size 1280x720] [--rd 8|16,32] [--hold 20] [--seed 4242]
//                                 [--scene base|heavy] [--cores 3] [--mem 6] [--tag mesa] [--shots xvfb|gl|none] [--jfr] [--max-fps 260]
//                                 --max-fps 240: the game's own frame cap (260 = unlimited). Uncapped light scenes run at 1,500+ FPS and
//                                   heat the 3070 past the GPU broker's 80 C stop; frames slower than the cap measure exactly the same.
//                                 --scene heavy: the base path plus teleport into new terrain, 32 blocks/s flight and stop (pop-in),
//                                   a village, a ~2,600 block-entity storage room, 1,000 and 3,000 mob farms (client-world.ts heavyPath)
//                                 --rd 16,32: every render distance in one run, interleaved with the configs (one world covers the largest)
//                                 --jfr: JFR profile of the camera path per run -> results/client/<run>/profile/ (driver/game/mod split, per-segment stages)
//   bun tools/client-bench.ts world [--scene heavy] [--rd 32]   pregenerate the seeded world with the dedicated server only (no GPU), and pack it
//                                 as .runs/client/worlds/<name>.tar.gz; run it in the pool so the PC never generates terrain:
//                                 compute --cloud --out ".runs/client/worlds/*" -- bun tools/client-bench.ts world --scene heavy --rd 32
//                                 A run unpacks that tarball into the cache when the cache lacks the world.
//   bun tools/client-bench.ts doctor             seconds-long check (JDK, probe build, GPU, hidden desktop or Xvfb) before a real run
//   bun tools/client-bench.ts report [runId]     per-segment table of a run under results/client/
//   bun tools/client-bench.ts profile [runId]    re-summarize a run's JFR recordings
//   bun tools/client-bench.ts parity [runId]     screenshot diffs against vanilla-gl and vanilla-vs-vanilla noise
//   bun tools/client-bench.ts tables [runId]     tables.md: per-scene frame time, render thread/GPU, pop-in and JFR stage split (client-tables.ts)
//   bun tools/client-bench.ts means [runId]      means.jsonl: each config × segment averaged over repeats (with p50/p99/GPU ranges), the PERF tables' source
//
// Per-frame logs stay in .runs/client/<run>/frames; results/ keeps summary, means, parity, profiles and per-segment frame-time histograms.
// Linux (dev-box): each client runs in a systemd --user scope (CPU quota, memory cap) on its own Xvfb with Mesa (llvmpipe / lavapipe):
// correctness and parity only, never timing claims. Windows (Jon's RTX 3070): `compute run --need rtx3070 -- bun tools/client-bench.ts run --tag 3070`
// launches every client on an invisible desktop and waits while the GPU is busy with something it did not start.
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { hostname } from "node:os";
import { join } from "node:path";
import { gzipSync } from "node:zlib";
import { buildProbe, fetchClient, fetchFabric, fetchJdk, fetchModrinth, fetchServer, IS_WIN, rulesAllow, versionJson, WIN_TAR, type VersionJson } from "./client-fetch.ts";
import { decodePng, diff, encodePng, fromRaw, shrink, blank, type Img } from "./client-image.ts";
import { gpuStatus, launchHidden, scoped, startXvfb, type Display } from "./client-launch.ts";
import { summarize } from "./client-profile.ts";
import { tables } from "./client-tables.ts";
import { frameStats, HIST_EDGES, parse, segments, segWindows, topThreads } from "./client-stats.ts";
import { benchPath, copyWorld, dataPackFormat, heavyPath, pathTicks, pregenWorld, shotLabels, worldCacheDir, writeDatapack, type Path, type Sites } from "./client-world.ts";

const REPO = join(import.meta.dir, "..");
const RUNS = join(REPO, ".runs", "client");
const RESULTS = join(REPO, "results", "client");

type Config = { loader: "vanilla" | "fabric"; backend: "opengl" | "vulkan"; mods: string[] };
export const CONFIGS: Record<string, Config> = {
  "vanilla-gl": { loader: "vanilla", backend: "opengl", mods: [] },
  "vanilla-vk": { loader: "vanilla", backend: "vulkan", mods: [] },
  "sodium-gl": { loader: "fabric", backend: "opengl", mods: ["sodium"] },
  "sodium-vk": { loader: "fabric", backend: "vulkan", mods: ["sodium"] },
  "nvidium": { loader: "fabric", backend: "opengl", mods: ["sodium", "nvidium"] },
};
/** Pinned Modrinth version ids per game version. Nvidium beta8 accepts Sodium 0.9.2/0.9.3 only, so both Sodium configs use 0.9.3. */
const MODS: Record<string, Record<string, string>> = {
  "26.3": { sodium: "tFcTKXDx", nvidium: "acRsteF6" },
};

type Opts = {
  version: string; configs: string[]; repeats: number; w: number; h: number; rds: number[]; holdSecs: number; seed: string; scene: "base" | "heavy";
  cores: number; memGB: number; tag: string; shots: "xvfb" | "gl" | "none"; port: number; jfr: boolean; maxFps: number;
};

function parseArgs(argv: string[]): { cmd: string; o: Opts; rest: string[] } {
  const cmd = argv[0] ?? "help";
  const get = (k: string, d: string) => {
    const i = argv.indexOf(`--${k}`);
    return i >= 0 ? argv[i + 1] : d;
  };
  const [w, h] = get("size", IS_WIN ? "1920x1080" : "1280x720").split("x").map(Number);
  const o: Opts = {
    version: get("version", "26.3"), configs: get("configs", Object.keys(CONFIGS).join(",")).split(","),
    repeats: +get("repeats", "2"), w, h, rds: get("rd", "8").split(",").map(Number), scene: get("scene", "base") as Opts["scene"], holdSecs: +get("hold", IS_WIN ? "10" : "20"), seed: get("seed", "4242"),
    // Windows: 8 cores (a typical gaming CPU; 3 was the dev-box cgroup size and starves meshing), 10 GB so render distance 32 fits.
    cores: +get("cores", IS_WIN ? "8" : "3"), memGB: +get("mem", IS_WIN ? "10" : "6"), tag: get("tag", IS_WIN ? "gpu" : "mesa"),
    shots: get("shots", IS_WIN ? "gl" : "xvfb") as Opts["shots"], port: +get("port", "26600"),
    jfr: argv.includes("--jfr"), maxFps: +get("max-fps", "260"),
  };
  if (o.scene !== "base" && o.scene !== "heavy") throw new Error(`unknown scene ${o.scene}`);
  for (const c of o.configs) if (!CONFIGS[c]) throw new Error(`unknown config ${c}; known: ${Object.keys(CONFIGS).join(", ")}`);
  return { cmd, o, rest: argv.slice(1).filter((a, i, all) => !a.startsWith("--") && !(i > 0 && all[i - 1].startsWith("--"))) };
}

const log = (s: string) => console.log(`[client-bench ${new Date().toLocaleTimeString("en-US", { timeZone: "America/Detroit" })}] ${s}`);

// ---- launch arguments -------------------------------------------------------------------------------------------

function render(args: unknown[], vars: Record<string, string>, features: Record<string, boolean>): string[] {
  const out: string[] = [];
  for (const a of args) {
    if (typeof a === "string") out.push(a);
    else {
      const x = a as { rules?: Parameters<typeof rulesAllow>[0]; value: string | string[] };
      if (rulesAllow(x.rules, features)) out.push(...(Array.isArray(x.value) ? x.value : [x.value]));
    }
  }
  return out.map((s) => s.replace(/\$\{(\w+)\}/g, (_, k) => vars[k] ?? ""));
}

function launchArgs(v: VersionJson, o: { classpath: string[]; mainClass: string; extraJvm: string[]; natives: string; gameDir: string; w: number; h: number; world: string; backend: string }): string[] {
  const sep = IS_WIN ? ";" : ":";
  const vars: Record<string, string> = {
    auth_player_name: "HyperBench", version_name: v.id, game_directory: o.gameDir, assets_root: join(process.env.HYPER_CLIENT_CACHE ?? join(require("node:os").homedir(), ".mmt", "client"), "assets"),
    assets_index_name: v.assetIndex.id, auth_uuid: "00000000000000000000000000000b0b", auth_access_token: "0", clientid: "0", auth_xuid: "0",
    user_type: "msa", version_type: "release", resolution_width: String(o.w), resolution_height: String(o.h), quickPlaySingleplayer: o.world,
    natives_directory: o.natives, launcher_name: "mc-hyper", launcher_version: "1", classpath: o.classpath.join(sep), classpath_separator: sep,
    library_directory: o.natives, quickPlayPath: "quickplay.json", user_properties: "{}", game_assets: "", auth_session: "0",
  };
  const features = { has_custom_resolution: true, is_quick_play_singleplayer: true };
  const jvm = v.arguments ? render(v.arguments.jvm, vars, features) : [`-Djava.library.path=${o.natives}`, "-cp", vars.classpath];
  let game = v.arguments ? render(v.arguments.game, vars, features) : render(v.minecraftArguments!.split(" "), vars, features);
  if (!game.includes("--width")) game.push("--width", String(o.w), "--height", String(o.h));
  if (!game.includes("--quickPlaySingleplayer")) game.push("--quickPlaySingleplayer", o.world);
  game.push("--graphicsBackend", o.backend);
  return [...o.extraJvm, ...jvm, o.mainClass, ...game];
}

function optionsTxt(rd: number, maxFps: number): string {
  return [
    // inactivityFpsLimit "afk" (the default) caps the game at 30 fps after a minute without input: a scripted camera is no input.
    // maxFps 260 is the game's "unlimited".
    `renderDistance:${rd}`, "simulationDistance:5", `maxFps:${maxFps}`, "enableVsync:false", 'inactivityFpsLimit:"minimized"', "pauseOnLostFocus:false", 'renderClouds:"false"',
    "chatVisibility:2", "onboardAccessibility:false", "tutorialStep:none", "soundCategory_master:0.0", "narrator:0", "fullscreen:false",
    "guiScale:2", "skipMultiplayerWarning:true", "joinedFirstServer:true", "hideServerAddress:true", "autoJump:false",
  ].join("\n") + "\n";
}

// ---- one client run -------------------------------------------------------------------------------------------------

type Ctx = { o: Opts; v: VersionJson; java: string; client: Awaited<ReturnType<typeof fetchClient>>; probe: { agent: string; boot: string }; fabric?: Awaited<ReturnType<typeof fetchFabric>>; mods: Record<string, { path: string; version: string }>; format: [number, number] };

type RunOut = {
  ok: boolean; reason: string; backend?: string; dir: string; probe: string; shots: Record<string, string>; settle: Record<string, ReturnType<typeof diff>>;
  /** Wall-clock (harness) time each seg/end mark appeared in the game log, and nvidia-smi samples over the run: GPU busy per segment. */
  marksWall: { label: string; at: number }[]; gpuSamples: { at: number; util: number; mhz: number }[];
  /** Game log lines naming a mod's renderer state (e.g. Nvidium enabling or refusing), so "active" is read, not assumed. */
  modLines: string[];
};

/** nvidia-smi sampling every 100 ms while a client runs (Windows GPU box): utilisation % = share of time a kernel/draw was executing. */
function gpuSampler(): { samples: RunOut["gpuSamples"]; stop: () => void } {
  const samples: RunOut["gpuSamples"] = [];
  if (!IS_WIN || !Bun.which("nvidia-smi")) return { samples, stop: () => {} };
  const p = Bun.spawn(["nvidia-smi", "--query-gpu=utilization.gpu,clocks.gr", "--format=csv,noheader,nounits", "-lms", "100"], { stdout: "pipe", stderr: "ignore", windowsHide: true });
  void (async () => {
    let buf = "";
    for await (const chunk of p.stdout as ReadableStream<Uint8Array>) {
      buf += new TextDecoder().decode(chunk);
      let nl;
      while ((nl = buf.indexOf("\n")) >= 0) {
        const [u, c] = buf.slice(0, nl).split(",").map((s) => +s.trim());
        buf = buf.slice(nl + 1);
        if (Number.isFinite(u)) samples.push({ at: Date.now(), util: u, mhz: c });
      }
    }
  })();
  return { samples, stop: () => p.kill() };
}

/** Mean GPU utilisation over one segment's wall window (holds: second half, like the frame stats). */
function segGpu(r: RunOut, seg: string): { gpu_util: number; gpu_mhz: number } | null {
  const i = r.marksWall.findIndex((m) => m.label === `seg:${seg}`);
  if (i < 0 || !r.marksWall[i + 1]) return null;
  let a = r.marksWall[i].at;
  const b = r.marksWall[i + 1].at;
  if (seg === "settle" || seg.startsWith("hold")) a = (a + b) / 2;
  const s = r.gpuSamples.filter((x) => x.at > a && x.at <= b);
  if (s.length < 3) return null;
  const m = (k: "util" | "mhz") => Math.round((s.reduce((n, x) => n + x[k], 0) / s.length) * 10) / 10;
  return { gpu_util: m("util"), gpu_mhz: m("mhz") };
}

async function runClient(ctx: Ctx, cfgName: string, dir: string, worldSrc: string, path: Path, shots: boolean, rd: number): Promise<RunOut> {
  const { o, v } = ctx;
  const cfg = CONFIGS[cfgName];
  rmSync(dir, { recursive: true, force: true });
  const gameDir = join(dir, "game");
  const shotDir = join(dir, "shots");
  mkdirSync(join(gameDir, "saves"), { recursive: true });
  mkdirSync(shotDir, { recursive: true });
  copyWorld(worldSrc, join(gameDir, "saves", "bench"));
  writeDatapack(join(gameDir, "saves", "bench"), path, ctx.format);
  writeFileSync(join(gameDir, "options.txt"), optionsTxt(rd, o.maxFps));
  if (cfg.mods.length) {
    mkdirSync(join(gameDir, "mods"), { recursive: true });
    for (const m of cfg.mods) cpSync(ctx.mods[m].path, join(gameDir, "mods", ctx.mods[m].path.split(/[\\/]/).pop()!));
  }
  const probeOut = join(dir, "probe.jsonl");
  const probeArgs = [`out=${probeOut}`, `boot=${ctx.probe.boot}`, `log=${join(gameDir, "logs", "latest.log")}`];
  if (shots && o.shots === "gl") probeArgs.push(`shots=${shotDir}`, `w=${o.w}`, `h=${o.h}`);
  if (shots && o.jfr) probeArgs.push(`jfr=${join(dir, "path.jfr")}`);
  const extraJvm = [`-javaagent:${ctx.probe.agent}=${probeArgs.join(",")}`, `-Xmx${Math.max(2, o.memGB - 2)}G`, `-XX:ActiveProcessorCount=${o.cores}`];
  let classpath = ctx.client.classpath, mainClass = v.mainClass;
  if (cfg.loader === "fabric") {
    classpath = [...ctx.fabric!.classpath, ...ctx.client.classpath];
    mainClass = ctx.fabric!.mainClass;
    extraJvm.push(...ctx.fabric!.jvm);
  }
  const args = launchArgs(v, { classpath, mainClass, extraJvm, natives: ctx.client.natives, gameDir, w: o.w, h: o.h, world: "bench", backend: cfg.backend });
  writeFileSync(join(dir, "launch.json"), JSON.stringify({ java: ctx.java, args }, null, 1));

  let display: Display | null = null;
  let proc: { exit: () => number | null; stop: () => void };
  let hiddenWin: (() => { hidden: number; onScreen: number }) | null = null;
  const env: Record<string, string> = {};
  if (!IS_WIN) {
    display = await startXvfb(o.w, o.h, join(dir, "fb"));
    Object.assign(env, display.env, {
      // Xvfb's GLX has no sRGB-capable visual, which 26.x's GL backend requires; EGL on X11 has one.
      SDL_VIDEO_FORCE_EGL: "1", SDL_VIDEO_X11_FORCE_EGL: "1",
      vblank_mode: "0", LP_NUM_THREADS: String(Math.max(1, o.cores - 1)), __GLX_VENDOR_LIBRARY_NAME: "mesa",
      VK_DRIVER_FILES: "/usr/share/vulkan/icd.d/lvp_icd.json", VK_ICD_FILENAMES: "/usr/share/vulkan/icd.d/lvp_icd.json",
    });
    const s = scoped({ cmd: [ctx.java, ...args], cwd: gameDir, env, cores: o.cores, memGB: o.memGB, unit: `hyper-client-${cfgName}-${process.pid}`, stdoutFile: join(dir, "stdout.log") });
    proc = { exit: () => s.proc.exitCode, stop: s.stop };
  } else {
    const h = launchHidden([ctx.java, ...args], gameDir, `mchyper-${process.pid}`);
    proc = { exit: h.exitCode, stop: h.kill };
    hiddenWin = h.windows;
  }

  const gpuS = gpuSampler();
  const out: RunOut = { ok: false, reason: "", dir, probe: probeOut, shots: {}, settle: {}, marksWall: [], gpuSamples: gpuS.samples, modLines: [] };
  const logFile = join(gameDir, "logs", "latest.log");
  let pos = 0, partial = "", lastGrowth = Date.now(), lastProbe = 0, lastMark = Date.now(), endAt = 0;
  let fellBack = false;
  let lastWinCheck = 0, sawHidden = false;
  const segLimitMs = (pathTicks(path) / 20) * 3000 + 600_000; // no new hyper mark for 3x the whole path + 10 min = stuck
  const pending: { at: number; label: string }[] = [];
  const grab = (label: string) => {
    if (!display) return;
    const img = display.grab();
    if (img) {
      const f = join(shotDir, `${label}.png`);
      writeFileSync(f, encodePng(img));
      out.shots[label] = f;
    }
  };
  try {
    for (;;) {
      const code = proc.exit();
      if (code !== null) {
        out.ok = endAt > 0;
        out.reason = endAt > 0 ? `exited ${code} after end` : `exited ${code} before the path ended`;
        break;
      }
      if (existsSync(logFile)) {
        const st = statSync(logFile);
        if (st.size < pos) pos = 0;
        if (st.size > pos) {
          const fd = require("node:fs").openSync(logFile, "r");
          const buf = Buffer.alloc(st.size - pos);
          require("node:fs").readSync(fd, buf, 0, buf.length, pos);
          require("node:fs").closeSync(fd);
          pos = st.size;
          lastGrowth = Date.now();
          partial += buf.toString("utf8");
          let nl;
          while ((nl = partial.indexOf("\n")) >= 0) {
            const line = partial.slice(0, nl);
            partial = partial.slice(nl + 1);
            const m = /hyper:(cp|seg|end)(?::([A-Za-z0-9_.-]+))?/.exec(line);
            if (/nvidium|sodium/i.test(line) && /enabl|disabl|requirement|support|not |active|mesh/i.test(line) && out.modLines.length < 40) out.modLines.push(line.trim().slice(0, 300));
            if (m) {
              lastMark = Date.now();
              if (m[1] === "seg" || m[1] === "end") out.marksWall.push({ label: m[1] === "end" ? "end" : `seg:${m[2]}`, at: Date.now() });
              if (m[1] === "cp" && shots) {
                grab(m[2]);
                pending.push({ at: Date.now() + 1500, label: `${m[2]}-b` });
              }
              if (m[1] === "seg") log(`  ${cfgName}: ${m[2]}`);
              if (m[1] === "end") endAt = Date.now();
            }
            if (/Game crashed|Crash report saved|Exception in thread "Render thread"|Failed to create backend/.test(line)) log(`  ${cfgName}: ${line.slice(0, 200)}`);
            const be = /Using graphics backend (\w+)/.exec(line);
            if (be) {
              out.backend = be[1].toLowerCase();
              // A silent fallback (GL -> Vulkan or back) would measure the wrong renderer: fail the run instead.
              if (out.backend !== cfg.backend) {
                out.reason = `asked for ${cfg.backend}, game fell back to ${out.backend}`;
                fellBack = true;
              }
            }
          }
        }
      }
      // Jon's screen stays his: the game's window must live on the hidden desktop only. One on Default = kill and fail.
      if (hiddenWin && Date.now() - lastWinCheck > 1000) {
        lastWinCheck = Date.now();
        const wn = hiddenWin();
        if (wn.onScreen !== 0) {
          out.reason = `window on Jon's desktop (${wn.onScreen}); killed`;
          log(`  ${cfgName}: ${out.reason}`);
          break;
        }
        if (wn.hidden > 0 && !sawHidden) {
          sawHidden = true;
          log(`  ${cfgName}: game window on the hidden desktop, none on Jon's`);
        }
      }
      for (let i = pending.length - 1; i >= 0; i--) {
        if (Date.now() >= pending[i].at) {
          grab(pending[i].label);
          pending.splice(i, 1);
        }
      }
      const probeSize = existsSync(probeOut) ? statSync(probeOut).size : 0;
      if (probeSize !== lastProbe) {
        lastProbe = probeSize;
        lastGrowth = Date.now();
      }
      // Liveness, not a timer: give up only when nothing moves (log and probe both flat), or no path progress at all.
      const idle = Date.now() - lastGrowth;
      if (idle > 180_000 || (endAt && Date.now() - endAt > 60_000 && idle > 20_000) || Date.now() - lastMark > segLimitMs) {
        grab("stalled");
        out.reason = endAt ? "did not exit after the path ended" : `stalled (${Math.round(idle / 1000)} s without output)`;
        out.ok = endAt > 0;
        break;
      }
      await Bun.sleep(100);
    }
  } finally {
    proc.stop();
    display?.stop();
    gpuS.stop();
  }
  for (const f of readdirSync(shotDir).filter((f) => f.endsWith(".rgba"))) {
    const png = join(shotDir, f.replace(/\.rgba$/, ".png"));
    writeFileSync(png, encodePng(fromRaw(new Uint8Array(readFileSync(join(shotDir, f))))));
    rmSync(join(shotDir, f));
    out.shots[f.replace(/\.rgba$/, "")] = png;
  }
  for (const [label, f] of Object.entries(out.shots)) {
    const b = out.shots[`${label}-b`];
    if (b && !label.endsWith("-b")) out.settle[label] = diff(decodePng(readFileSync(f)), decodePng(readFileSync(b)));
  }
  if (fellBack && shots) {
    out.ok = false;
    out.reason = `asked for ${cfg.backend}, game fell back to ${out.backend}`;
  }
  rmSync(join(dir, "fb"), { recursive: true, force: true });
  return out;
}

// ---- commands -------------------------------------------------------------------------------------------------------

async function setup(o: Opts): Promise<Ctx> {
  const v = await versionJson(o.version);
  const java = await fetchJdk(v.javaVersion?.majorVersion ?? 8);
  const [client, probe] = await Promise.all([fetchClient(v), buildProbe(java)]);
  const needFabric = o.configs.some((c) => CONFIGS[c].loader === "fabric");
  const fabric = needFabric ? await fetchFabric(o.version) : undefined;
  const mods: Ctx["mods"] = {};
  for (const name of new Set(o.configs.flatMap((c) => CONFIGS[c].mods))) {
    const id = MODS[o.version]?.[name];
    if (!id) throw new Error(`no pinned ${name} for ${o.version}; add its Modrinth version id to MODS`);
    mods[name] = await fetchModrinth(id);
  }
  return { o, v, java, client, probe, fabric, mods, format: await dataPackFormat(client.clientJar) };
}

function scenePath(scene: Opts["scene"], holdTicks: number, sites: Sites): Path {
  return scene === "heavy" ? heavyPath(holdTicks, sites) : benchPath(holdTicks);
}

type World = { dir: string; sites: Sites; name: string };
const worldName = (o: Opts) => `${o.scene}-rd${Math.max(...o.rds)}`;
const worldTar = (o: Opts) => join(RUNS, "worlds", `${o.version}-seed${o.seed}-${worldName(o)}.tar.gz`);

/** Pregenerates the scene's world for the largest render distance asked (server only) and packs it into .runs/client/worlds for transport. */
async function world(o: Opts): Promise<World> {
  const v = await versionJson(o.version);
  const java = await fetchJdk(v.javaVersion?.majorVersion ?? 8);
  const client = await fetchClient(v);
  const format = await dataPackFormat(client.clientJar);
  const base = worldCacheDir(o.version, o.seed);
  const name = worldName(o);
  const g = await pregenWorld({
    java, serverJar: await fetchServer(v), dir: join(base, `server-${name}`), seed: o.seed, port: o.port, rd: Math.max(...o.rds),
    cores: o.cores, memGB: Math.max(o.memGB, 6), format, path: (s) => scenePath(o.scene, Math.round(o.holdSecs * 20), s), log,
  });
  const dir = join(base, name);
  copyWorld(g.world, dir);
  writeFileSync(join(dir, "hyper-world.json"), JSON.stringify({ scene: o.scene, rd: Math.max(...o.rds), seed: o.seed, version: o.version, sites: g.sites, chunks: g.chunks, pregenSecs: g.secs, host: hostname() }, null, 1));
  rmSync(join(base, `server-${name}`), { recursive: true, force: true });
  mkdirSync(join(RUNS, "worlds"), { recursive: true });
  const tar = worldTar(o);
  const r = Bun.spawnSync(IS_WIN ? [WIN_TAR, "-czf", tar, "-C", base, name] : ["tar", "-czf", tar, "-C", base, name], { stderr: "pipe" });
  if (r.exitCode !== 0) throw new Error(`could not pack ${dir}: ${r.stderr.toString()}`);
  log(`world ${name}: ${g.chunks} chunks, village ${JSON.stringify(g.sites.village)}; packed ${(statSync(tar).size / 1e6).toFixed(0)} MB -> ${tar}`);
  return { dir, sites: g.sites, name };
}

/** The run's world: the cache, else the tarball a pool job brought back, else generated here (slow, CPU-heavy: prefer `world` in the pool). */
async function template(o: Opts): Promise<World> {
  const name = worldName(o);
  const base = worldCacheDir(o.version, o.seed);
  const dir = join(base, name);
  const metaFile = join(dir, "hyper-world.json");
  if (!existsSync(metaFile) && existsSync(worldTar(o))) {
    log(`unpacking ${worldTar(o)}`);
    mkdirSync(base, { recursive: true });
    rmSync(dir, { recursive: true, force: true });
    const r = Bun.spawnSync(IS_WIN ? [WIN_TAR, "-xzf", worldTar(o), "-C", base] : ["tar", "-xzf", worldTar(o), "-C", base], { stderr: "pipe" });
    if (r.exitCode !== 0) throw new Error(`could not unpack ${worldTar(o)}: ${r.stderr.toString()}`);
  }
  if (existsSync(metaFile)) return { dir, sites: JSON.parse(readFileSync(metaFile, "utf8")).sites, name };
  log(`no pregenerated ${name} world; generating it on this machine (use the pool: bun tools/client-bench.ts world in compute --cloud)`);
  return world(o);
}

async function waitForIdleGpu() {
  // On the GPU box: someone else using the GPU (Jon playing) means wait; never touch their process.
  for (let quiet = 0; quiet < 10;) {
    const g = gpuStatus();
    if (!g) return;
    if (g.util < 15) quiet++;
    else {
      if (quiet === 0) log(`GPU busy (${g.util}% on ${g.name}); waiting for it to go idle`);
      quiet = 0;
    }
    await Bun.sleep(1000);
  }
}

/** One client run's directory name under .runs/client/<run>/ (runs from before multi-rd have no rd in the name). */
const runDir = (meta: { rds?: number[] }, cfg: string, rd: number, rep: number) => (meta.rds ? `${cfg}-rd${rd}-r${rep}` : `${cfg}-r${rep}`);

async function run(o: Opts) {
  const ctx = await setup(o);
  const tpl = await template(o);
  const path = scenePath(o.scene, Math.round(o.holdSecs * 20), tpl.sites);
  const runId = `${new Date().toISOString().slice(0, 10)}-${o.tag}-${o.version}`;
  const resDir = join(RESULTS, runId);
  mkdirSync(join(resDir, "shots"), { recursive: true });
  mkdirSync(join(RUNS, runId, "frames"), { recursive: true });
  const meta = {
    runId, version: o.version, host: hostname(), os: process.platform, configs: o.configs, repeats: o.repeats, size: `${o.w}x${o.h}`,
    scene: o.scene, rds: o.rds, renderDistance: o.rds[0], maxFps: o.maxFps, world: tpl.name, sites: tpl.sites, holdSecs: o.holdSecs, seed: o.seed, cores: o.cores, memGB: o.memGB,
    java: ctx.java, fabricLoader: ctx.fabric?.loader, mods: Object.fromEntries(Object.entries(ctx.mods).map(([k, m]) => [k, m.version])), gpu: gpuStatus()?.name ?? null,
    histEdgesMs: HIST_EDGES, path, timingValid: IS_WIN && !!gpuStatus(), started: new Date().toISOString(),
  };
  writeFileSync(join(resDir, "run.json"), JSON.stringify(meta, null, 1));
  const popin = new Set(path.segs.filter((s) => s.popin).map((s) => s.name));
  const { steps } = shotLabels(path);
  const summary: string[] = [];
  // Interleave: every config at every render distance once per repeat, so drift on a shared box hits all of them alike.
  for (let rep = 1; rep <= o.repeats; rep++) {
    for (const rd of o.rds) {
      for (const cfg of o.configs) {
        if (IS_WIN) await waitForIdleGpu();
        log(`${cfg} rd ${rd} rep ${rep}/${o.repeats}`);
        const name = runDir(meta, cfg, rd, rep);
        const dir = join(RUNS, runId, name);
        const r = await runClient(ctx, cfg, dir, tpl.dir, path, o.shots !== "none", rd);
        const text = existsSync(r.probe) ? readFileSync(r.probe, "utf8") : "";
        // Per-frame logs stay out of git: .runs/client/<run>/frames.
        writeFileSync(join(RUNS, runId, "frames", `${name}.jsonl.gz`), gzipSync(text));
        const p = parse(text);
        const info = Object.assign({}, ...p.info);
        const segs = segments(p, popin);
        // A pop-in scene that streamed no terrain means the camera never reached new ground (a failed teleport): say so loudly.
        for (const s of segs) if (popin.has(s.segment as string) && s.segment !== "stop-fast" && !s.stream_MB) log(`  WARNING ${cfg}: ${s.segment} streamed no terrain; did the camera move?`);
        for (const s of segs) {
          // GPU busy per frame = share of the segment the GPU was executing × mean frame time (gpu_p50 is the GPU's frame period, not its busy time).
          const g = segGpu(r, s.segment as string);
          const busy = g && typeof s.fps === "number" ? Math.round((g.gpu_util / 100) * (1000 / s.fps) * 1000) / 1000 : null;
          summary.push(JSON.stringify({ run: runId, config: cfg, rd, rep, ok: r.ok, ...s, ...(g ?? {}), gpu_busy_ms: busy }));
        }
        // Pop-in seen on screen (GL readback only): each step shot vs its segment's settled checkpoint, % pixels off by > 8/255.
        const converge: Record<string, number> = {};
        for (const st of steps) {
          const a = r.shots[st.label], b = r.shots[st.seg];
          if (a && b) converge[st.label] = diff(decodePng(readFileSync(a)), decodePng(readFileSync(b))).pctOver8;
        }
        const whole = p.frames.length > 2 ? frameStats(p.frames, p.threads) : null;
        summary.push(JSON.stringify({ run: runId, config: cfg, rd, rep, ok: r.ok, reason: r.reason, segment: "_run", renderer: info.glRenderer ?? null, glVersion: info.glVersion ?? null, frameKind: info.frameKind ?? null, hooks: p.hooks.length, notes: p.notes, settle: r.settle, converge, modLines: r.modLines, gpuSamples: r.gpuSamples.length, topThreads: topThreads(p), callers: Object.fromEntries(Object.entries(p.callers).sort((a, b) => b[1] - a[1]).slice(0, 30)), ...(whole ?? {}) }));
        // Small previews go in git (rep 1: checkpoints, plus vanilla's pop-in steps); full-size shots stay in .runs.
        if (rep === 1) {
          for (const [label, f] of Object.entries(r.shots)) {
            if (label.endsWith("-b") || (steps.some((s) => s.label === label) && !cfg.startsWith("vanilla"))) continue;
            writeFileSync(join(resDir, "shots", `${cfg}-rd${rd}-${label}.png`), encodePng(shrink(decodePng(readFileSync(f)), 4)));
          }
        }
        if (o.jfr && existsSync(join(dir, "path.jfr"))) {
          mkdirSync(join(resDir, "profile"), { recursive: true });
          writeFileSync(join(resDir, "profile", `${name}.json`), JSON.stringify(summarize(join(dir, "path.jfr"), ctx.java, segWindows(p)), null, 1));
        }
        log(`  ${cfg} rd ${rd} rep ${rep}: ${r.ok ? "ok" : "FAILED"} (${r.reason}); ${p.frames.length} frames, ${segs.length} segments`);
        writeFileSync(join(resDir, "summary.jsonl"), summary.join("\n") + "\n");
      }
    }
  }
  await parity(runId);
  means(runId);
  report(runId);
  tables(resDir);
}

/** Each config × render distance × segment averaged over its repeats -> results/client/<run>/means.jsonl (ranges kept for p50, p99, GPU busy, pop-in). */
function means(runId: string) {
  const meta = JSON.parse(readFileSync(join(RESULTS, runId, "run.json"), "utf8"));
  const rows = readFileSync(join(RESULTS, runId, "summary.jsonl"), "utf8").trim().split("\n").map((l) => JSON.parse(l));
  const keys = ["fps", "ft_p50", "ft_p95", "ft_p99", "ft_p999", "ft_max", "over144_pct", "over60_pct", "cpu_mean", "gpu_util", "gpu_busy_ms", "calls", "drawCalls", "draws",
    "stream_MB", "still_streaming", "drawn50_ms", "drawn90_ms", "drawn99_ms", "drawn100_ms"];
  const ranged = new Set(["ft_p50", "ft_p99", "gpu_busy_ms", "drawn90_ms", "drawn100_ms"]);
  const avg = (xs: number[]) => xs.reduce((a, b) => a + b, 0) / xs.length;
  const out: string[] = [];
  const rdOf = (r: { rd?: number }) => r.rd ?? meta.renderDistance;
  const keysOf = [...new Set(rows.filter((r) => r.segment !== "_run").map((r) => `${r.config}\u0000${rdOf(r)}\u0000${r.segment}`))];
  for (const key of keysOf) {
    const [config, rdS, segment] = key.split("\u0000");
    const rs = rows.filter((r) => r.config === config && String(rdOf(r)) === rdS && r.segment === segment);
    const o: Record<string, unknown> = { config, rd: +rdS, segment, n: rs.length };
    for (const k of keys) {
      const v = rs.map((r) => r[k]).filter((x): x is number => typeof x === "number");
      if (!v.length && k.startsWith("drawn")) continue;
      if (!v.length && (k === "stream_MB" || k === "still_streaming")) continue;
      o[k] = v.length ? +avg(v).toFixed(3) : null;
      if (ranged.has(k) && v.length) o[`${k}_range`] = [Math.min(...v), Math.max(...v)];
    }
    o.render_cores = +avg(rs.map((r) => r.cores?.render ?? 0)).toFixed(2);
    o.mesh_cores = +avg(rs.map((r) => r.cores?.mesh ?? 0)).toFixed(2);
    // Summed frame-time histogram over the repeats (edges in run.json histEdgesMs): the downsampled stand-in for per-frame logs.
    const hs = rs.map((r) => r.hist).filter(Array.isArray) as number[][];
    if (hs.length) o.hist = hs[0].map((_, i) => hs.reduce((n, h) => n + (h[i] ?? 0), 0));
    out.push(JSON.stringify(o));
  }
  writeFileSync(join(RESULTS, runId, "means.jsonl"), out.join("\n") + "\n");
  log(`means: ${out.length} config × rd × segment rows -> results/client/${runId}/means.jsonl`);
}

function latest(): string {
  const runs = readdirSync(RESULTS).filter((d) => existsSync(join(RESULTS, d, "summary.jsonl"))).sort((a, b) => statSync(join(RESULTS, b)).mtimeMs - statSync(join(RESULTS, a)).mtimeMs);
  if (!runs.length) throw new Error("no client runs under results/client");
  return runs[0];
}

/** Each config's checkpoint shots vs vanilla-gl rep 1 at the same render distance; vanilla-gl rep 2+ vs rep 1 is the noise floor. Full-size shots from .runs. */
async function parity(runId: string) {
  const meta = JSON.parse(readFileSync(join(RESULTS, runId, "run.json"), "utf8"));
  const rds: number[] = meta.rds ?? [meta.renderDistance];
  const shot = (cfg: string, rd: number, rep: number, label: string) => join(RUNS, runId, runDir(meta, cfg, rd, rep), "shots", `${label}.png`);
  const labels = shotLabels(meta.path as Path).checkpoints;
  const base = "vanilla-gl";
  const lines: string[] = [];
  for (const rd of rds) for (const cfg of meta.configs as string[]) {
    for (let rep = 1; rep <= meta.repeats; rep++) {
      if (cfg === base && rep === 1) continue;
      for (const label of labels) {
        const a = shot(base, rd, 1, label), b = shot(cfg, rd, rep, label);
        const other = runDir(meta, cfg, rd, rep);
        if (!existsSync(a) || !existsSync(b)) {
          lines.push(JSON.stringify({ run: runId, rd, label, base: runDir(meta, base, rd, 1), other, missing: true }));
          continue;
        }
        const A = decodePng(readFileSync(a)), B = decodePng(readFileSync(b));
        const heat: Img = blank(A.w, A.h);
        const d = diff(A, B, heat);
        writeFileSync(join(RUNS, runId, other, "shots", `${label}-vs-${base}.png`), encodePng(heat));
        const kind = cfg === base ? "noise" : "config";
        lines.push(JSON.stringify({ run: runId, rd, label, base: runDir(meta, base, rd, 1), other, kind, ...d }));
        if (cfg !== base && rep === 1) writeFileSync(join(RESULTS, runId, "shots", `${cfg}-rd${rd}-${label}-diff.png`), encodePng(shrink(heat, 4)));
      }
    }
  }
  writeFileSync(join(RESULTS, runId, "parity.jsonl"), lines.join("\n") + "\n");
  log(`parity: ${lines.length} comparisons -> results/client/${runId}/parity.jsonl`);
}

function report(runId: string) {
  const rows = readFileSync(join(RESULTS, runId, "summary.jsonl"), "utf8").trim().split("\n").map((l) => JSON.parse(l));
  const cols = ["config", "rd", "rep", "segment", "fps", "ft_p50", "ft_p99", "ft_max", "over144_pct", "cpu_mean", "gpu_util", "gpu_busy_ms", "calls", "draws", "copy_MBps", "drawn90_ms", "drawn100_ms"];
  console.log(`\nresults/client/${runId}/summary.jsonl`);
  console.log(cols.join("\t") + "\tmesh cores\tserver cores");
  for (const r of rows.filter((r) => r.segment !== "_run")) console.log(cols.map((c) => r[c] ?? "-").join("\t") + `\t${r.cores?.mesh ?? "-"}\t${r.cores?.server ?? "-"}`);
  for (const r of rows.filter((r) => r.segment === "_run")) console.log(`${r.config} rd ${r.rd ?? "-"} r${r.rep}: ${r.ok ? "ok" : "FAILED"} ${r.reason}; renderer ${r.renderer}; frame hook ${r.frameKind}; ${r.hooks} hooked methods; converge ${JSON.stringify(r.converge ?? {})}`);
  const par = join(RESULTS, runId, "parity.jsonl");
  if (existsSync(par)) {
    console.log("\nparity vs vanilla-gl r1 (% pixels off by > 8/255, mean abs diff)");
    for (const l of readFileSync(par, "utf8").split("\n").filter(Boolean).map((x) => JSON.parse(x))) console.log(`${l.other}\t${l.label}\t${l.missing ? "missing" : `${l.pctOver8}%\t${l.meanAbs}\tpsnr ${l.psnr}`}`);
  }
}

/** Seconds-long check of everything a run needs on this OS, without starting the game: JDK, probe build, GPU, hidden launch or Xvfb. */
async function doctor(o: Opts) {
  const res: Record<string, unknown> = { os: process.platform, host: hostname() };
  const v = await versionJson(o.version);
  const java = await fetchJdk(v.javaVersion?.majorVersion ?? 8);
  res.java = java;
  res.probe = await buildProbe(java);
  res.gpu = gpuStatus();
  if (IS_WIN) {
    // A real window (Swing frame, single-file source launch) on the hidden desktop: proves it opens there and never on Jon's screen.
    const dir = join(RUNS, `doctor-${process.pid}`);
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, "Win.java"), 'public class Win { public static void main(String[] a) throws Exception { javax.swing.JFrame f = new javax.swing.JFrame("mchyper-doctor"); f.setSize(320, 240); f.setVisible(true); Thread.sleep(60000); System.exit(0); } }\n');
    const h = launchHidden([java, "Win.java"], dir, `mchyper-doctor-${process.pid}`);
    let wn = { hidden: 0, onScreen: 0 };
    for (let i = 0; i < 400 && h.exitCode() === null; i++) {
      wn = h.windows();
      if (wn.hidden > 0 || wn.onScreen !== 0) break;
      await Bun.sleep(50);
    }
    const code = h.exitCode();
    h.kill();
    rmSync(dir, { recursive: true, force: true });
    res.hiddenLaunch = wn.onScreen !== 0 ? `FAILED: ${wn.onScreen} window(s) on Jon's desktop` : wn.hidden > 0 ? "ok (window on hidden desktop, none on Jon's)" : `failed (no window; exit ${code})`;
  } else {
    const d = await startXvfb(320, 240, join(RUNS, `doctor-${process.pid}`));
    res.xvfb = d.grab() ? "ok" : "no framebuffer";
    d.stop();
    rmSync(join(RUNS, `doctor-${process.pid}`), { recursive: true, force: true });
  }
  res.timingValid = IS_WIN && !!res.gpu && String(res.hiddenLaunch).startsWith("ok");
  console.log(JSON.stringify(res, null, 1));
}

const { cmd, o, rest } = parseArgs(process.argv.slice(2));
if (cmd === "run") await run(o);
else if (cmd === "doctor") await doctor(o);
else if (cmd === "profile") {
  // Re-summarize the JFR recordings of a run (kept in .runs) after changing client-profile.ts.
  const runId = rest[0] ?? latest();
  const java = await fetchJdk((await versionJson(JSON.parse(readFileSync(join(RESULTS, runId, "run.json"), "utf8")).version)).javaVersion?.majorVersion ?? 8);
  mkdirSync(join(RESULTS, runId, "profile"), { recursive: true });
  for (const d of readdirSync(join(RUNS, runId))) {
    const f = join(RUNS, runId, d, "path.jfr");
    const probe = join(RUNS, runId, d, "probe.jsonl");
    const windows = existsSync(probe) ? segWindows(parse(readFileSync(probe, "utf8"))) : [];
    if (existsSync(f)) writeFileSync(join(RESULTS, runId, "profile", `${d}.json`), JSON.stringify(summarize(f, java, windows), null, 1));
  }
  log(`profiles -> results/client/${runId}/profile/`);
}
else if (cmd === "world") await world(o);
else if (cmd === "report") report(rest[0] ?? latest());
else if (cmd === "means") means(rest[0] ?? latest());
else if (cmd === "tables") console.log(tables(join(RESULTS, rest[0] ?? latest())));
else if (cmd === "parity") await parity(rest[0] ?? latest()).then(() => report(rest[0] ?? latest()));
else console.log(readFileSync(import.meta.path, "utf8").split("\n").filter((l) => l.startsWith("//")).join("\n"));
