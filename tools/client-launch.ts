// Client bench process control: Linux runs inside a systemd --user cgroup scope on a private Xvfb; Windows runs on an invisible desktop (CreateDesktopW).
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { Subprocess } from "bun";
import { IS_WIN } from "./client-fetch.ts";
import { fromXwd, type Img } from "./client-image.ts";

export type Scoped = { proc: Subprocess; stop: () => void; unit: string };

const live = new Set<() => void>();
let hooked = false;
function onExitStopAll() {
  if (hooked) return;
  hooked = true;
  const all = () => {
    for (const s of live) s();
  };
  process.on("SIGINT", () => {
    all();
    process.exit(130);
  });
  process.on("SIGTERM", () => {
    all();
    process.exit(143);
  });
  process.on("exit", all);
}

let scopesOk: boolean | null = null;
/** systemd user scopes work here (dev-box: yes; a fresh pool VM or container without a user session: no, so the job runs unscoped). */
function userScopes(): boolean {
  if (scopesOk === null) {
    scopesOk = !!Bun.which("systemd-run") && Bun.spawnSync(["systemd-run", "--user", "--scope", "--quiet", "--collect", "true"], { stdout: "ignore", stderr: "ignore" }).exitCode === 0;
    if (!scopesOk) console.log("[client-launch] no systemd user scopes on this machine; processes run without a cgroup cap");
  }
  return scopesOk;
}

/** Starts cmd in its own cgroup scope (CPU quota, memory cap). stop() tears down the whole scope, children included. */
export function scoped(o: { cmd: string[]; cwd: string; env: Record<string, string>; cores: number; memGB: number; unit: string; stdin?: "pipe"; stdoutFile?: string }): Scoped {
  onExitStopAll();
  const env = { ...process.env, ...o.env } as Record<string, string>;
  let cmd = o.cmd;
  if (!IS_WIN && userScopes()) {
    cmd = ["systemd-run", "--user", "--scope", "--quiet", "--collect", "--unit", o.unit,
      "-p", `CPUQuota=${o.cores * 100}%`, "-p", `MemoryMax=${o.memGB}G`, "-p", "MemorySwapMax=0", ...o.cmd];
  }
  const proc = Bun.spawn(cmd, {
    cwd: o.cwd, env, stdin: o.stdin ?? "ignore", windowsHide: true,
    stdout: o.stdoutFile ? Bun.file(o.stdoutFile) : "pipe", stderr: o.stdoutFile ? Bun.file(o.stdoutFile + ".err") : "inherit",
  });
  let stopped = false;
  const stop = () => {
    if (stopped) return;
    stopped = true;
    live.delete(stop);
    if (!IS_WIN && userScopes()) Bun.spawnSync(["systemctl", "--user", "stop", `${o.unit}.scope`], { stderr: "ignore" });
    try {
      proc.kill("SIGKILL");
    } catch { /* already gone */ }
  };
  live.add(stop);
  return { proc, stop, unit: o.unit };
}

export type Display = { env: Record<string, string>; grab: () => Img | null; stop: () => void };

/** A private Xvfb screen exactly the window's size, whose framebuffer is a file we can read (XWD) for API-agnostic screenshots. */
export async function startXvfb(w: number, h: number, fbdir: string): Promise<Display> {
  mkdirSync(fbdir, { recursive: true });
  let n = 140;
  while (existsSync(`/tmp/.X11-unix/X${n}`) || existsSync(`/tmp/.X${n}-lock`)) n++;
  const s = scoped({
    cmd: ["Xvfb", `:${n}`, "-screen", "0", `${w}x${h}x24`, "-fbdir", fbdir, "-nolisten", "tcp", "-noreset", "+extension", "GLX"],
    cwd: fbdir, env: {}, cores: 1, memGB: 1, unit: `hyper-xvfb-${n}-${process.pid}`, stdoutFile: join(fbdir, "xvfb.log"),
  });
  // Ready when the server's socket exists (or it died).
  for (;;) {
    if (existsSync(`/tmp/.X11-unix/X${n}`)) break;
    if (s.proc.exitCode !== null) throw new Error(`Xvfb :${n} exited; see ${join(fbdir, "xvfb.log.err")}`);
    await Bun.sleep(50);
  }
  const fb = join(fbdir, "Xvfb_screen0");
  return {
    env: { DISPLAY: `:${n}` },
    grab: () => (existsSync(fb) ? fromXwd(new Uint8Array(readFileSync(fb))) : null),
    stop: s.stop,
  };
}

/** Windows: runs cmd on a new invisible desktop so the window never appears on Jon's screen. Returns a pollable handle.
 *  windows() counts the process's visible top-level windows on the hidden desktop and on Jon's Default desktop: the run proves
 *  hidden > 0 and onScreen === 0 while the game is up, and kills it the moment onScreen > 0. */
