// Universal multi-pack drop-in smoke harness helpers:
// read-only directory snapshotting, doctor output parsing, live server
// readiness & wire-client probing, and compact <=2 KB summary tables.
import {
  closeSync,
  openSync,
  readSync,
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  rmSync,
  statSync,
} from "node:fs";
import { createServer, connect, type AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { basename, dirname, isAbsolute, join, relative, resolve } from "node:path";
import { ROOT } from "./machine.ts";

export type SmokeLoader = "vanilla" | "neoforge" | "fabric";
export type SmokeProtocol = 767 | 763 | 340;

export type DropInSmokeConfig = {
  packs: string[];
  world?: string;
  loader: SmokeLoader;
  protocol?: SmokeProtocol;
  fml?: boolean;
  fml3?: boolean;
  testDim?: string;
  liveTick?: boolean;
  clients: number;
  aotLimit: number;
  command: string;
  binary?: string;
  cacheDir?: string;
  jsonPath?: string;
  help: boolean;
  timeoutMs?: number;
};

export type SnapshotEntry = {
  size: number;
  mtimeMs: number;
  sha256: string;
};

export type DirSnapshot = Map<string, SnapshotEntry>;

export type DirDiff = {
  added: string[];
  removed: string[];
  modified: string[];
  clean: boolean;
};

export type DoctorMetrics = {
  mods: number | null;
  plugins: number | null;
  activeFamilies: string | null;
  superseded: number | null;
  yielded: number | null;
  suppressedMixins: number | null;
  verdict: string | null;
};

export type SmokeRow = {
  pack: string;
  packLabel: string;
  loader: SmokeLoader;
  protocol?: SmokeProtocol;
  fml?: boolean;
  fmlMods?: number | null;
  fml3?: boolean;
  fml3Mods?: number | null;
  testDim?: string;
  dimOk?: boolean;
  dimName?: string;
  liveTick?: boolean;
  doctor: DoctorMetrics;
  doctorOk: boolean;
  probeOk: boolean;
  probeMs: number;
  moveOk: boolean;
  chestOk: boolean;
  cmdOk: boolean;
  readOnlyClean: boolean;
  diff: DirDiff;
  status: "PASS" | "FAIL";
  port?: number;
  error?: string;
};

export type DropInSmokeResult = {
  ok: boolean;
  binary: string;
  elapsedMs: number;
  rows: SmokeRow[];
};

export class ArgError extends Error {
  readonly exitCode = 2;
}

export const USAGE =
  "Usage: bun tools/dropin-smoke.ts --pack <dir> [--pack <dir>...] [--world <dir>] [--protocol <767|763|340>] [--fml] [--fml3] [--loader vanilla|neoforge|fabric] [--clients <n>] [--aot-limit <n>] [--test-dim <name>] [--live-tick] [--command <cmd>] [--binary <path>] [--cache-dir <dir>] [--json <path>] [--help]";

const VALID_LOADERS = new Set<SmokeLoader>(["vanilla", "neoforge", "fabric"]);
const TABLE_HEADER = "pack | proto | doctor | probe_ms | dim | read_only | status";

function parseNonNegInt(raw: string, flag: string, min: number): number {
  if (!/^\d+$/.test(raw)) throw new ArgError(`${flag} expects an integer >= ${min}, got: ${raw}`);
  const n = Number(raw);
  if (!Number.isSafeInteger(n) || n < min) {
    throw new ArgError(`${flag} expects an integer >= ${min}, got: ${raw}`);
  }
  return n;
}

export function parseDropInSmokeArgs(argv: string[]): DropInSmokeConfig {
  const config: DropInSmokeConfig = {
    packs: [],
    loader: "neoforge",
    protocol: 767,
    fml: false,
    fml3: false,
    liveTick: false,
    clients: 2,
    aotLimit: 2,
    command: "/tps",
    help: false,
  };

  const needValue = (flag: string, i: number): [string, number] => {
    const next = argv[i + 1];
    if (next === undefined) throw new ArgError(`${flag} requires a value`);
    return [next, i + 1];
  };

  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--help" || a === "-h") {
      config.help = true;
    } else if (a === "--pack") {
      const [v, ni] = needValue(a, i);
      i = ni;
      if (!v.trim()) throw new ArgError("--pack requires a non-empty directory");
      config.packs.push(v);
    } else if (a === "--world") {
      const [v, ni] = needValue(a, i);
      i = ni;
      if (!v.trim()) throw new ArgError("--world requires a non-empty directory");
      config.world = v;
    } else if (a === "--protocol") {
      const [v, ni] = needValue(a, i);
      i = ni;
      if (!/^\d+$/.test(v) || (Number(v) !== 767 && Number(v) !== 763 && Number(v) !== 340)) {
        throw new ArgError(`--protocol must be 767|763|340, got: ${v}`);
      }
      config.protocol = Number(v) as SmokeProtocol;
    } else if (a === "--fml") {
      config.fml = true;
    } else if (a === "--fml3") {
      config.fml3 = true;
    } else if (a === "--test-dim") {
      const [v, ni] = needValue(a, i);
      i = ni;
      if (!v.trim()) throw new ArgError("--test-dim requires a non-empty dimension name");
      config.testDim = v.trim();
    } else if (a === "--live-tick") {
      config.liveTick = true;
    } else if (a === "--loader") {
      const [v, ni] = needValue(a, i);
      i = ni;
      if (!VALID_LOADERS.has(v as SmokeLoader)) {
        throw new ArgError(`--loader must be vanilla|neoforge|fabric, got: ${v}`);
      }
      config.loader = v as SmokeLoader;
    } else if (a === "--clients") {
      const [v, ni] = needValue(a, i);
      i = ni;
      config.clients = parseNonNegInt(v, a, 1);
    } else if (a === "--aot-limit") {
      const [v, ni] = needValue(a, i);
      i = ni;
      config.aotLimit = parseNonNegInt(v, a, 0);
    } else if (a === "--command") {
      const [v, ni] = needValue(a, i);
      i = ni;
      if (!v.trim()) throw new ArgError("--command requires a non-empty command");
      config.command = v;
    } else if (a === "--binary") {
      const [v, ni] = needValue(a, i);
      i = ni;
      if (!v.trim()) throw new ArgError("--binary requires a non-empty path");
      config.binary = v;
    } else if (a === "--cache-dir") {
      const [v, ni] = needValue(a, i);
      i = ni;
      if (!v.trim()) throw new ArgError("--cache-dir requires a non-empty path");
      config.cacheDir = v;
    } else if (a === "--json") {
      const [v, ni] = needValue(a, i);
      i = ni;
      if (!v.trim()) throw new ArgError("--json requires a non-empty path");
      config.jsonPath = v;
    } else if (a.startsWith("-")) {
      throw new ArgError(`unknown flag: ${a}`);
    } else {
      throw new ArgError(`unexpected positional argument: ${a}`);
    }
  }

  if (!config.help) {
    if (config.packs.length === 0) {
      throw new ArgError("at least one --pack <dir> is required");
    }
    if (config.world !== undefined && config.packs.length > 1) {
      throw new ArgError("--world is only supported with a single --pack");
    }
  }
  return config;
}

