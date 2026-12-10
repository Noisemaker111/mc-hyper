// Client bench profiles: JFR execution + native-method samples per thread group, split into driver / game / mod / JDK time, top frames, and per-segment render-thread stages.
import { join, dirname } from "node:path";
import { IS_WIN } from "./client-fetch.ts";
import { threadGroup } from "./client-stats.ts";

type Bucket = { samples: number; native: number; kinds: Record<string, number>; self: Record<string, number>; inclusive: Record<string, number> };

/** What a stack is doing, from its frames' packages (library and loader packages, never game class names). */
function kind(frames: string[]): string {
  // LWJGL's generic JNI trampolines (Vulkan, SDL) sit above the API method; classify by the first frame below them.
  const top = frames.find((f) => !/^(org\.lwjgl\.system\.JNI|hyperprobe)/.test(f)) ?? "";
  if (/^org\.lwjgl\.(opengl|vulkan)\./.test(top)) return "driver (GL/VK call)";
  if (/^org\.lwjgl\.(sdl|glfw)\./.test(top)) return "window/swap";
  if (/^org\.lwjgl\./.test(top)) return "lwjgl other";
  const firstOwn = frames.find((f) => !/^(java|jdk|sun|com\.sun)\./.test(f)) ?? "";
  if (/^(net\.caffeinemc|me\.jellysquid)\./.test(firstOwn)) return "sodium";
  if (/^me\.cortex\./.test(firstOwn)) return "nvidium";
  if (/^(net\.minecraft|com\.mojang)\./.test(firstOwn)) return "game";
  if (/^(org\.joml|it\.unimi|com\.google)\./.test(firstOwn)) return "game libs";
  if (/^hyperprobe/.test(firstOwn)) return "probe";
  return frames.length && firstOwn === "" ? "jdk" : "other";
}

/**
 * Which render stage a render-thread stack belongs to, from any frame on it (first rule that matches wins). This is a measurement
 * label, not patch logic: it reads the game's and Sodium's own package and class words. "models" is the batched model submit that
 * 26.x shares between entities and block entities (FeatureRenderDispatcher / ModelFeatureRenderer): in a mob scene it is entity
 * time, in the storage room block-entity time.
 */
const STAGES: [string, RegExp][] = [
  ["block entities", /blockentity|BlockEntity/],
  ["meshing (compile/upload)", /SectionCompiler|ChunkBuilder|[Cc]ompileSection|uploadTerrain|[Uu]pload(Chunk|Section|Mesh)|processChunkBuild|ChunkJobResult|BuilderTask|RebuildTask|SortTask|scheduleRebuild|SectionRenderDispatcher\.(lock|unlock)/],
  ["models (entity/BE submit)", /FeatureRenderDispatcher|ModelFeatureRenderer|SubmitNode|ModelPart|immediate\.model\./],
  ["entities", /\.entity\.|Entity(Render|Model)|EntityRenderDispatcher|[Ee]xtract(Visible)?Entit|renderEntit|LivingEntity/],
  ["terrain (cull + draw)", /prepareChunkRender|ChunkSectionsToRender|SectionOcclusionGraph|chunk\.|RenderSection|ChunkRenderer|LevelRenderer\.(renderSectionLayer|drawSection|setupRender|cullTerrain)|sodium\.client\.render\.(chunk|viewport)/],
  ["particles", /[Pp]article/],
  ["sky/weather/fog", /Sky|Weather|Fog|Cloud/],
  ["gui/hud", /\.gui\.|Gui(Graphics|Renderer)|Screen/],
];

/**
 * Driver first: a sample inside a GL/VK call or present is driver time whoever called it (vanilla GL's glGetError, where NVIDIA's
 * threaded driver makes the caller wait, sits under whichever stage syncs first, so charging it to that stage would mislead).
 * Everything else is Java time in the first stage that matches.
 */
const isDriver = (k: string) => k === "driver (GL/VK call)" || k === "window/swap" || k === "lwjgl other";

function javaStage(frames: string[]): string {
  for (const [name, re] of STAGES) if (frames.some((f) => re.test(f))) return name;
  return "other";
}

const DRIVER = "driver (GL/VK calls, present)";
/** The game's frame cap waits on the render thread (it spins in Java), so under --max-fps it is its own stage, never "work". */
export const IDLE = "idle (frame cap wait)";
const stage = (frames: string[], k: string) => (frames.some((f) => /FramerateLimiter|limitDisplayFPS/.test(f)) ? IDLE : isDriver(k) ? DRIVER : javaStage(frames));

export type Window = { name: string; fromWall?: number; toWall?: number };

/** jfr print's "startTime = 14:41:58.123 (2026-12-10)" in this machine's local time -> epoch ms. */
function startMs(t: string): number | null {
  const m = /= (\d\d:\d\d:\d\d(?:\.\d+)?) \((\d{4}-\d\d-\d\d)\)/.exec(t);
  return m ? new Date(`${m[2]}T${m[1]}`).getTime() : null;
}

