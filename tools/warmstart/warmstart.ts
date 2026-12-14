// Warm start: boot a server once, warm it (mods loaded, JIT compiled by a terrain-generation pass), checkpoint the whole
// process with CRIU, and start it from that checkpoint afterwards in seconds instead of minutes. No per-mod code: the
// JVM, every mod and every class loader come back exactly as they were in memory, so NeoForge's custom loaders (which the
// JDK's AOT cache skips) are covered the same as vanilla's. Design, blockers and what hosts allow it: docs/warmstart.md.
//
//   bun tools/warmstart/warmstart.ts checkpoint --server pack:atm10-8.7 [--name atm10] [--warm-chunks 32] [--oracle]
//   bun tools/warmstart/warmstart.ts restore --name atm10            restore and keep it running until Ctrl-C
//   bun tools/warmstart/warmstart.ts measure --name atm10 [--rounds 2] [--chunks 32]
//       cold boot vs restore, interleaved: time to a joined client, RSS, then the first N x N new chunks; one row per
//       round in results/warmstart-<date>.jsonl, and the login fingerprint of each compared with the first cold boot
//   bun tools/warmstart/warmstart.ts parity --name atm10 [--bots 20 --seconds 60]
//       the oracle course (tools/oracle.ts) on two cold boots (they learn the noise mask) and two restores, compared
//       within that mask, and 20 bots joining and flying on a restore and on a cold boot (needs a --oracle checkpoint)
//   bun tools/warmstart/warmstart.ts check --name atm10             only the restore checks: may this machine restore it?
//   bun tools/warmstart/warmstart.ts packets <dir A> <dir B>        two servers' raw login packets (<run log dir>/<id>.packets), key by key
//
// Everything runs in a privileged container of tools/warmstart/Dockerfile (CRIU needs CAP_SYS_ADMIN or
// CAP_CHECKPOINT_RESTORE plus ptrace); the checkpoints live in .runs/warmstart/images/<name>.
import { parseArgs } from "node:util";
import { existsSync, mkdirSync, readFileSync, writeFileSync, cpSync, rmSync, readdirSync, statSync, copyFileSync, lstatSync } from "node:fs";
import { join, dirname, basename } from "node:path";
import { ROOT, vanilla, jdk } from "../lib/fetch.ts";
import { resolvePack, packLaunchInfo, parsePackArg, home } from "../lib/pack.ts";
import { main, RunFailure, type Run } from "../lib/run.ts";
import { exec, linkTree } from "../lib/proc.ts";
import { forceloadCmds, waitLoaded } from "../lib/world.ts";
import { jdkReleaseOf, CACHE, type Needs } from "../lib/machine.ts";
import type { Server } from "../lib/server.ts";
import { Box, ensureImage, rootRm, rootChown, IMAGE } from "./box.ts";
import { treeFingerprint, cpuFacts, containerImageId, criuVersion, restoreChecks, scanFds, type Manifest } from "./image.ts";
import { joinFingerprint, fingerprintDiff, diffPacketDirs, type JoinResult, type ChannelSet } from "./join.ts";
import { writeOraclePack, snapshot, compare, ORACLE_SETUP, ORACLE_GO } from "../oracle.ts";

const { values: a, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    server: { type: "string" }, // pack:<name or dir> | vanilla:<mc>
    name: { type: "string" },
    seed: { type: "string", default: "12345" },
    "warm-chunks": { type: "string", default: "32" }, // N x N chunks generated before the checkpoint
    "warm-at": { type: "string", default: "4096" }, // chunk coordinate of the warm area's corner (far from spawn and the measured area)
    oracle: { type: "boolean", default: false }, // put the oracle course's datapack in the world (parity needs it)
    lazy: { type: "boolean", default: false }, // measure: also time lazy restores (pages served on demand by criu lazy-pages)
    rounds: { type: "string", default: "2" },
    chunks: { type: "string", default: "32" },
    bots: { type: "string", default: "20" },
    seconds: { type: "string", default: "60" },
    "keep-run": { type: "boolean", default: false },
    "no-wait": { type: "boolean", default: false },
  },
});
const cmd = positionals[0];
const IMAGES = join(ROOT, ".runs", "warmstart", "images");
const RUNS = join(ROOT, ".runs", "warmstart", "runs");
const JDK_LINKS = join(ROOT, ".runs", "warmstart", "jdk");
const PORT = 25565; // inside the container's own network namespace; nothing is published on the host
const imgDir = () => join(IMAGES, a.name!);
const day = () => new Date().toISOString().slice(0, 10);
let run!: Run;
const log = (m: string) => run.log(m);