/** Recursively snapshots regular files inside `dir`, skipping symlinks safely. */
export function snapshotDirTree(dir: string): DirSnapshot {
  const root = resolve(dir);
  let rootStat;
  try {
    rootStat = lstatSync(root);
  } catch {
    throw new Error(`pack directory does not exist: ${dir}`);
  }
  if (!rootStat.isDirectory()) {
    throw new Error(`pack path is not a directory: ${dir}`);
  }

  const out: DirSnapshot = new Map();
  const buffer = Buffer.allocUnsafe(256 * 1024);
  function digest(file: string): string {
    const hash = new Bun.CryptoHasher("sha256");
    const fd = openSync(file, "r");
    try {
      for (;;) {
        const n = readSync(fd, buffer, 0, buffer.length, null);
        if (!n) return hash.digest("hex");
        hash.update(buffer.subarray(0, n));
      }
    } finally {
      closeSync(fd);
    }
  }
  const walk = (cur: string): void => {
    const entries = readdirSync(cur, { withFileTypes: true }).sort((a, b) =>
      a.name < b.name ? -1 : a.name > b.name ? 1 : 0,
    );
    for (const entry of entries) {
      if (entry.isSymbolicLink()) continue;
      const full = join(cur, entry.name);
      const st = lstatSync(full);
      if (st.isSymbolicLink()) continue;
      if (st.isDirectory()) {
        walk(full);
      } else if (st.isFile()) {
        const rel = relative(root, full).replaceAll("\\", "/");
        out.set(rel, { size: st.size, mtimeMs: st.mtimeMs, sha256: digest(full) });
      }
    }
  };
  walk(root);
  return out;
}