/** Runs `jfr print` on a recording and aggregates samples by thread group; with windows, also splits render-thread samples per segment by stage. */
export function summarize(jfrFile: string, java: string, windows: Window[] = []): Record<string, unknown> {
  const jfr = join(dirname(java), IS_WIN ? "jfr.exe" : "jfr");
  const r = Bun.spawnSync([jfr, "print", "--events", "jdk.ExecutionSample,jdk.NativeMethodSample", "--stack-depth", "64", jfrFile], { stdout: "pipe", stderr: "pipe", maxBuffer: 2 ** 31 });
  if (r.exitCode !== 0) return { error: r.stderr.toString().slice(0, 400) };
  const groups: Record<string, Bucket> = {};
  const segs: Record<string, { samples: number; stages: Record<string, { all: number; driver: number }>; kinds: Record<string, number>; self: Record<string, number> }> = {};
  let thread = "", native = false, frames: string[] = [], inStack = false, at: number | null = null;
  const flush = () => {
    if (!thread) return;
    const g = threadGroup(thread);
    const b = (groups[g] ??= { samples: 0, native: 0, kinds: {}, self: {}, inclusive: {} });
    b.samples++;
    if (native) b.native++;
    const k = kind(frames);
    b.kinds[k] = (b.kinds[k] ?? 0) + 1;
    if (frames[0]) b.self[frames[0]] = (b.self[frames[0]] ?? 0) + 1;
    for (const f of new Set(frames)) b.inclusive[f] = (b.inclusive[f] ?? 0) + 1;
    if (g === "render" && at !== null) {
      const w = windows.find((x) => x.fromWall !== undefined && x.toWall !== undefined && at! >= x.fromWall && at! < x.toWall);
      if (w) {
        const s = (segs[w.name] ??= { samples: 0, stages: {}, kinds: {}, self: {} });
        s.samples++;
        const st = (s.stages[stage(frames, k)] ??= { all: 0, driver: 0 });
        st.all++;
        // Driver time is also tallied by the stage that made the call (stored under "driver by: <stage>").
        if (isDriver(k)) ((s.stages[`driver by: ${javaStage(frames)}`] ??= { all: 0, driver: 0 }).driver++);
        s.kinds[k] = (s.kinds[k] ?? 0) + 1;
        const own = frames.find((f) => !/^(java|jdk|org\.lwjgl|hyperprobe)/.test(f));
        if (own) s.self[own] = (s.self[own] ?? 0) + 1;
      }
    }
  };
  for (const line of r.stdout.toString().split("\n")) {
    const t = line.trim();
    if (t === "jdk.ExecutionSample {" || t === "jdk.NativeMethodSample {") {
      flush();
      thread = "";
      frames = [];
      native = t.startsWith("jdk.Native");
      inStack = false;
      at = null;
    } else if (t.startsWith("startTime = ")) {
      at = startMs(t);
    } else if (t.startsWith("sampledThread = ")) {
      thread = /"([^"]*)"/.exec(t)?.[1] ?? "";
    } else if (t.startsWith("stackTrace = [")) {
      inStack = true;
    } else if (inStack) {
      if (t === "]") inStack = false;
      else if (t !== "...") frames.push(t.replace(/\(.*$/, ""));
    }
  }
  flush();
  const top = (m: Record<string, number>, n: number, total: number) =>
    Object.entries(m).sort((a, b) => b[1] - a[1]).slice(0, n).map(([k, v]) => [k, +((100 * v) / total).toFixed(1)]);
  const out: Record<string, unknown> = {};
  for (const [g, b] of Object.entries(groups).sort((a, c) => c[1].samples - a[1].samples)) {
    out[g] = {
      samples: b.samples, nativeShare: +((100 * b.native) / b.samples).toFixed(1),
      kinds: Object.fromEntries(top(b.kinds, 12, b.samples)), self: top(b.self, 15, b.samples),
      inclusive: top(Object.fromEntries(Object.entries(b.inclusive).filter(([k]) => !/^(java|jdk)\./.test(k))), 25, b.samples),
    };
  }
  // Per segment, render thread: % of samples per stage (driver first, then Java by stage), and the driver's % split by the stage that called it.
  const pctOf = (n: number, of: number) => +((100 * n) / of).toFixed(1);
  out.renderSegments = Object.fromEntries(Object.entries(segs).map(([name, s]) => [name, {
    samples: s.samples,
    stages: Object.fromEntries(Object.entries(s.stages).filter(([k]) => !k.startsWith("driver by: ")).sort((a, b) => b[1].all - a[1].all).map(([k, v]) => [k, pctOf(v.all, s.samples)])),
    driverBy: Object.fromEntries(Object.entries(s.stages).filter(([k]) => k.startsWith("driver by: ")).sort((a, b) => b[1].driver - a[1].driver).map(([k, v]) => [k.slice(11), pctOf(v.driver, s.samples)])),
    kinds: Object.fromEntries(top(s.kinds, 8, s.samples)),
    topOwnFrames: top(s.self, 8, s.samples),
  }]));
  return out;
}