// ---------------- what to run ----------------

interface Launch { label: string; src: string; mc: string; javaDir: string; argv: (java: string) => string[]; memoryMb: number; props: Record<string, string>; prepare: (dir: string) => Promise<void>; channels?: ChannelSet }

async function launchFor(spec: string): Promise<Launch> {
  const [kind, ...rest] = spec.split(":");
  const arg = rest.join(":");
  if (kind === "vanilla") {
    const v = await vanilla(arg);
    return {
      label: `vanilla-${arg}`, src: dirname(v.jar), mc: arg, javaDir: dirname(dirname(jdk(v.javaMajor))), memoryMb: 8192, props: {},
      argv: (java) => [java, "-Xms2G", "-Xmx4G", "-jar", "server.jar", "nogui"],
      prepare: async (dir) => { mkdirSync(dir, { recursive: true }); linkTree(dirname(v.jar), dir); },
    };
  }
  if (kind !== "pack") throw new Error(`--server ${spec}: want pack:<name or dir> or vanilla:<mc>`);
  const src = await resolvePack(arg);
  const info = await packLaunchInfo(src);
  if (info.gen !== "forceload" || !info.argsFileRel) throw new Error(`${src}: warm start drives modern loader packs (unix_args.txt; forceload); a tweaker-era pack would need /forge gen for its warm pass`);
  // The pack's own JVM args and loader args file, as its run.sh passes them, relative to the server folder (/mc inside)
  const jvm = info.jvmArgsBase.map((x) => x.split(src + "/").join(""));
  const cacheDir = join(CACHE, "pack-channels");
  const cached = existsSync(cacheDir) ? readdirSync(cacheDir).filter((f) => f.startsWith(`pack-${info.labelBase}-`)).map((f) => join(cacheDir, f)).sort((x, y) => statSync(y).mtimeMs - statSync(x).mtimeMs)[0] : undefined;
  return {
    label: info.labelBase, src, mc: info.mc ?? "1.21.1", javaDir: dirname(dirname(jdk(info.javaMajor))), memoryMb: info.memoryMaxMb, props: info.packProps,
    argv: (java) => [java, ...jvm, `@${info.argsFileRel}`, "nogui"], prepare: info.prepare,
    channels: info.loader === "neoforge" ? (cached ? JSON.parse(readFileSync(cached, "utf8")) : undefined) : undefined,
  };
}

/** The JDK, hard-linked under the checkout: the container mounts only the checkout, and the restored JVM maps it from the
 * same path. */
function linkJdk(javaDir: string) {
  const rel = jdkReleaseOf(javaDir) ?? basename(javaDir);
  const dst = join(JDK_LINKS, rel);
  if (!existsSync(join(dst, "bin", "java"))) linkTree(javaDir, dst);
  return dst;
}

// ---------------- checkpoint ----------------