/** Compares two directory snapshots and reports any added, removed, or modified files. */
export function diffDirSnapshots(before: DirSnapshot, after: DirSnapshot): DirDiff {
  const added: string[] = [];
  const removed: string[] = [];
  const modified: string[] = [];

  for (const [key, b] of before) {
    const a = after.get(key);
    if (!a) {
      removed.push(key);
    } else if (a.size !== b.size || a.mtimeMs !== b.mtimeMs || a.sha256 !== b.sha256) {
      modified.push(key);
    }
  }
  for (const key of after.keys()) {
    if (!before.has(key)) added.push(key);
  }

  added.sort();
  removed.sort();
  modified.sort();
  return {
    added,
    removed,
    modified,
    clean: added.length === 0 && removed.length === 0 && modified.length === 0,
  };
}

function matchInt(text: string, patterns: RegExp[]): number | null {
  for (const re of patterns) {
    const m = text.match(re);
    if (m) {
      const n = Number(m[1]);
      if (Number.isFinite(n)) return n;
    }
  }
  return null;
}

/** Extracts doctor metrics from `mchyper-server --doctor` stdout. */
export function parseDoctorOutput(stdout: string): DoctorMetrics {
  const activeMatch = stdout.match(/\bactive_families=([^\s]+)/);
  const verdictMatch = stdout.match(/\bverdict=([^\s]+)/);
  return {
    mods: matchInt(stdout, [/\bmods=(\d+)/, /\bjars=(\d+)/]),
    plugins: matchInt(stdout, [/\bplugins=(\d+)/]),
    activeFamilies: activeMatch ? activeMatch[1] : null,
    superseded: matchInt(stdout, [/\bsuperseded=(\d+)/]),
    yielded: matchInt(stdout, [/\byielded=(\d+)/]),
    suppressedMixins: matchInt(stdout, [/\bsuppressed_mixins=(\d+)/]),
    verdict: verdictMatch ? verdictMatch[1] : null,
  };
}

/** Fail-closed doctor verdict: exit 0 AND a parsed active_families count greater than zero. */
export function doctorCheckPassed(exitCode: number, doctor: DoctorMetrics): boolean {
  if (exitCode !== 0 || doctor.activeFamilies === null) return false;
  const active = Number.parseInt(doctor.activeFamilies, 10);
  return Number.isFinite(active) && active > 0;
}

/** Derives a pack display label; if basename is "server", uses its parent folder name. */
export function derivePackLabel(packDir: string): string {
  const cleaned = packDir.replace(/[\\/]+$/, "") || packDir;
  const resolved = resolve(cleaned);
  const base = basename(resolved) || resolved;
  if (base.toLowerCase() === "server") {
    const parent = dirname(resolved);
    const parentBase = basename(parent);
    if (parent && parent !== resolved && parentBase) {
      return parentBase;
    }
  }
  return base;
}

