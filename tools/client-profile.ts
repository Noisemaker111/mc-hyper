// Client bench profiles: JFR execution + native-method samples per thread group, split into driver / game / mod / JDK time and top frames.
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

/** Runs `jfr print` on a recording and aggregates samples by thread group. */
export function summarize(jfrFile: string, java: string): Record<string, unknown> {
  const jfr = join(dirname(java), IS_WIN ? "jfr.exe" : "jfr");
  const r = Bun.spawnSync([jfr, "print", "--events", "jdk.ExecutionSample,jdk.NativeMethodSample", "--stack-depth", "40", jfrFile], { stdout: "pipe", stderr: "pipe", maxBuffer: 2 ** 31 });
  if (r.exitCode !== 0) return { error: r.stderr.toString().slice(0, 400) };
  const groups: Record<string, Bucket> = {};
  let thread = "", native = false, frames: string[] = [], inStack = false;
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
  };
  for (const line of r.stdout.toString().split("\n")) {
    const t = line.trim();
    if (t === "jdk.ExecutionSample {" || t === "jdk.NativeMethodSample {") {
      flush();
      thread = "";
      frames = [];
      native = t.startsWith("jdk.Native");
      inStack = false;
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
  return out;
}
