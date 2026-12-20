// Universal multi-pack drop-in smoke harness helpers:
// live server readiness & wire-client probing, orchestrating pure helpers from dropin-smoke-support.ts.
import { existsSync, mkdirSync, mkdtempSync, rmSync, statSync } from "node:fs";
import { createServer, connect, type AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { dirname, isAbsolute, join, relative, resolve } from "node:path";
import { ROOT } from "./machine.ts";
export * from "./dropin-smoke-support.ts";
import {
  derivePackLabel,
  diffDirSnapshots,
  doctorCheckPassed,
  formatSmokeTable,
  parseDoctorOutput,
  snapshotDirTree,
  type DropInSmokeConfig,
  type DropInSmokeResult,
  type SmokeRow,
} from "./dropin-smoke-support.ts";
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