function truncateLabel(label: string): string {
  return label.length > 24 ? `${label.slice(0, 21)}...` : label;
}

function formatDimCell(r: SmokeRow): string {
  if (r.dimOk === true) return r.dimName || r.testDim || "OK";
  if (r.dimOk === false) return r.testDim ? `${r.testDim}:FAIL` : "FAIL";
  return r.testDim ?? "-";
}

function formatProtoCell(r: SmokeRow): string {
  const proto = r.protocol ?? 767;
  if (proto === 763) return `${proto}/${r.fml3 ? "fml3" : "vanilla"}`;
  if (proto === 340) return `${proto}/${r.fml ? "fml" : r.loader}`;
  return `${proto}/${r.loader}`;
}

/** Formats a compact <=2 KB aligned summary table. */
export function formatSmokeTable(rows: SmokeRow[]): string {
  const headers = ["pack", "proto", "doctor", "probe_ms", "dim", "read_only", "status"];
  const body = rows.map((r) => [
    truncateLabel(r.packLabel || derivePackLabel(r.pack)),
    formatProtoCell(r),
    r.doctorOk
      ? r.doctor.activeFamilies
        ? `OK(${r.doctor.activeFamilies})`
        : "OK"
      : "FAIL",
    r.probeMs > 0 ? `${r.probeMs}ms` : r.probeOk ? "0ms" : "-",
    formatDimCell(r),
    r.readOnlyClean ? "CLEAN" : "DIRTY",
    r.status,
  ]);

  const render = (subset: string[][], omitted: number): string => {
    const widths = headers.map((h, col) =>
      Math.max(h.length, ...subset.map((r) => r[col].length)),
    );
    const fmtRow = (cells: string[]) =>
      cells.map((c, i) => c.padEnd(widths[i])).join(" | ");
    const lines = [fmtRow(headers), widths.map((w) => "-".repeat(w)).join("-|-"), ...subset.map(fmtRow)];
    if (omitted > 0) lines.push(`... (${omitted} more rows omitted)`);
    return lines.join("\n");
  };

  if (rows.length === 0) return TABLE_HEADER;
  let out = render(body, 0);
  if (Buffer.byteLength(out, "utf8") <= 2048) return out;
  for (let keep = body.length - 1; keep >= 1; keep--) {
    out = render(body.slice(0, keep), body.length - keep);
    if (Buffer.byteLength(out, "utf8") <= 2048) return out;
  }
  return out.slice(0, 2048);
}

/** Resolves the `mchyper-server` binary path (explicit override or release -> debug auto-detect). */
export function resolveServerBinary(explicit?: string): string {
  if (explicit) {
    const p = resolve(explicit);
    if (!existsSync(p)) throw new Error(`server binary not found: ${explicit}`);
    return p;
  }
  const exe = process.platform === "win32" ? "mchyper-server.exe" : "mchyper-server";
  const targetRoots = [
    ...(process.env.CARGO_TARGET_DIR ? [resolve(process.env.CARGO_TARGET_DIR)] : []),
    join(ROOT, "target"),
  ];
  const candidates: string[] = [];
  for (const root of targetRoots) {
    candidates.push(join(root, "release", exe), join(root, "debug", exe));
    if (process.platform === "win32") {
      candidates.push(join(root, "release", "mchyper-server"), join(root, "debug", "mchyper-server"));
    }
  }
  for (const c of candidates) {
    if (existsSync(c)) return c;
  }
  throw new Error(
    `mchyper-server binary not found in target/release or target/debug; build it first or pass --binary <path>`,
  );
}

/** Picks an ephemeral free TCP port on 127.0.0.1. */
export function pickFreePort(): Promise<number> {
  return new Promise((resolvePort, reject) => {
    const srv = createServer();
    srv.unref();
    srv.once("error", reject);
    srv.listen(0, "127.0.0.1", () => {
      const addr = srv.address() as AddressInfo | null;
      const port = addr?.port ?? 0;
      srv.close((err) => {
        if (err) reject(err);
        else if (port <= 0) reject(new Error("failed to allocate ephemeral port"));
        else resolvePort(port);
      });
    });
  });
}