export function launchHidden(cmd: string[], cwd: string, desktopName: string): { pid: number; exitCode: () => number | null; kill: () => void; windows: () => { hidden: number; onScreen: number } } {
  onExitStopAll();
  const { dlopen, FFIType, ptr, JSCallback } = require("bun:ffi") as typeof import("bun:ffi");
  type P = import("bun:ffi").Pointer;
  const user32 = dlopen("user32.dll", {
    CreateDesktopW: { args: [FFIType.ptr, FFIType.ptr, FFIType.ptr, FFIType.u32, FFIType.u32, FFIType.ptr], returns: FFIType.ptr },
    OpenDesktopW: { args: [FFIType.ptr, FFIType.u32, FFIType.i32, FFIType.u32], returns: FFIType.ptr },
    CloseDesktop: { args: [FFIType.ptr], returns: FFIType.i32 },
    EnumDesktopWindows: { args: [FFIType.ptr, FFIType.function, FFIType.i64], returns: FFIType.i32 },
    GetWindowThreadProcessId: { args: [FFIType.ptr, FFIType.ptr], returns: FFIType.u32 },
    IsWindowVisible: { args: [FFIType.ptr], returns: FFIType.i32 },
  });
  const k32 = dlopen("kernel32.dll", {
    CreateProcessW: { args: [FFIType.ptr, FFIType.ptr, FFIType.ptr, FFIType.ptr, FFIType.i32, FFIType.u32, FFIType.ptr, FFIType.ptr, FFIType.ptr, FFIType.ptr], returns: FFIType.i32 },
    GetExitCodeProcess: { args: [FFIType.ptr, FFIType.ptr], returns: FFIType.i32 },
    TerminateProcess: { args: [FFIType.ptr, FFIType.u32], returns: FFIType.i32 },
    CloseHandle: { args: [FFIType.ptr], returns: FFIType.i32 },
    WaitForSingleObject: { args: [FFIType.ptr, FFIType.u32], returns: FFIType.u32 },
    GetLastError: { args: [], returns: FFIType.u32 },
  });
  const w = (s: string) => Buffer.from(s + "\0", "utf16le");
  const deskName = w(desktopName);
  const GENERIC_ALL = 0x10000000;
  const desk = user32.symbols.CreateDesktopW(ptr(deskName), null, null, 0, GENERIC_ALL, null);
  if (!desk) throw new Error(`CreateDesktopW failed: ${k32.symbols.GetLastError()}`);
  const si = new Uint8Array(104);
  const sdv = new DataView(si.buffer);
  sdv.setUint32(0, 104, true);
  const lpDesktop = w(`WinSta0\\${desktopName}`);
  sdv.setBigUint64(16, BigInt(ptr(lpDesktop)), true);
  const pi = new Uint8Array(24);
  const quote = (a: string) => (/[\s"]/.test(a) ? `"${a.replace(/(\\*)"/g, '$1$1\\"').replace(/(\\+)$/, "$1$1")}"` : a);
  const line = w(cmd.map(quote).join(" "));
  const cwdW = w(cwd);
  const CREATE_NO_WINDOW = 0x08000000;
  const ok = k32.symbols.CreateProcessW(null, ptr(line), null, null, 0, CREATE_NO_WINDOW, null, ptr(cwdW), ptr(si), ptr(pi));
  if (!ok) {
    const err = k32.symbols.GetLastError();
    user32.symbols.CloseDesktop(desk);
    throw new Error(`CreateProcessW failed: ${err}`);
  }
  const pdv = new DataView(pi.buffer);
  const hProcess = Number(pdv.getBigUint64(0, true)) as unknown as P;
  k32.symbols.CloseHandle(Number(pdv.getBigUint64(8, true)) as unknown as P); // thread handle: unused
  const pid = pdv.getUint32(16, true);
  const codeBuf = new Uint8Array(4);
  const exitCode = () => {
    k32.symbols.GetExitCodeProcess(hProcess, ptr(codeBuf));
    const c = new DataView(codeBuf.buffer).getUint32(0, true);
    return c === 259 ? null : c;
  };
  // Visible top-level windows of pid on a desktop (EnumDesktopWindows; DESKTOP_READOBJECTS | DESKTOP_ENUMERATE to open Default).
  const pidBuf = new Uint32Array(1);
  let count = 0;
  const cb = new JSCallback((hwnd: P) => {
    user32.symbols.GetWindowThreadProcessId(hwnd, ptr(pidBuf));
    if (pidBuf[0] === pid && user32.symbols.IsWindowVisible(hwnd)) count++;
    return 1;
  }, { args: [FFIType.ptr, FFIType.i64], returns: FFIType.i32 });
  const onDesk = (d: P) => {
    count = 0;
    user32.symbols.EnumDesktopWindows(d, cb.ptr, 0);
    return count;
  };
  const defaultName = w("Default");
  const windows = () => {
    const def = user32.symbols.OpenDesktopW(ptr(defaultName), 0, 0, 0x0001 | 0x0040);
    const onScreen = def ? onDesk(def) : -1;
    if (def) user32.symbols.CloseDesktop(def);
    return { hidden: onDesk(desk), onScreen };
  };
  let closed = false;
  const kill = () => {
    if (closed) return;
    closed = true;
    live.delete(kill);
    if (exitCode() === null) {
      k32.symbols.TerminateProcess(hProcess, 1);
      k32.symbols.WaitForSingleObject(hProcess, 10_000); // termination is async: wait until it has let go of its files
    }
    k32.symbols.CloseHandle(hProcess);
    user32.symbols.CloseDesktop(desk);
    cb.close();
  };
  live.add(kill);
  return { pid, exitCode: () => (closed ? 1 : exitCode()), kill, windows };
}

/** NVIDIA GPU utilisation and memory (null without nvidia-smi). Used to wait while someone else (Jon playing) uses the GPU. */
export function gpuStatus(): { util: number; usedMB: number; name: string } | null {
  if (!Bun.which("nvidia-smi")) return null;
  const r = Bun.spawnSync(["nvidia-smi", "--query-gpu=utilization.gpu,memory.used,name", "--format=csv,noheader,nounits"], { stderr: "ignore" });
  if (r.exitCode !== 0) return null;
  const [util, used, ...name] = r.stdout.toString().trim().split("\n")[0].split(",").map((s) => s.trim());
  return { util: +util, usedMB: +used, name: name.join(",") };
}