async function checkpoint() {
  const l = await launchFor(a.server!);
  const dir = imgDir();
  await ensureImage(log);
  if (existsSync(dir)) { log(`replacing the old checkpoint ${dir}`); await rootRm([dir]); }
  const lower = join(dir, "lower");
  await l.prepare(lower);
  for (const f of ["world", "logs", "crash-reports"]) rmSync(join(lower, f), { recursive: true, force: true });
  const props: Record<string, string | number | boolean> = {
    ...l.props, "level-seed": a.seed!, "level-type": l.props["level-type"] ?? "minecraft:normal", "generate-structures": true, "server-port": PORT,
    "online-mode": false, "enable-rcon": false, "max-tick-time": -1, "spawn-protection": 0, "view-distance": 10, "simulation-distance": 10,
    "max-players": 500, "enforce-secure-profile": false, "allow-flight": true, "pause-when-empty-seconds": 0,
  };
  writeFileSync(join(lower, "server.properties"), Object.entries(props).map(([k, v]) => `${k}=${v}`).join("\n") + "\n");
  writeFileSync(join(lower, "eula.txt"), "# accepted for a throwaway local benchmark server\neula=true\n");
  if (a.oracle) { mkdirSync(join(lower, "world", "datapacks"), { recursive: true }); writeOraclePack(join(lower, "world")); }
  const jdkDir = linkJdk(l.javaDir);
  const argv = l.argv(join(jdkDir, "bin", "java"));
  const pack = treeFingerprint(l.src);
  await run.lease({ wait: !a["no-wait"] });

  const box = new Box(run, { id: `ckpt-${run.id}`, mode: "boot", ctl: join(dir, "ctl"), lowers: [lower], upper: join(dir, "fs"), work: join(dir, "work"), argv, memoryMb: l.memoryMb });
  const t0 = performance.now();
  await box.start();
  log(`booting ${l.label} in ${box.name} (${box.ip}); console ${box.logPath}`);
  await box.waitLog(/\bDone \([\d.,]+s\)!/, { fromCount: 0, stallS: 300 });
  const bootS = (performance.now() - t0) / 1000;
  log(`up in ${bootS.toFixed(1)} s`);

  const warm = await warmUp(box, Number(a["warm-chunks"]), Number(a["warm-at"]), a.oracle!, l.mc, l.channels);

  const pid = box.serverPid();
  if (!pid) throw new RunFailure("no server JVM in the container");
  const fds = scanFds(pid.host, jdkDir);
  log(`open at the checkpoint: ${fds.total} fds (${Object.entries(fds.byKind).map(([k, v]) => `${v} ${k}`).join(", ")})`);
  for (const n of fds.notes.slice(0, 20)) log(`  note: ${n}`);
  if (fds.blockers.length) throw new RunFailure(`not checkpointable, a restore could not reopen:\n  ${fds.blockers.join("\n  ")}`);
  const rssMb = box.rssMb();
  const threads = readdirSync(`/proc/${pid.host}/task`).length;
  log(`checkpointing pid ${pid.inner} (${threads} threads, RSS ${rssMb} MB)`);
  const dumpS = await box.dump(join(dir, "criu"));
  await box.remove();
  await rootChown([join(dir, "criu"), join(dir, "ctl")]);
  await rootRm([join(dir, "work")]);
  rmSync(join(dir, "ctl", "console.in"), { force: true }); // each restore gets its own FIFO at the same path
  const imageMb = Math.round(Number((await exec(["du", "-sb", join(dir, "criu")])).split(/\s/)[0]) / 1048576);
  const fsMb = Math.round(Number((await exec(["du", "-sb", join(dir, "fs")])).split(/\s/)[0]) / 1048576);
  const m: Manifest = {
    version: 1, createdAt: new Date().toISOString(), name: a.name!,
    pack: { src: l.src, label: l.label, ...pack }, jdk: { dir: jdkDir, release: jdkReleaseOf(jdkDir) ?? "", fingerprint: treeFingerprint(jdkDir, new Set()).fingerprint },
    containerImage: containerImageId(), criu: criuVersion(), kernel: run.machine.kernel, cpu: cpuFacts(), memoryMb: l.memoryMb,
    argv, mc: l.mc, port: PORT, seed: a.seed!, warm: { ...warm, bootS: +bootS.toFixed(1) },
    dump: { s: +dumpS.toFixed(2), imageMb, fsMb, rssMb, threads }, fds, channels: l.channels,
  };
  writeFileSync(join(dir, "manifest.json"), JSON.stringify(m, null, 1) + "\n");
  log(`checkpoint ${a.name}: boot ${bootS.toFixed(1)} s + warm ${warm.genS} s; dump ${dumpS.toFixed(1)} s, image ${imageMb} MB (RSS ${rssMb} MB), files ${fsMb} MB -> ${dir}`);
  run.row(`warmstart-${day()}.jsonl`, { kind: "checkpoint", image: a.name, server: l.label, bootS: m.warm.bootS, warm: m.warm, dump: m.dump, fds: { total: fds.total, byKind: fds.byKind, notes: fds.notes.length } });
}

/** The warm pass, the same for a checkpoint and for the server parity compares a restore with: N x N chunks generated far
 * from spawn and from the area measure times (the JIT compiles the generator), released, saved, and settled so no
 * worker is mid-task. With the oracle course, its gamerules (no spawning, no random ticks, frozen time) go first, so the
 * ticks before the course create no entities and the entity id counter is where the checkpoint left it. */
async function warmUp(box: Box, N: number, at: number, oracle: boolean, mc: string, nf: ChannelSet | undefined) {
  if (oracle) box.console(ORACLE_SETUP);
  // One player joins and leaves first: mods do one-off work on the first join (ATM10: a loot-table walk of ~21 s,
  // book building), which a warm server has behind it.
  const j = await joinWhenUp(box, mc, nf, 600);
  if (!j.spawned) throw new RunFailure(`the warm-up player could not join: ${j.closeReason}`);
  log(`warm-up player joined in ${j.joinS} s and left`);
  const area = { x0: at, z0: at, x1: at + N - 1, z1: at + N - 1 };
  const g0 = performance.now(), cpu0 = box.cpuUs();
  box.console(forceloadCmds(area, "add"));
  await waitLoaded(box as unknown as Server, area, log);
  const genS = (performance.now() - g0) / 1000, cpuS = (box.cpuUs() - cpu0) / 1e6;
  log(`warm pass: ${N * N} chunks in ${genS.toFixed(1)} s (${cpuS.toFixed(0)} CPU s)`);
  box.console(["forceload remove all", ...(oracle ? ORACLE_SETUP.filter((c) => c.startsWith("forceload")) : [])]);
  await settle(box, 10);
  const saveFrom = box.outputCount;
  box.console(["save-all flush"]);
  await box.waitLog(/Saved the game/, { fromCount: saveFrom });
  await settle(box, 10);
  return { area, chunks: N * N, genS: +genS.toFixed(1), cpuS: +cpuS.toFixed(1), oracle, firstJoinS: j.joinS };
}