function isInsideDir(candidate: string, parent: string): boolean {
  const rel = relative(resolve(parent), resolve(candidate));
  return rel === "" || (!rel.startsWith("..") && !isAbsolute(rel));
}

async function runSimpleProcess(
  argv: string[],
  opts: { cwd: string; timeoutMs: number },
): Promise<{ exitCode: number; stdout: string; stderr: string }> {
  const proc = Bun.spawn(argv, {
    cwd: opts.cwd,
    stdin: "ignore",
    stdout: "pipe",
    stderr: "pipe",
  });
  let timer: ReturnType<typeof setTimeout> | undefined;
  const timedOut = new Promise<never>((_, reject) => {
    timer = setTimeout(() => {
      try {
        proc.kill("SIGKILL");
      } catch {
        // ignore if already exited
      }
      reject(new Error(`command timed out after ${opts.timeoutMs}ms: ${argv[0]}`));
    }, opts.timeoutMs);
  });

  try {
    const [stdout, stderr, exitCode] = await Promise.race([
      Promise.all([
        new Response(proc.stdout as ReadableStream<Uint8Array>).text(),
        new Response(proc.stderr as ReadableStream<Uint8Array>).text(),
        proc.exited,
      ]),
      timedOut,
    ]);
    return { exitCode, stdout, stderr };
  } finally {
    if (timer) clearTimeout(timer);
  }
}

function probeTcpOnce(host: string, port: number, timeoutMs = 250): Promise<boolean> {
  return new Promise((done) => {
    const sock = connect({ host, port });
    const timer = setTimeout(() => {
      sock.destroy();
      done(false);
    }, timeoutMs);
    sock.once("connect", () => {
      clearTimeout(timer);
      sock.destroy();
      done(true);
    });
    sock.once("error", () => {
      clearTimeout(timer);
      sock.destroy();
      done(false);
    });
  });
}

async function waitForServerReady(
  proc: ReturnType<typeof Bun.spawn>,
  port: number,
  timeoutMs: number,
): Promise<{ stdout: string; stderr: string }> {
  const chunksOut: string[] = [];
  const chunksErr: string[] = [];

  let resolveListen!: () => void;
  const listenPromise = new Promise<void>((res) => {
    resolveListen = res;
  });
  let listenSettled = false;

  const pump = async (
    stream: ReadableStream<Uint8Array>,
    sink: string[],
    checkListen: boolean,
  ) => {
    const dec = new TextDecoder();
    for await (const chunk of stream) {
      const text = dec.decode(chunk, { stream: true });
      sink.push(text);
      if (checkListen && !listenSettled && sink.join("").includes("listening on")) {
        listenSettled = true;
        resolveListen();
      }
    }
  };

  void pump(proc.stdout as ReadableStream<Uint8Array>, chunksOut, true);
  void pump(proc.stderr as ReadableStream<Uint8Array>, chunksErr, false);

  let timer: ReturnType<typeof setTimeout> | undefined;
  const timeoutPromise = new Promise<"timeout">((res) => {
    timer = setTimeout(() => res("timeout"), timeoutMs);
  });
  const exitPromise = proc.exited.then((code) => ({ kind: "exit" as const, code }));

  try {
    const outcome = await Promise.race([
      listenPromise.then(() => "listen" as const),
      exitPromise,
      timeoutPromise,
    ]);
    if (outcome === "timeout") {
      throw new Error(`mchyper-server did not listen on 127.0.0.1:${port} within ${timeoutMs}ms`);
    }
    if (typeof outcome === "object" && outcome.kind === "exit") {
      throw new Error(
        `mchyper-server exited early (${outcome.code}): ${chunksErr.join("").trim().slice(-400) || chunksOut.join("").trim().slice(-400)}`,
      );
    }
    const tcpOk = await probeTcpOnce("127.0.0.1", port, Math.min(timeoutMs, 1000));
    if (!tcpOk) {
      throw new Error(`mchyper-server announced listen but TCP connect failed on 127.0.0.1:${port}`);
    }
    return { stdout: chunksOut.join(""), stderr: chunksErr.join("") };
  } finally {
    if (timer) clearTimeout(timer);
  }
}

