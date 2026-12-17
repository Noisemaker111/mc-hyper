#!/usr/bin/env bun
// Real-client verification runner: launch a stock client against a live server, hold it in play,
// and exit 0 only on a clean join with zero disconnects or exceptions. Full client log goes to
// .runs/real-client-<timestamp>.log; stdout stays a short diagnostic summary.
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { connect } from "node:net";
import { basename, join } from "node:path";
import { ROOT } from "./lib/machine.ts";
import {
  ArgError, USAGE, parseRealClientArgs, resolveManifestClasspath, mergeInheritedManifest, ensureMissingLibraries,
  parseRealClientLog, parseServerTraceLog, evaluateCombinedVerdict, buildClientJvmArgs, clientEnv, resolveJavaBinary, manifestPathFor, clientJarFor,
  type RealClientConfig, type VersionManifest,
} from "./lib/real-client.ts";

export * from "./lib/real-client.ts";

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

function fillDefaults(cfg: RealClientConfig): RealClientConfig {
  const out = { ...cfg };
  if (out.clientDir) {
    out.librariesDir ||= join(out.clientDir, "libraries");
    out.nativesDir ||= join(out.clientDir, "natives");
    out.assetsDir ||= join(out.clientDir, "assets");
  }
  out.java = resolveJavaBinary(out.java);
  return out;
}

function loadManifest(cfg: RealClientConfig): VersionManifest | null {
  const p = manifestPathFor(cfg);
  if (!existsSync(p)) return null;
  const manifest = JSON.parse(readFileSync(p, "utf8")) as VersionManifest;
  if (manifest.inheritsFrom) {
    const parentPath = manifestPathFor({ clientDir: cfg.clientDir, version: manifest.inheritsFrom });
    if (existsSync(parentPath)) {
      const parent = JSON.parse(readFileSync(parentPath, "utf8")) as VersionManifest;
      return mergeInheritedManifest(manifest, parent);
    }
  }
  return manifest;
}

async function freePort(host: string): Promise<number> {
  const { createServer } = await import("node:net");
  return new Promise((res, rej) => {
    const s = createServer();
    s.listen(0, host, () => { const a = s.address(); const port = typeof a === "object" && a ? a.port : 0; s.close(() => res(port)); });
    s.on("error", rej);
  });
}

function tcpOpen(host: string, port: number): Promise<boolean> {
  return new Promise((res) => {
    const sock = connect(port, host);
    const done = (v: boolean) => { sock.destroy(); res(v); };
    sock.once("connect", () => done(true));
    sock.once("error", () => done(false));
    sock.setTimeout(1500, () => done(false));
  });
}

async function stopChild(proc: { kill: (sig?: string) => void; exited: Promise<number> } | undefined) {
  if (!proc) return;
  try { proc.kill("SIGTERM"); } catch { /* already gone */ }
  const done = await Promise.race([proc.exited.then(() => true), sleep(3000).then(() => false)]);
  if (!done) { try { proc.kill("SIGKILL"); } catch { /* already gone */ } await proc.exited.catch(() => 0); }
}

async function drain(stream: ReadableStream<Uint8Array> | null, lines: string[], onLine: (l: string) => void) {
  if (!stream) return;
  const reader = stream.getReader();
  const dec = new TextDecoder();
  let buf = "";
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    buf += dec.decode(value, { stream: true });
    let idx: number;
    while ((idx = buf.indexOf("\n")) >= 0) {
      const line = buf.slice(0, idx).replace(/\r$/, "");
      buf = buf.slice(idx + 1);
      lines.push(line); onLine(line);
    }
  }
  if (buf.trim()) { lines.push(buf); onLine(buf); }
}