/** Waits until the container has used under 1.5 cores for `s` seconds straight (ATM10 idles near 0.3). */
async function settle(box: Box, s: number) {
  let calm = 0, last = box.cpuUs();
  for (let i = 0; i < 300 && calm < s; i++) {
    await Promise.race([Bun.sleep(1000), box.died()]); // watch-run: ok (a CPU sample per second of the container)
    const now = box.cpuUs();
    calm = now - last < 1_500_000 ? calm + 1 : 0;
    last = now;
  }
}

// ---------------- restore ----------------

function loadManifest(): Manifest {
  const f = join(imgDir(), "manifest.json");
  if (!existsSync(f)) throw new Error(`no checkpoint named ${a.name} (${f}); make one with: bun tools/warmstart/warmstart.ts checkpoint --server <spec> --name ${a.name}`);
  return JSON.parse(readFileSync(f, "utf8"));
}

function checkOrRefuse(m: Manifest) {
  const { refuse, notes } = restoreChecks(m, m.pack.src);
  for (const n of notes) log(`note: ${n}`);
  if (refuse.length) throw new RunFailure(`refusing to restore ${a.name}:\n  - ${refuse.join("\n  - ")}`);
}

/** Where a checkpoint's parts are: the pack layer, the files it wrote, its console and /tmp, and the CRIU image. */
interface ImageSet { lower: string; fs: string; ctl: string; criu: string }
const mainImage = (): ImageSet => ({ lower: join(imgDir(), "lower"), fs: join(imgDir(), "fs"), ctl: join(imgDir(), "ctl"), criu: join(imgDir(), "criu") });

/** A fresh run dir: its own upper layer and, for a restore, a copy of the checkpoint's console log and /tmp (CRIU
 * reopens them by path and checks their sizes), plus a new console FIFO. */
function runDirs(id: string, ctlFrom?: string) {
  const d = join(RUNS, id);
  const ctl = join(d, "ctl");
  mkdirSync(ctl, { recursive: true });
  if (ctlFrom) cpSync(ctlFrom, ctl, { recursive: true, filter: (s) => basename(s) !== "console.in" && !lstatSync(s).isFIFO() });
  return { d, ctl, upper: join(d, "upper"), work: join(d, "work") };
}

type Kind = "cold" | "restore" | "restore-lazy";
async function startBox(kind: Kind, m: Manifest, id: string, img = mainImage()) {
  const r = runDirs(id, kind !== "cold" ? img.ctl : undefined);
  const box = new Box(run, kind !== "cold"
    ? { id, mode: kind, ctl: r.ctl, lowers: [img.fs, img.lower], upper: r.upper, work: r.work, image: img.criu, memoryMb: m.memoryMb }
    : { id, mode: "boot", ctl: r.ctl, lowers: [img.lower], upper: r.upper, work: r.work, argv: m.argv, memoryMb: m.memoryMb });
  run.defer(async () => { if (!a["keep-run"]) await rootRm([r.d]); else log(`kept ${r.d}`); });
  await box.start();
  return { box, dirs: r, layers: kind !== "cold" ? [r.upper, img.fs, img.lower] : [r.upper, img.lower] };
}

/** Joins one bot as soon as the server takes connections: retried while the port refuses (a restore brings the
 * listening socket back with the process), within `boundS`. */
async function joinWhenUp(box: Box, mc: string, nf: ChannelSet | undefined, boundS: number, rawDir?: string): Promise<JoinResult> {
  const t0 = performance.now();
  for (;;) {
    try {
      const r = await joinFingerprint(box.ip, PORT, mc, nf, boundS, (msg) => { if (/fail|error|kick/i.test(msg)) log(`  bot: ${msg}`); }, rawDir);
      if (r.spawned || !/ECONNREFUSED|EHOSTUNREACH|socket closed|ECONNRESET/.test(r.closeReason)) return r;
    } catch (e) {
      if (!/ECONNREFUSED|EHOSTUNREACH|ECONNRESET/.test((e as Error).message)) throw e;
    }
    if (box.exit) await box.died();
    if ((performance.now() - t0) / 1000 > boundS) throw new RunFailure(`no client could join ${box.name} within ${boundS} s`);
    await Promise.race([Bun.sleep(50), box.died()]); // watch-run: ok (the port has no event until it accepts; 50 ms is the join-time resolution)
  }
}