async function waitExitedWithTimeout(
  proc: ReturnType<typeof Bun.spawn>,
  ms: number,
): Promise<boolean> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    return await Promise.race([
      proc.exited.then(() => true),
      new Promise<boolean>((res) => {
        timer = setTimeout(() => res(false), ms);
      }),
    ]);
  } finally {
    if (timer) clearTimeout(timer);
  }
}

async function terminateProcess(proc: ReturnType<typeof Bun.spawn>): Promise<void> {
  try {
    proc.kill();
  } catch {
    return;
  }
  const finished = await waitExitedWithTimeout(proc, 2000);
  if (!finished) {
    try {
      proc.kill("SIGKILL");
    } catch {
      // already gone
    }
    await waitExitedWithTimeout(proc, 1000);
  }
}

function parseProbeSummary(stdout: string): {
  ok: boolean;
  moveOk: boolean;
  chestOk: boolean;
  dimOk: boolean;
  cmdOk: boolean;
  fmlMods: number | null;
  fml3Mods: number | null;
  elapsedMs: number;
} {
  const line = stdout
    .split(/\r?\n/)
    .find((l) => l.startsWith("client-probe:"));
  if (!line) {
    return {
      ok: false,
      moveOk: false,
      chestOk: false,
      dimOk: false,
      cmdOk: false,
      fmlMods: null,
      fml3Mods: null,
      elapsedMs: 0,
    };
  }
  const statusOk = /\bstatus=OK\b/.test(line);
  const moveOk = /\bmove_ok=true\b/.test(line);
  const chestOk = /\bchest_ok=true\b/.test(line);
  const dimOk = /\bdim_ok=true\b/.test(line);
  const cmdOk = /\bcmd_reply=OK\b/.test(line);
  const fmlModsMatch = line.match(/\bfml_mods=(\d+)/);
  const fmlMods = fmlModsMatch ? Number(fmlModsMatch[1]) : null;
  const fml3ModsMatch = line.match(/\bfml3_mods=(\d+)/);
  const fml3Mods = fml3ModsMatch ? Number(fml3ModsMatch[1]) : null;
  const elapsedMatch = line.match(/\belapsed_ms=(\d+)/);
  const elapsedMs = elapsedMatch ? Number(elapsedMatch[1]) : 0;
  return { ok: statusOk, moveOk, chestOk, dimOk, cmdOk, fmlMods, fml3Mods, elapsedMs };
}