async function main(): Promise<number> {
  let cfg: RealClientConfig;
  try { cfg = parseRealClientArgs(process.argv.slice(2)); }
  catch (e) {
    console.error(e instanceof ArgError ? e.message : String(e));
    console.error(USAGE);
    return 2;
  }
  if (cfg.help) { console.log(USAGE); return 0; }
  cfg = fillDefaults(cfg);

  if (cfg.dryRun) {
    const manifest = cfg.clientDir ? loadManifest(cfg) : null;
    if (manifest && cfg.clientDir) {
      const resolved = resolveManifestClasspath(manifest, clientJarFor(cfg, manifest.inheritsFrom), cfg.librariesDir, cfg.platform);
      const argv = buildClientJvmArgs({ ...cfg, port: cfg.port ?? 25610 }, resolved);
      console.log(`dry-run: version=${cfg.version} classpath=${resolved.classpath.length} missing=${resolved.missingJars.length} main=${resolved.mainClass} assetIndex=${resolved.assetIndex}`);
      console.log(`dry-run: ${argv.map((a) => (/\s/.test(a) ? JSON.stringify(a) : a)).join(" ")}`);
      for (const m of resolved.missingJars.slice(0, 20)) console.log(`dry-run: missing ${m.path}`);
    } else {
      console.log(`dry-run: version=${cfg.version} clientDir=${cfg.clientDir || "(unset)"} host=${cfg.host} port=${cfg.port ?? "(spawn-server)"} username=${cfg.username} holdS=${cfg.holdS} timeoutS=${cfg.timeoutS} java=${cfg.java}`);
      if (cfg.clientDir) console.log(`dry-run: warning: manifest not found at ${manifestPathFor(cfg)}`);
    }
    return 0;
  }

  if (!cfg.clientDir) { console.error("real-client-test: --client-dir is required for a real run"); return 2; }
  const manifest = loadManifest(cfg);
  if (!manifest) { console.error(`real-client-test: FAIL manifest not found at ${manifestPathFor(cfg)}`); return 1; }
  const clientJar = clientJarFor(cfg, manifest.inheritsFrom);
  if (!existsSync(clientJar)) { console.error(`real-client-test: FAIL client jar not found at ${clientJar}`); return 1; }
  const resolved = resolveManifestClasspath(manifest, clientJar, cfg.librariesDir, cfg.platform);
  if (!resolved.mainClass) { console.error("real-client-test: FAIL manifest has no mainClass"); return 1; }

  const runsDir = join(ROOT, ".runs");
  mkdirSync(runsDir, { recursive: true });
  const stamp = new Date().toISOString().replace(/[:.]/g, "-");
  const logPath = join(runsDir, `real-client-${stamp}.log`);

  let serverProc: ReturnType<typeof Bun.spawn> | undefined;
  let clientProc: ReturnType<typeof Bun.spawn> | undefined;
  const lines: string[] = [];
  const serverLines: string[] = [];
  let serverReaders: Promise<void>[] = [];
  const serverLogPath = join(runsDir, `real-client-server-${stamp}.log`);
  const writeServerLog = () => {
    if (!cfg.spawnServer) return;
    try { writeFileSync(serverLogPath, serverLines.join("\n") + "\n"); } catch { /* nothing captured yet */ }
  };
  const formatServerTrace = () => {
    const s = parseServerTraceLog(serverLines);
    const ground = s.posSamples > 0 ? ` pos=${s.posSamples} onGround=${s.onGroundCount} lastPos=(${s.lastPos})` : "";
    return `real-client-test: server trace: handshakes=${s.handshakes} loginSuccess=${s.loginSuccess} knownPacks=${s.knownPacks} finishConfig=${s.finishConfig} playJoins=${s.playJoins} teleports=${s.teleportsConfirmed} chunkBatches=${s.chunkBatchesAcked} keepAlives=${s.keepAlivesAcked}${ground} disconnects=${s.disconnects} last=${s.lastLine || "(none)"} log=${serverLogPath}`;
  };
  const printServerTrace = () => { if (cfg.spawnServer) console.log(formatServerTrace()); };
  try {
    await ensureMissingLibraries(resolved.missingJars, cfg.librariesDir, cfg.nativesDir);

    if (cfg.spawnServer) {
      if (cfg.port === undefined) cfg.port = await freePort(cfg.host);
      const serverArgs = [cfg.spawnServer, "--serve", "--vanilla", "--live-tick", "--bind", `${cfg.host}:${cfg.port}`];
      if (cfg.pack) serverArgs.push("--pack", cfg.pack);
      if (cfg.world) serverArgs.push("--world", cfg.world);
      for (const jar of cfg.serverModJars) serverArgs.push("--mod-jar", jar);
      serverProc = Bun.spawn(serverArgs, { env: { ...process.env, MCHYPER_TRACE_WIRE: "1" }, stdout: "pipe", stderr: "pipe", stdin: "ignore" });
      serverReaders = [
        drain(serverProc.stdout as ReadableStream<Uint8Array>, serverLines, () => {}),
        drain(serverProc.stderr as ReadableStream<Uint8Array>, serverLines, () => {}),
      ];
      const deadline = Date.now() + 20000;
      let up = false;
      while (Date.now() < deadline) {
        if (await tcpOpen(cfg.host, cfg.port)) { up = true; break; }
        if (serverProc.exitCode !== null) break;
        await sleep(250); // watch-run: ok no readiness event for a spawned server socket; TCP probe cadence
      }
      if (!up) { console.error(`real-client-test: FAIL spawned server did not listen on ${cfg.host}:${cfg.port}`); writeServerLog(); printServerTrace(); return 1; }
    }

    const gameDir = join(runsDir, `real-client-gamedir-${stamp}`);
    mkdirSync(gameDir, { recursive: true });
    if (cfg.mods.length > 0) {
      const modsDir = join(gameDir, "mods");
      mkdirSync(modsDir, { recursive: true });
      for (const modPath of cfg.mods) {
        if (!existsSync(modPath)) {
          console.error(`real-client-test: FAIL --mods jar not found: ${modPath}`);
          return 1;
        }
        copyFileSync(modPath, join(modsDir, basename(modPath)));
      }
    }
    writeFileSync(
      join(gameDir, "options.txt"),
      "onboardAccessibility:false\nskipMultiplayerWarning:true\ntutorialStep:none\nrenderDistance:4\nsoundCategory_master:0.0\npauseOnLostFocus:false\n",
    );
    const argv = buildClientJvmArgs(cfg, resolved, gameDir);
    console.log(`real-client-test: launching ${cfg.host}:${cfg.port} version=${cfg.version} user=${cfg.username}`);
    clientProc = Bun.spawn(argv, {
      cwd: gameDir, env: { ...process.env, ...clientEnv(cfg) }, stdout: "pipe", stderr: "pipe", stdin: "ignore",
    });
    const started = Date.now();
    const deadline = started + cfg.timeoutS * 1000;
    let joinedAt: number | null = null;
    let verdict = parseRealClientLog(lines);
    const readers = [
      drain(clientProc.stdout as ReadableStream<Uint8Array>, lines, () => {}),
      drain(clientProc.stderr as ReadableStream<Uint8Array>, lines, () => {}),
    ];
    while (Date.now() < deadline) {
      verdict = parseRealClientLog(lines);
      if (verdict.joinedPlay && joinedAt === null) joinedAt = Date.now();
      if (verdict.disconnected) break;
      if (joinedAt !== null && Date.now() - joinedAt >= cfg.holdS * 1000) break;
      if (clientProc.exitCode !== null) break;
      await sleep(250); // watch-run: ok client log lines have no awaitable event; verdict re-check cadence
    }
    // give the pipe readers a brief moment to flush the tail
    await Promise.race([Promise.all(readers), sleep(1000)]);
    if (serverReaders.length) await Promise.race([Promise.all(serverReaders), sleep(1000)]);
    verdict = parseRealClientLog(lines);
    const serverSummary = cfg.spawnServer ? parseServerTraceLog(serverLines) : null;
    const heldMs = joinedAt !== null ? Date.now() - joinedAt : 0;
    const combined = evaluateCombinedVerdict(verdict, serverSummary, heldMs, cfg.holdS);
    const ok = combined.ok && verdict.connecting;
    writeFileSync(logPath, lines.join("\n") + "\n");
    writeServerLog();
    if (ok) {
      console.log(`real-client-test: PASS connected joinedPlay=${combined.joinedPlay} disconnected=false exceptions=0 held=${cfg.holdS}s log=${logPath}`);
      printServerTrace();
      return 0;
    }
    const firstBad = combined.reason !== "ok" ? combined.reason : (verdict.disconnectReason ?? verdict.exceptions[0] ?? lines.find((l) => /Exception|ERROR|disconnect/i.test(l)) ?? "(no client output)");
    console.log(`real-client-test: FAIL connecting=${verdict.connecting} joinedPlay=${combined.joinedPlay} disconnected=${verdict.disconnected} held=${Math.round(heldMs / 1000)}s log=${logPath}`);
    console.log(`real-client-test: first failure: ${firstBad.slice(0, 300)}`);
    for (const e of verdict.exceptions.slice(0, 3)) console.log(`real-client-test: exception: ${e.slice(0, 300)}`);
    printServerTrace();
    return 1;
  } catch (e) {
    try { writeFileSync(logPath, lines.join("\n") + "\n"); } catch { /* nothing captured yet */ }
    writeServerLog();
    console.error(`real-client-test: FAIL ${e instanceof Error ? e.message : String(e)}`);
    printServerTrace();
    return 1;
  } finally {
    await stopChild(clientProc);
    await stopChild(serverProc);
  }
}

if (import.meta.main) process.exit(await main());