/** One server from start to joined: "cold" boots the pack, "restore" restores the checkpoint. Times are from `docker run`. */
async function bringUp(kind: Kind, m: Manifest, id: string, img = mainImage()) {
  const { box, dirs, layers } = await startBox(kind, m, id, img);
  const nf = m.channels as ChannelSet | undefined;
  const mc = m.mc;
  let doneS: number | null = null;
  if (kind === "cold") { await box.waitLog(/\bDone \([\d.,]+s\)!/, { fromCount: 0, stallS: 300 }); doneS = (performance.now() - box.startedAt) / 1000; }
  const fp = await joinWhenUp(box, mc, nf, kind === "cold" ? 600 : 120, join(run.dir, `${id}.packets`));
  const joinedS = (performance.now() - box.startedAt) / 1000;
  if (!fp.spawned) throw new RunFailure(`${kind}: the bot did not join: ${fp.closeReason}`);
  const restoreLog = kind !== "cold" ? await exec(["docker", "exec", box.containerId, "cat", "/ws/restore.log"], { allowFail: true }) : ""; // root's file
  const criuS = restoreLog ? Number([...restoreLog.matchAll(/^\((\d+\.\d+)\)/gm)].at(-1)?.[1] ?? NaN) : null;
  return { box, dirs, layers, fp, doneS, joinedS, criuS, mc };
}

async function restoreHold() {
  const m = loadManifest();
  checkOrRefuse(m);
  await ensureImage(log);
  const { box, joinedS } = await bringUp(a.lazy ? "restore-lazy" : "restore", m, `hold-${run.id}`);
  log(`restored ${a.name}: a client joined ${joinedS.toFixed(2)} s after docker run; server at ${box.ip}:${PORT}, console ${box.logPath}; Ctrl-C stops it (saving)`);
  await box.died().catch(() => {});
}

// ---------------- measure ----------------

async function measure() {
  const m = loadManifest();
  checkOrRefuse(m);
  await ensureImage(log);
  await run.lease({ wait: !a["no-wait"] });
  const N = Number(a.chunks), R = Number(a.rounds);
  const fps: { kind: string; round: number; fp: JoinResult }[] = [];
  const kinds: Kind[] = ["cold", "restore", ...(a.lazy ? ["restore-lazy" as const] : [])];
  for (let round = 1; round <= R; round++) for (const kind of kinds) {
    run.check();
    const id = `${kind}-${round}-${run.id}`;
    const row: Record<string, unknown> = { kind, image: a.name, server: m.pack.label, round, chunks: N * N, loadBefore: run.machine.load1 };
    let status = "failed";
    try {
      const up = await bringUp(kind, m, id);
      Object.assign(row, { dockerRunS: +up.box.runS.toFixed(2), doneS: up.doneS && +up.doneS.toFixed(1), joinedS: +up.joinedS.toFixed(2), criuS: up.criuS, botJoinS: up.fp.joinS, rssMb: up.box.rssMb(), memMb: up.box.memCurrentMb(), anonMb: up.box.anonMb() });
      fps.push({ kind, round, fp: up.fp });
      writeFileSync(join(run.dir, `${id}.fingerprint.json`), JSON.stringify(up.fp, null, 1));
      const ref = fps.find((f) => f.kind === "cold")!.fp;
      const diff = fingerprintDiff(ref, up.fp);
      row.loginFingerprint = { keys: Object.keys(up.fp.keys).length, bytes: Object.values(up.fp.keys).reduce((n, k) => n + k.bytes, 0), differsFromCold1: diff };
      log(`${kind} ${round}: ${up.doneS ? `Done at ${up.doneS.toFixed(1)} s, ` : ""}client joined at ${up.joinedS.toFixed(2)} s, RSS ${row.rssMb} MB; login fingerprint ${diff.length ? `DIFFERS from cold 1 in ${diff.length} keys: ${diff.slice(0, 6).join("; ")}` : `same as cold 1 (${Object.keys(up.fp.keys).length} keys)`}`);
      await Promise.race([Bun.sleep(5000), up.box.died()]); // watch-run: ok (the same 5 s settle chunks.ts takes before its clock starts)
      const area = { x0: 0, z0: 0, x1: N - 1, z1: N - 1 };
      const cpu0 = up.box.cpuUs(), g0 = performance.now();
      up.box.console(forceloadCmds(area, "add"));
      await waitLoaded(up.box as unknown as Server, area, log);
      row.genS = +((performance.now() - g0) / 1000).toFixed(2);
      row.cpuS = +((up.box.cpuUs() - cpu0) / 1e6).toFixed(1);
      row.peakMb = up.box.memPeakMb(); // the container's cgroup peak, page cache included (a restore reads its image through it)
      row.anonMb = up.box.anonMb();
      row.rssAfterGenMb = up.box.rssMb();
      log(`${kind} ${round}: ${N * N} chunks in ${row.genS} s, ${row.cpuS} CPU s, peak ${row.peakMb} MB`);
      await up.box.stop();
      if (!a["keep-run"]) await rootRm([up.dirs.d]); // free the disk now, not at the end of every round
      status = "ok";
    } catch (e) {
      row.cause = (e as Error).message.split("\n")[0];
      throw e;
    } finally {
      run.row(`warmstart-${day()}.jsonl`, { ...row, status: run.stopping ? "interrupted" : status, cores: run.machine.cores });
    }
  }
}