async function smokeOnePack(
  packInput: string,
  packIndex: number,
  binary: string,
  cacheRoot: string,
  config: DropInSmokeConfig,
): Promise<SmokeRow> {
  const packDir = resolve(packInput);
  const packLabel = derivePackLabel(packDir);
  const timeoutMs = config.timeoutMs ?? 10_000;
  const protocol: SmokeProtocol = config.protocol ?? 767;
  const fml = config.fml ?? false;
  const fml3 = config.fml3 ?? false;
  const liveTick = config.liveTick ?? false;
  const testDim = protocol === 767 ? config.testDim : undefined;

  if (isInsideDir(cacheRoot, packDir)) {
    throw new Error(`--cache-dir (${cacheRoot}) must lie outside pack directory (${packDir})`);
  }
  if (config.world && isInsideDir(config.world, packDir)) {
    throw new Error(`--world (${config.world}) must lie outside pack directory (${packDir})`);
  }

  const before = snapshotDirTree(packDir);
  const packCacheDir = join(cacheRoot, `pack-${packIndex}`);
  const aotCacheDir = join(packCacheDir, "aot-cache");
  mkdirSync(aotCacheDir, { recursive: true });

  let doctor: DoctorMetrics = {
    mods: null,
    plugins: null,
    activeFamilies: null,
    superseded: null,
    yielded: null,
    suppressedMixins: null,
    verdict: null,
  };
  let doctorOk = false;
  let probeOk = false;
  let probeMs = 0;
  let moveOk = false;
  let chestOk = false;
  let cmdOk = false;
  let dimOk: boolean | undefined = testDim ? false : undefined;
  let fmlMods: number | null = null;
  let fml3Mods: number | null = null;
  let port: number | undefined;
  const errors: string[] = [];

  try {
    const doc = await runSimpleProcess([binary, "--doctor", packDir], {
      cwd: packCacheDir,
      timeoutMs,
    });
    doctor = parseDoctorOutput(doc.stdout);
    doctorOk = doctorCheckPassed(doc.exitCode, doctor);
    if (!doctorOk) {
      errors.push(`doctor exit=${doc.exitCode}: ${doc.stderr.trim() || doc.stdout.trim()}`);
    }
  } catch (e) {
    errors.push(`doctor failed: ${e instanceof Error ? e.message : String(e)}`);
  }

  let serverProc: ReturnType<typeof Bun.spawn> | null = null;
  try {
    if (doctorOk) {
      port = await pickFreePort();
      const serveArgs = [
        binary,
        "--serve",
        "--pack",
        packDir,
        "--vanilla",
        "--multiplayer",
        "--bind",
        `127.0.0.1:${port}`,
        "--aot-limit",
        String(config.aotLimit),
        "--aot-cache",
        aotCacheDir,
      ];
      if (liveTick) {
        serveArgs.push("--live-tick");
      }
      if (config.world) {
        serveArgs.push("--world", resolve(config.world));
      }
      serverProc = Bun.spawn(serveArgs, {
        cwd: packCacheDir,
        stdin: "ignore",
        stdout: "pipe",
        stderr: "pipe",
      });
      await waitForServerReady(serverProc, port, timeoutMs);

      const probeTimeoutStr = String(Math.min(timeoutMs, 8000));
      const makeProbeArgs = (mode: "status" | "play") => {
        const args = [
          process.execPath,
          join(ROOT, "tools", "client-probe.ts"),
          "--host",
          "127.0.0.1",
          "--port",
          String(port),
          "--mode",
          mode,
          "--protocol",
          String(protocol),
          "--loader",
          config.loader,
          "--clients",
          String(config.clients),
          "--timeout-ms",
          probeTimeoutStr,
        ];
        if (fml) args.push("--fml");
        if (fml3) args.push("--fml3");
        return args;
      };

      if (protocol === 340 || protocol === 763) {
        const statusProbe = await runSimpleProcess(makeProbeArgs("status"), { cwd: ROOT, timeoutMs });
        const statusParsed = parseProbeSummary(statusProbe.stdout);
        const modCount = protocol === 763 ? statusParsed.fml3Mods : statusParsed.fmlMods;
        const requireMods = protocol === 763 ? fml3 : fml;
        if (protocol === 763) fml3Mods = statusParsed.fml3Mods;
        else fmlMods = statusParsed.fmlMods;
        const statusOk =
          statusProbe.exitCode === 0 &&
          statusParsed.ok &&
          modCount !== null &&
          (!requireMods || modCount > 0);
        if (!statusOk) {
          errors.push(
            `status probe exit=${statusProbe.exitCode}: ${statusProbe.stderr.trim() || statusProbe.stdout.trim()}`,
          );
        }

        const playArgs = makeProbeArgs("play");
        playArgs.push("--cmd", config.command);
        const playProbe = await runSimpleProcess(playArgs, { cwd: ROOT, timeoutMs });
        const playParsed = parseProbeSummary(playProbe.stdout);
        cmdOk = playParsed.cmdOk;
        const playOk = playProbe.exitCode === 0 && playParsed.ok && cmdOk;
        if (!playOk) {
          errors.push(
            `play probe exit=${playProbe.exitCode}: ${playProbe.stderr.trim() || playProbe.stdout.trim()}`,
          );
        }

        probeMs = statusParsed.elapsedMs + playParsed.elapsedMs;
        probeOk = statusOk && playOk;
      } else {
        const probeArgs = makeProbeArgs("play");
        probeArgs.push("--test-move", "--test-chest");
        if (testDim) {
          probeArgs.push("--test-dim", testDim);
        }
        probeArgs.push("--cmd", config.command);
        const probe = await runSimpleProcess(probeArgs, { cwd: ROOT, timeoutMs });
        const parsed = parseProbeSummary(probe.stdout);
        probeMs = parsed.elapsedMs;
        moveOk = parsed.moveOk;
        chestOk = parsed.chestOk;
        cmdOk = parsed.cmdOk;
        if (testDim) {
          dimOk = parsed.dimOk;
        }
        probeOk =
          probe.exitCode === 0 &&
          parsed.ok &&
          moveOk &&
          chestOk &&
          cmdOk &&
          (!testDim || parsed.dimOk);
        if (!probeOk) {
          errors.push(
            `probe exit=${probe.exitCode}: ${probe.stderr.trim() || probe.stdout.trim()}`,
          );
        }
      }
    }
  } catch (e) {
    errors.push(e instanceof Error ? e.message : String(e));
  } finally {
    if (serverProc) {
      await terminateProcess(serverProc);
    }
  }

  const after = snapshotDirTree(packDir);
  const diff = diffDirSnapshots(before, after);
  const readOnlyClean = diff.clean;
  if (!readOnlyClean) {
    errors.push(
      `read-only pack mutated: added=${diff.added.length} removed=${diff.removed.length} modified=${diff.modified.length}`,
    );
  }

  const passed = doctorOk && probeOk && readOnlyClean;
  return {
    pack: packDir,
    packLabel,
    loader: config.loader,
    protocol,
    fml,
    ...(fmlMods !== null ? { fmlMods } : {}),
    fml3,
    ...(fml3Mods !== null ? { fml3Mods } : {}),
    ...(testDim ? { testDim, dimOk } : {}),
    liveTick,
    doctor,
    doctorOk,
    probeOk,
    probeMs,
    moveOk,
    chestOk,
    cmdOk,
    readOnlyClean,
    diff,
    status: passed ? "PASS" : "FAIL",
    port,
    ...(errors.length ? { error: errors.join("; ") } : {}),
  };
}

