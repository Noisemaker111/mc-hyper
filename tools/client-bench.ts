// Client benchmark: real Minecraft clients (vanilla GL/Vulkan, Sodium, Sodium+Nvidium) on a seeded world and fixed camera path, per-frame JSONL + screenshot parity.
//
//   bun tools/client-bench.ts run [--version 26.3] [--configs a,b] [--repeats 2] [--size 1280x720] [--rd 8] [--hold 20] [--seed 4242]
//                                 [--cores 3] [--mem 6] [--tag mesa] [--shots xvfb|gl|none] [--jfr]
//                                 --jfr: JFR profile of the camera path per run -> results/client/<run>/profile/ (driver/game/mod split)
//   bun tools/client-bench.ts doctor             seconds-long check (JDK, probe build, GPU, hidden desktop or Xvfb) before a real run
//   bun tools/client-bench.ts report [runId]     per-segment table of a run under results/client/
//   bun tools/client-bench.ts profile [runId]    re-summarize a run's JFR recordings
//   bun tools/client-bench.ts parity [runId]     screenshot diffs against vanilla-gl and vanilla-vs-vanilla noise
//   bun tools/client-bench.ts means [runId]      means.jsonl: each config × segment averaged over repeats (with p50/p99/GPU ranges), the PERF tables' source
//
// Linux (dev-box): each client runs in a systemd --user scope (CPU quota, memory cap) on its own Xvfb with Mesa (llvmpipe / lavapipe):
// correctness and parity only, never timing claims. Windows (Jon's RTX 3070): `compute run --need rtx3070 -- bun tools/client-bench.ts run --tag 3070`
// launches every client on an invisible desktop and waits while the GPU is busy with something it did not start.
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { hostname } from "node:os";
import { join } from "node:path";
import { gzipSync } from "node:zlib";
import { buildProbe, fetchClient, fetchFabric, fetchJdk, fetchModrinth, fetchServer, IS_WIN, rulesAllow, versionJson, type VersionJson } from "./client-fetch.ts";
import { decodePng, diff, encodePng, fromRaw, shrink, blank, type Img } from "./client-image.ts";
import { gpuStatus, launchHidden, scoped, startXvfb, type Display } from "./client-launch.ts";
import { summarize } from "./client-profile.ts";
import { frameStats, parse, segments, topThreads } from "./client-stats.ts";
import { benchPath, copyWorld, createWorld, dataPackFormat, pathTicks, worldCacheDir, writeDatapack, type Path } from "./client-world.ts";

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
  version: string; configs: string[]; repeats: number; w: number; h: number; rd: number; holdSecs: number; seed: string;
  cores: number; memGB: number; tag: string; shots: "xvfb" | "gl" | "none"; port: number; jfr: boolean;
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
    repeats: +get("repeats", "2"), w, h, rd: +get("rd", "8"), holdSecs: +get("hold", IS_WIN ? "10" : "20"), seed: get("seed", "4242"),
    cores: +get("cores", "3"), memGB: +get("mem", "6"), tag: get("tag", IS_WIN ? "gpu" : "mesa"),
    shots: get("shots", IS_WIN ? "gl" : "xvfb") as Opts["shots"], port: +get("port", "26600"),
    jfr: argv.includes("--jfr"),
  };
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