// ---------------- parity ----------------

/** The course's world files, merged from the run's overlay layers (top wins; a whiteout hides lower copies). */
function mergedWorld(layers: string[], into: string) {
  const want = (rel: string) => rel === join("world", "data", "command_storage_mchyper.dat") || (rel.startsWith(join("world", "region")) && rel.endsWith(".mca"));
  const seen = new Set<string>();
  for (const layer of layers) {
    const walk = (d: string) => {
      if (!existsSync(d)) return;
      for (const n of readdirSync(d)) {
        const p = join(d, n), rel = p.slice(layer.length + 1);
        const st = lstatSync(p);
        if (st.isDirectory()) { walk(p); continue; }
        if (!want(rel) || seen.has(rel)) continue;
        seen.add(rel);
        if (st.isCharacterDevice()) continue; // overlay whiteout: deleted in this layer
        if (rel.endsWith(".mca") && st.size === 0) continue; // region opened but never written (ATM10 leaves these): no chunks
        if (rel.endsWith(".mca") && st.size < 8192) throw new Error(`${p}: ${st.size} B is shorter than a region header (8192 B), truncated`);
        mkdirSync(dirname(join(into, rel)), { recursive: true });
        copyFileSync(p, join(into, rel));
      }
    };
    walk(join(layer, "world"));
  }
}

/** Runs the oracle course on a live server, stops it, and snapshots the course from its overlay layers. */
async function course(b: Box, layers: string[], id: string) {
  for (const c of ORACLE_SETUP) b.console([c]);
  const from = b.outputCount;
  b.console([ORACLE_GO]);
  await b.waitLog(/mchyper-oracle built/, { fromCount: from });
  await b.waitLog(/mchyper-oracle settled/, { fromCount: from });
  const saveFrom = b.outputCount;
  b.console(["save-all flush"]);
  await b.waitLog(/Saved the game/, { fromCount: saveFrom });
  await b.stop();
  const merged = join(RUNS, `${id}-merged`);
  mergedWorld(layers, merged);
  const snap = snapshot(merged);
  rmSync(merged, { recursive: true, force: true });
  snap.meta = { id };
  const file = join(run.dir, `${id}.snap.json`);
  writeFileSync(file, JSON.stringify(snap, (_k, v) => (typeof v === "bigint" ? `${v}L` : ArrayBuffer.isView(v) ? Array.from(v as any, (x: any) => (typeof x === "bigint" ? `${x}L` : x)) : v)));
  log(`${id}: course snapshot, ${Object.keys(snap.blocks).length} blocks`);
  return file;
}