/** Runs doctor + live serve + wire client probe + read-only verification for each pack. */
export async function runDropInSmoke(config: DropInSmokeConfig): Promise<DropInSmokeResult> {
  const started = Date.now();
  const binary = resolveServerBinary(config.binary);
  const ownedCache = !config.cacheDir;
  const cacheRoot = config.cacheDir
    ? resolve(config.cacheDir)
    : mkdtempSync(join(tmpdir(), "mchyper-dropin-smoke-"));
  if (!existsSync(cacheRoot)) mkdirSync(cacheRoot, { recursive: true });

  const rows: SmokeRow[] = [];
  try {
    for (let i = 0; i < config.packs.length; i++) {
      rows.push(await smokeOnePack(config.packs[i], i, binary, cacheRoot, config));
    }
  } finally {
    if (ownedCache) {
      try {
        rmSync(cacheRoot, { recursive: true, force: true });
      } catch {
        // best-effort temp cleanup
      }
    }
  }

  return {
    ok: rows.length > 0 && rows.every((r) => r.status === "PASS"),
    binary,
    elapsedMs: Date.now() - started,
    rows,
  };
}

export function validateDirExists(dir: string): void {
  if (!existsSync(dir) || !statSync(dir).isDirectory()) {
    throw new ArgError(`directory not found: ${dir}`);
  }
}