function optionsTxt(rd: number): string {
  return [
    // inactivityFpsLimit "afk" (the default) caps the game at 30 fps after a minute without input: a scripted camera is no input.
    `renderDistance:${rd}`, "simulationDistance:5", "maxFps:260", "enableVsync:false", 'inactivityFpsLimit:"minimized"', "pauseOnLostFocus:false", 'renderClouds:"false"',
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

async function runClient(ctx: Ctx, cfgName: string, dir: string, worldSrc: string, path: Path, shots: boolean): Promise<RunOut> {
  const { o, v } = ctx;
  const cfg = CONFIGS[cfgName];
  rmSync(dir, { recursive: true, force: true });
  const gameDir = join(dir, "game");
  const shotDir = join(dir, "shots");
  mkdirSync(join(gameDir, "saves"), { recursive: true });
  mkdirSync(shotDir, { recursive: true });
  copyWorld(worldSrc, join(gameDir, "saves", "bench"));
  writeDatapack(join(gameDir, "saves", "bench"), path, ctx.format);
  writeFileSync(join(gameDir, "options.txt"), optionsTxt(o.rd));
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

/** Seeded world with the whole path generated: dedicated server creates it, one vanilla client flies the path once and saves on exit. */
async function template(ctx: Ctx, path: Path): Promise<string> {
  const { o } = ctx;
  const base = worldCacheDir(o.version, o.seed);
  const tpl = join(base, `template-rd${o.rd}`);
  if (existsSync(join(tpl, "level.dat"))) return tpl;
  log(`creating world seed ${o.seed} for ${o.version}`);
  const serverJar = await fetchServer(ctx.v);
  const world = await createWorld({ java: ctx.java, serverJar, dir: join(base, "server"), seed: o.seed, port: o.port, datapack: (w) => writeDatapack(w, path, ctx.format), log });
  log("generating the camera path's chunks with one vanilla client pass");
  const prepCfg = ctx.o.configs.find((c) => CONFIGS[c].loader === "vanilla") ?? "vanilla-gl";
  const r = await runClient(ctx, prepCfg, join(RUNS, `prep-${o.version}-${o.seed}`), world, path, false);
  const saved = join(r.dir, "game", "saves", "bench");
  if (!r.ok || !existsSync(join(saved, "level.dat"))) throw new Error(`prep run failed: ${r.reason}; see ${r.dir}`);
  copyWorld(saved, tpl);
  return tpl;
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

async function run(o: Opts) {
  const ctx = await setup(o);
  const path = benchPath(Math.round(o.holdSecs * 20));
  const tpl = await template(ctx, path);
  const runId = `${new Date().toISOString().slice(0, 10)}-${o.tag}-${o.version}`;
  const resDir = join(RESULTS, runId);
  mkdirSync(join(resDir, "frames"), { recursive: true });
  mkdirSync(join(resDir, "shots"), { recursive: true });
  const meta = {
    runId, version: o.version, host: hostname(), os: process.platform, configs: o.configs, repeats: o.repeats, size: `${o.w}x${o.h}`,
    renderDistance: o.rd, holdSecs: o.holdSecs, seed: o.seed, cores: o.cores, memGB: o.memGB, java: ctx.java, fabricLoader: ctx.fabric?.loader,
    mods: Object.fromEntries(Object.entries(ctx.mods).map(([k, m]) => [k, m.version])), gpu: gpuStatus()?.name ?? null,
    path, timingValid: IS_WIN && !!gpuStatus(), started: new Date().toISOString(),
  };
  writeFileSync(join(resDir, "run.json"), JSON.stringify(meta, null, 1));
  const summary: string[] = [];
  // Interleave: every config once per repeat, so drift on a shared box hits all configs alike.
  for (let rep = 1; rep <= o.repeats; rep++) {
    for (const cfg of o.configs) {
      if (IS_WIN) await waitForIdleGpu();
      log(`${cfg} rep ${rep}/${o.repeats}`);
      const dir = join(RUNS, runId, `${cfg}-r${rep}`);
      const r = await runClient(ctx, cfg, dir, tpl, path, o.shots !== "none");
      const text = existsSync(r.probe) ? readFileSync(r.probe, "utf8") : "";
      writeFileSync(join(resDir, "frames", `${cfg}-r${rep}.jsonl.gz`), gzipSync(text));
      const p = parse(text);
      const info = Object.assign({}, ...p.info);
      const segs = segments(p);
      for (const s of segs) {
        // GPU busy per frame = share of the segment the GPU was executing × mean frame time (gpu_p50 is the GPU's frame period, not its busy time).
        const g = segGpu(r, s.segment as string);
        const busy = g && typeof s.fps === "number" ? Math.round((g.gpu_util / 100) * (1000 / s.fps) * 1000) / 1000 : null;
        summary.push(JSON.stringify({ run: runId, config: cfg, rep, ok: r.ok, ...s, ...(g ?? {}), gpu_busy_ms: busy }));
      }
      const whole = p.frames.length > 2 ? frameStats(p.frames, p.threads) : null;
      summary.push(JSON.stringify({ run: runId, config: cfg, rep, ok: r.ok, reason: r.reason, segment: "_run", renderer: info.glRenderer ?? null, glVersion: info.glVersion ?? null, frameKind: info.frameKind ?? null, hooks: p.hooks.length, notes: p.notes, settle: r.settle, modLines: r.modLines, gpuSamples: r.gpuSamples.length, topThreads: topThreads(p), callers: Object.fromEntries(Object.entries(p.callers).sort((a, b) => b[1] - a[1]).slice(0, 30)), ...(whole ?? {}) }));
      // Small previews go in git; full-size shots stay in .runs.
      for (const [label, f] of Object.entries(r.shots)) {
        if (label.endsWith("-b")) continue;
        writeFileSync(join(resDir, "shots", `${cfg}-r${rep}-${label}.png`), encodePng(shrink(decodePng(readFileSync(f)), 4)));
      }
      if (o.jfr && existsSync(join(dir, "path.jfr"))) {
        mkdirSync(join(resDir, "profile"), { recursive: true });
        writeFileSync(join(resDir, "profile", `${cfg}-r${rep}.json`), JSON.stringify(summarize(join(dir, "path.jfr"), ctx.java), null, 1));
      }
      log(`  ${cfg} rep ${rep}: ${r.ok ? "ok" : "FAILED"} (${r.reason}); ${p.frames.length} frames, ${segs.length} segments`);
      writeFileSync(join(resDir, "summary.jsonl"), summary.join("\n") + "\n");
    }
  }
  await parity(runId);
  means(runId);
  report(runId);
}

/** Each config × segment averaged over its repeats -> results/client/<run>/means.jsonl (ranges kept for p50, p99 and GPU busy). */
function means(runId: string) {
  const rows = readFileSync(join(RESULTS, runId, "summary.jsonl"), "utf8").trim().split("\n").map((l) => JSON.parse(l));
  const keys = ["fps", "ft_p50", "ft_p95", "ft_p99", "cpu_mean", "gpu_util", "gpu_busy_ms", "calls", "drawCalls", "draws"];
  const ranged = new Set(["ft_p50", "ft_p99", "gpu_busy_ms"]);
  const avg = (xs: number[]) => xs.reduce((a, b) => a + b, 0) / xs.length;
  const out: string[] = [];
  const pairs = [...new Set(rows.filter((r) => r.segment !== "_run").map((r) => `${r.config}\u0000${r.segment}`))];
  for (const pair of pairs) {
    const [config, segment] = pair.split("\u0000");
    const rs = rows.filter((r) => r.config === config && r.segment === segment);
    const o: Record<string, unknown> = { config, segment, n: rs.length };
    for (const k of keys) {
      const v = rs.map((r) => r[k]).filter((x): x is number => typeof x === "number");
      o[k] = v.length ? +avg(v).toFixed(3) : null;
      if (ranged.has(k) && v.length) o[`${k}_range`] = [Math.min(...v), Math.max(...v)];
    }
    o.render_cores = +avg(rs.map((r) => r.cores?.render ?? 0)).toFixed(2);
    out.push(JSON.stringify(o));
  }
  writeFileSync(join(RESULTS, runId, "means.jsonl"), out.join("\n") + "\n");
  log(`means: ${out.length} config × segment rows -> results/client/${runId}/means.jsonl`);
}

function latest(): string {
  const runs = readdirSync(RESULTS).filter((d) => existsSync(join(RESULTS, d, "summary.jsonl"))).sort((a, b) => statSync(join(RESULTS, b)).mtimeMs - statSync(join(RESULTS, a)).mtimeMs);
  if (!runs.length) throw new Error("no client runs under results/client");
  return runs[0];
}

/** Each config's checkpoint shots vs vanilla-gl rep 1; vanilla-gl rep 2 vs rep 1 is the noise floor. Full-size shots from .runs. */
async function parity(runId: string) {
  const meta = JSON.parse(readFileSync(join(RESULTS, runId, "run.json"), "utf8"));
  const shot = (cfg: string, rep: number, label: string) => join(RUNS, runId, `${cfg}-r${rep}`, "shots", `${label}.png`);
  const labels = (meta.path as Path).segs.filter((s) => s.shotAt !== undefined).map((s) => s.name);
  const base = "vanilla-gl";
  const lines: string[] = [];
  for (const cfg of meta.configs as string[]) {
    for (let rep = 1; rep <= meta.repeats; rep++) {
      if (cfg === base && rep === 1) continue;
      for (const label of labels) {
        const a = shot(base, 1, label), b = shot(cfg, rep, label);
        if (!existsSync(a) || !existsSync(b)) {
          lines.push(JSON.stringify({ run: runId, label, base: `${base}-r1`, other: `${cfg}-r${rep}`, missing: true }));
          continue;
        }
        const A = decodePng(readFileSync(a)), B = decodePng(readFileSync(b));
        const heat: Img = blank(A.w, A.h);
        const d = diff(A, B, heat);
        writeFileSync(join(RUNS, runId, `${cfg}-r${rep}`, "shots", `${label}-vs-${base}.png`), encodePng(heat));
        const kind = cfg === base ? "noise" : "config";
        lines.push(JSON.stringify({ run: runId, label, base: `${base}-r1`, other: `${cfg}-r${rep}`, kind, ...d }));
        if (cfg !== base && rep === 1) writeFileSync(join(RESULTS, runId, "shots", `${cfg}-${label}-diff.png`), encodePng(shrink(heat, 4)));
      }
    }
  }
  writeFileSync(join(RESULTS, runId, "parity.jsonl"), lines.join("\n") + "\n");
  log(`parity: ${lines.length} comparisons -> results/client/${runId}/parity.jsonl`);
}

function report(runId: string) {
  const rows = readFileSync(join(RESULTS, runId, "summary.jsonl"), "utf8").trim().split("\n").map((l) => JSON.parse(l));
  const cols = ["config", "rep", "segment", "fps", "ft_p50", "ft_p95", "ft_p99", "cpu_mean", "gpu_p50", "gpu_util", "gpu_busy_ms", "calls", "drawCalls", "draws", "upload_MBps", "copy_MBps"];
  console.log(`\nresults/client/${runId}/summary.jsonl`);
  console.log(cols.join("\t") + "\tmesh cores\tserver cores");
  for (const r of rows.filter((r) => r.segment !== "_run")) console.log(cols.map((c) => r[c] ?? "-").join("\t") + `\t${r.cores?.mesh ?? "-"}\t${r.cores?.server ?? "-"}`);
  for (const r of rows.filter((r) => r.segment === "_run")) console.log(`${r.config} r${r.rep}: ${r.ok ? "ok" : "FAILED"} ${r.reason}; renderer ${r.renderer}; frame hook ${r.frameKind}; ${r.hooks} hooked methods; settle ${JSON.stringify(Object.fromEntries(Object.entries(r.settle ?? {}).map(([k, v]) => [k, (v as { pctOver8: number }).pctOver8])))}`);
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
    if (existsSync(f)) writeFileSync(join(RESULTS, runId, "profile", `${d}.json`), JSON.stringify(summarize(f, java), null, 1));
  }
  log(`profiles -> results/client/${runId}/profile/`);
}
else if (cmd === "report") report(rest[0] ?? latest());
else if (cmd === "means") means(rest[0] ?? latest());
else if (cmd === "parity") await parity(rest[0] ?? latest()).then(() => report(rest[0] ?? latest()));
else console.log(readFileSync(import.meta.path, "utf8").split("\n").filter((l) => l.startsWith("//")).join("\n"));