async function parity() {
  const m = loadManifest();
  checkOrRefuse(m);
  if (!existsSync(join(imgDir(), "lower", "world", "datapacks", "mchyper_oracle")) || !(m.warm as any).oracle) throw new Error(`checkpoint ${a.name} has no oracle course; make it again with --oracle`);
  await ensureImage(log);
  await run.lease({ wait: !a["no-wait"] });
  const nf = m.channels as ChannelSet | undefined;
  const w = m.warm as any;

  // The reference is the server the checkpoint is taken from, continuing: boot the pack, run the checkpoint's own warm
  // pass, checkpoint it without stopping it (CRIU --leave-running; hook.sh copies its files while it is frozen), then
  // the same join and course on the original and on two restores of that image. Two restores of one image differ only
  // where the game reads the clock or races threads (entity ids, nanoTime-seeded randomness); that is the noise mask.
  // A restore that lost or changed state differs from the original the same way both times, so the mask cannot hide it.
  const pimg = join(RUNS, `parity-image-${run.id}`);
  mkdirSync(pimg, { recursive: true });
  run.defer(async () => { if (!a["keep-run"]) await rootRm([pimg]); });
  const img: ImageSet = { lower: mainImage().lower, fs: join(pimg, "fs"), ctl: join(pimg, "ctl"), criu: join(pimg, "criu") };
  const oid = `oracle-original-${run.id}`;
  const orig = await startBox("cold", m, oid, img);
  await orig.box.waitLog(/\bDone \([\d.,]+s\)!/, { fromCount: 0, stallS: 300 });
  await warmUp(orig.box, Math.round(Math.sqrt(w.chunks)), w.area.x0, true, m.mc, nf);
  const dumpS = await orig.box.dump(img.criu, { leaveRunning: { upper: orig.dirs.upper, ctl: orig.dirs.ctl, dest: pimg } });
  await rootChown([pimg]);
  rmSync(join(img.ctl, "console.in"), { force: true });
  log(`checkpointed the original without stopping it (${dumpS.toFixed(1)} s); it goes on`);
  const fpO = await joinWhenUp(orig.box, m.mc, nf, 600, join(run.dir, `${oid}.packets`));
  const so = await course(orig.box, orig.layers, oid);
  const rs: { file: string; fp: JoinResult }[] = [];
  for (const i of [1, 2]) {
    const id = `oracle-restore-${i}-${run.id}`;
    const up = await bringUp("restore", m, id, img);
    rs.push({ file: await course(up.box, up.layers, id), fp: up.fp });
  }
  const noise = compare(rs[0].file, rs[1].file);
  const mask = new Set<string>(noise.differingTags);
  const vs = rs.map((r) => compare(so, r.file, mask));
  const raw = rs.map((r) => compare(so, r.file));
  const strip = (c: any) => ({ same: c.same, entitiesCompared: c.entitiesCompared, entitiesDiffering: c.entitiesDiffering, blocksCompared: c.blocksCompared, blockDiffs: c.blockDiffs, maxPosDelta: c.maxPosDelta, kindsDiffering: c.kindsDiffering, examples: c.examples.slice(0, 4) });
  const oracleSame = vs.every((c) => c.same);
  log(`oracle: restore vs restore ${noise.entitiesDiffering}/${noise.entitiesCompared} entities differ (the noise mask, kinds ${JSON.stringify(noise.kindsDiffering)}); original vs restore (masked): ${vs.map((c) => (c.same ? "SAME" : `DIFFERENT ${c.entitiesDiffering} entities, ${c.blockDiffs} blocks`)).join(", ")} over ${vs[0].entitiesCompared} entities and ${vs[0].blocksCompared} blocks; unmasked ${raw.map((c) => `${c.entitiesDiffering} entities, ${c.blockDiffs} blocks`).join(" / ")}`);
  const fpDiff = rs.map((r) => fingerprintDiff(fpO, r.fp));
  log(`login fingerprint (registries, tags, recipes, synced configs): restores vs original ${fpDiff.flat().length ? fpDiff.flat().join("; ") : `same (${Object.keys(fpO.keys).length} keys)`}`);
  run.row(`warmstart-${day()}.jsonl`, { kind: "parity-oracle", image: a.name, server: m.pack.label, verdict: oracleSame ? "SAME" : "DIFFERENT", leaveRunningDumpS: +dumpS.toFixed(2), mask: { restoreVsRestore: noise.entitiesDiffering, of: noise.entitiesCompared, kinds: noise.kindsDiffering }, originalVsRestore: vs.map(strip), unmasked: raw.map(strip), loginFingerprint: { keys: Object.keys(fpO.keys).length, restoresVsOriginal: fpDiff } });

  // Players: the bots join and fly on a restore and on a cold boot (tools/bot/join-check.ts --attach), with the
  // server's own tick report over the window.
  const loads: Record<string, unknown>[] = [];
  for (const kind of ["restore", "cold"] as const) {
    const up = await bringUp(kind, m, `load-${kind}-${run.id}`);
    const chFile = join(run.dir, "channels.json");
    if (m.channels) writeFileSync(chFile, JSON.stringify(m.channels));
    const jc = Bun.spawn(["bun", join(ROOT, "tools", "bot", "join-check.ts"), "--attach", `${up.box.ip}:${PORT}`, "--bots", a.bots!, "--seconds", a.seconds!, "--version", up.mc, ...(m.channels ? ["--channels-in", chFile] : ["--vanilla", up.mc])], { stdout: "pipe", stderr: "pipe" });
    const ticks: string[] = [];
    const tickTimer = setInterval(() => { const f = up.box.outputCount; up.box.console(["neoforge tps", "tick query"]); setTimeout(() => ticks.push(...up.box.lines.slice(-(up.box.outputCount - f)).filter((l) => /TPS|tick time|Target tick rate|Average time per tick/i.test(l))), 1500); }, 15_000);
    const [out, err, code] = await Promise.all([new Response(jc.stdout).text(), new Response(jc.stderr).text(), jc.exited]);
    clearInterval(tickTimer);
    writeFileSync(join(run.dir, `load-${kind}.join-check.log`), out + "\n" + err);
    const summary = out.match(/^join-check: .*$/m)?.[0] ?? `join-check exit ${code}`;
    log(`load on ${kind}: ${summary}`);
    for (const t of ticks.filter((l) => /Overall|Average|minecraft:overworld/.test(l)).slice(-4)) log(`  ${t.replace(/^\[[^\]]*\] \[[^\]]*\]: /, "")}`);
    loads.push({ kind, ok: code === 0, summary, ticks: ticks.slice(-12), rssMb: up.box.rssMb() });
    await up.box.stop();
  }
  run.row(`warmstart-${day()}.jsonl`, { kind: "parity-load", image: a.name, server: m.pack.label, bots: Number(a.bots), seconds: Number(a.seconds), runs: loads });
  return oracleSame && !fpDiff.flat().length && loads.every((l) => l.ok) ? 0 : 1;
}

// ---------------- main ----------------

function needsOf(): Needs {
  const usage = "usage: warmstart.ts checkpoint --server <pack:..|vanilla:..> --name N | restore|measure|parity|check --name N";
  if (!["checkpoint", "restore", "measure", "parity", "check", "packets"].includes(cmd)) throw new Error(usage);
  if (cmd === "packets") return { files: positionals.slice(1, 3).map((f) => ({ path: f, what: "raw login packet dir", fix: "give two <run log dir>/<id>.packets dirs" })) };
  if (!a.name) throw new Error(`--name is required\n${usage}`);
  const needs: Needs = { bins: ["docker", "du"], diskGb: 20, memGb: 12 };
  needs.check = () => {
    const r = Bun.spawnSync(["docker", "info", "-f", "{{.ServerVersion}}"], { stdout: "pipe", stderr: "pipe" });
    return r.exitCode === 0 ? [] : [`docker is not usable by this user (${r.stderr.toString().trim().slice(0, 160)}): add the user to the docker group, or run where a privileged container is allowed (docs/warmstart.md "Where it runs")`];
  };
  if (cmd === "checkpoint") {
    if (!a.server) throw new Error(`checkpoint needs --server pack:<name or dir> | vanilla:<mc>\n${usage}`);
    const [kind, ...rest] = a.server.split(":");
    const p = kind === "pack" ? parsePackArg(rest.join(":")) : {};
    if (kind === "pack" && p.name) needs.packs = [p.name];
    else if (kind === "pack") needs.files = [{ path: home(rest.join(":")), what: "pack server folder", fix: "install it first, or use a pinned pack:<name>" }];
    else if (kind === "vanilla") needs.vanilla = [rest.join(":")];
  }
  return needs;
}

await main(`warmstart-${cmd ?? "usage"}`, needsOf, async (r) => {
  run = r;
  if (cmd === "checkpoint") return checkpoint();
  if (cmd === "restore") return restoreHold();
  if (cmd === "measure") return measure();
  if (cmd === "parity") return parity();
  if (cmd === "packets") {
    const rows = diffPacketDirs(positionals[1], positionals[2]);
    const by = (v: string) => rows.filter((r) => r.verdict === v);
    log(`${rows.length} kinds of login packet: ${by("same").length} same, ${by("order").length} same packets in another order, ${by("differs").length} differ`);
    for (const r of by("differs")) log(`  ${r.key}: ${r.detail}`);
    return by("differs").length ? 1 : 0;
  }
  if (cmd === "check") {
    const m = loadManifest();
    const { refuse, notes } = restoreChecks(m, m.pack.src);
    for (const n of notes) log(`note: ${n}`);
    for (const x of refuse) log(`refuse: ${x}`);
    log(refuse.length ? `${a.name} may NOT be restored here` : `${a.name} may be restored here (${m.pack.label}, ${m.cpu.model}, ${IMAGE})`);
    return refuse.length ? 1 : 0;
  }
});
