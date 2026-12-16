#!/usr/bin/env bun
// 4-base disjoint-island stock server meltdown runner and dry-run planner.
// CLI: bun tools/base/run-4base.ts [--pack <dir>] [--bases <1..16>] [--stride <n>] [--settle-s <n>] [--measure-s <n>] [--cpus <n>] [--out <jsonl>] [--dry-run] [--help]
import { appendFileSync, existsSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { prepareServer, startServer } from "../lib/launch.ts";
import { releasePort } from "../lib/lock.ts";
import { ROOT } from "../lib/machine.ts";
import { RunFailure, main } from "../lib/run.ts";
import { freePort, type Server } from "../lib/server.ts";
import { pct } from "../lib/stats.ts";
import { VIEW } from "../lib/world.ts";
import { resolveTarget } from "../targets.ts";
import { buildBase, checkIds, type BaseProof } from "./build.ts";
import { assertDisjointBases, planMultiBase, type MultiBasePlan } from "./multi-base.ts";

export const SAFE_PORT_MIN = 25600;
export const SAFE_PORT_MAX = 25799;

export const USAGE =
  "Usage: bun tools/base/run-4base.ts [--pack <dir>] [--bases <1..16>] [--stride <n>] [--settle-s <n>] [--measure-s <n>] [--cpus <n>] [--out <jsonl-path>] [--dry-run] [--help]";

export interface Run4BaseConfig {
  pack?: string;
  bases: number;
  stride: number;
  settleS: number;
  measureS: number;
  cpus: number;
  out?: string;
  dryRun: boolean;
  help: boolean;
}

export interface TickMeltdownSummary {
  count: number;
  p50Ms: number;
  p95Ms: number;
  maxMs: number;
  tps: number;
  overBudgetPct: number;
}

/** Returns true for host service ports that must never be bound by test servers. */
export function isForbiddenServicePort(port: number): boolean {
  if (!Number.isInteger(port)) return false;
  if (port >= 7777 && port <= 7799) return true;
  if (port >= 7877 && port <= 7878) return true;
  if (port === 8080 || port === 8790) return true;
  if (port >= 27015 && port <= 27035) return true;
  if (port === 27115 || port === 27120) return true;
  return false;
}

/** Asserts that both game and RCON ports are safe loopback ports and outside forbidden ranges. */
export function assertSafePortPair(port: number, rconPort = port + 1): void {
  if (!Number.isInteger(port) || !Number.isInteger(rconPort)) {
    throw new Error(`Invalid port pair ${port}/${rconPort}: expected integer ports`);
  }
  if (isForbiddenServicePort(port) || isForbiddenServicePort(rconPort)) {
    throw new Error(`Refusing forbidden service port pair ${port}/${rconPort}`);
  }
  if (port < SAFE_PORT_MIN || rconPort > SAFE_PORT_MAX) {
    throw new Error(`Port pair ${port}/${rconPort} outside safe loopback range ${SAFE_PORT_MIN}..${SAFE_PORT_MAX}`);
  }
}

/** Validates MCHYPER_PORTS when set so startServer never attempts to bind a forbidden port. */
export function validatePortRangeEnv(raw = process.env.MCHYPER_PORTS): void {
  if (!raw) return;
  const parts = raw.split("-");
  if (parts.length !== 2) throw new Error(`Invalid MCHYPER_PORTS=${raw}: expected lo-hi`);
  const lo = Number(parts[0]);
  const hi = Number(parts[1]);
  if (!Number.isInteger(lo) || !Number.isInteger(hi) || hi < lo + 1) {
    throw new Error(`Invalid MCHYPER_PORTS=${raw}: expected integer lo-hi with hi >= lo + 1`);
  }
  if (lo < SAFE_PORT_MIN || hi > SAFE_PORT_MAX) {
    throw new Error(`Refusing MCHYPER_PORTS=${raw}: must stay within ${SAFE_PORT_MIN}..${SAFE_PORT_MAX}`);
  }
  for (let p = lo; p <= hi; p++) {
    if (isForbiddenServicePort(p)) {
      throw new Error(`Refusing MCHYPER_PORTS=${raw}: includes forbidden service port ${p}`);
    }
  }
}

/** Parses closed CLI flags for run-4base; throws on unknown flags, missing values, or out-of-range numbers. */
export function parseRun4BaseArgs(argv: string[]): Run4BaseConfig {
  const cfg: Run4BaseConfig = {
    bases: 4,
    stride: 256,
    settleS: 20,
    measureS: 45,
    cpus: 4,
    dryRun: false,
    help: false,
  };
  const needVal = (flag: string, val: string | undefined): string => {
    if (val === undefined || val.startsWith("--")) throw new Error(`Missing value for ${flag}`);
    return val;
  };
  const intVal = (flag: string, raw: string, min: number, max?: number): number => {
    const n = Number(raw);
    if (!Number.isInteger(n) || n < min || (max !== undefined && n > max)) {
      throw new Error(`Invalid ${flag} ${raw} (expected integer in ${min}..${max ?? "inf"})`);
    }
    return n;
  };
  const numVal = (flag: string, raw: string, min: number, strictPositive = false): number => {
    const n = Number(raw);
    const bad = !Number.isFinite(n) || (strictPositive ? n <= min : n < min);
    if (bad) {
      throw new Error(`Invalid ${flag} ${raw} (expected number ${strictPositive ? ">" : ">="} ${min})`);
    }
    return n;
  };

  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--dry-run") cfg.dryRun = true;
    else if (a === "--help" || a === "-h") cfg.help = true;
    else if (a === "--pack") cfg.pack = needVal(a, argv[++i]);
    else if (a === "--out") cfg.out = needVal(a, argv[++i]);
    else if (a === "--bases") cfg.bases = intVal(a, needVal(a, argv[++i]), 1, 16);
    else if (a === "--stride") cfg.stride = intVal(a, needVal(a, argv[++i]), 1);
    else if (a === "--settle-s") cfg.settleS = numVal(a, needVal(a, argv[++i]), 0, false);
    else if (a === "--measure-s") cfg.measureS = numVal(a, needVal(a, argv[++i]), 0, true);
    else if (a === "--cpus") cfg.cpus = numVal(a, needVal(a, argv[++i]), 0, true);
    else if (a.startsWith("-")) throw new Error(`Unknown flag: ${a}`);
    else throw new Error(`Unexpected argument: ${a}`);
  }
  return cfg;
}

/** Summarizes tick durations (ms) into p50, p95, max, effective TPS, and over-50ms budget percentage. */
export function summarizeTickSamples(msptSamples: number[]): TickMeltdownSummary {
  const valid = msptSamples.filter((x) => Number.isFinite(x) && x >= 0).sort((a, b) => a - b);
  if (valid.length === 0) {
    return { count: 0, p50Ms: 0, p95Ms: 0, maxMs: 0, tps: 0, overBudgetPct: 0 };
  }
  const p50Raw = pct(valid, 50)!;
  const p95Raw = pct(valid, 95)!;
  const maxRaw = valid[valid.length - 1];
  const tpsRaw = Math.min(20, 1000 / Math.max(50, p50Raw));
  const overCount = valid.filter((x) => x > 50).length;
  const overBudgetRaw = (overCount / valid.length) * 100;
  return {
    count: valid.length,
    p50Ms: +p50Raw.toFixed(2),
    p95Ms: +p95Raw.toFixed(2),
    maxMs: +maxRaw.toFixed(2),
    tps: +tpsRaw.toFixed(2),
    overBudgetPct: +overBudgetRaw.toFixed(2),
  };
}

/** Formats a compact (<2 KB) head-to-head meltdown table comparing stock vs optional native p50 microseconds. */
export function formatMeltdownSummary(
  plan: MultiBasePlan,
  summary: TickMeltdownSummary,
  rustP50Us?: number,
): string {
  const t = plan.totals;
  const lines: string[] = [
    `run-4base bases=${t.bases} stride=${plan.stride} pipes=${t.pipes} drawers=${t.drawers} mobs=${t.mobs} items=${t.items} forceloaded=${t.forceloadedChunks} commands=${t.commands} disjoint=true`,
    `samples=${summary.count} over_budget_pct=${summary.overBudgetPct}%`,
    `runtime        p50_ms    p95_ms    max_ms      tps  speedup`,
    `stock      ${summary.p50Ms.toFixed(2).padStart(10)}${summary.p95Ms.toFixed(2).padStart(10)}${summary.maxMs.toFixed(2).padStart(10)}${summary.tps.toFixed(2).padStart(9)}     1.0x`,
  ];
  if (rustP50Us !== undefined && Number.isFinite(rustP50Us) && rustP50Us > 0) {
    const rustP50Ms = rustP50Us / 1000;
    const rustTps = Math.min(20, 1000 / Math.max(50, rustP50Ms));
    const speedup = (summary.p50Ms * 1000) / rustP50Us;
    lines.push(
      `native-rt  ${rustP50Ms.toFixed(3).padStart(10)}${"-".padStart(10)}${"-".padStart(10)}${rustTps.toFixed(2).padStart(9)}  ${speedup.toFixed(1).padStart(6)}x`,
    );
  }
  const joined = lines.join("\n");
  return joined.length < 2048 ? joined : joined.slice(0, 2044) + "...";
}

/** Formats a compact (<2 KB) dry-run plan and port-safety audit without touching any server process. */
export function formatDryRunReport(plan: MultiBasePlan, config: Run4BaseConfig): string {
  assertDisjointBases(plan);
  const t = plan.totals;
  const lines: string[] = [
    `run-4base dry-run bases=${t.bases} stride=${plan.stride} settle_s=${config.settleS} measure_s=${config.measureS} cpus=${config.cpus}${config.pack ? ` pack=${config.pack}` : ""}`,
    `totals pipes=${t.pipes} drawers=${t.drawers} networks=${t.ae2Networks} mobs=${t.mobs} items=${t.items} entities=${t.entities} forceloaded=${t.forceloadedChunks} commands=${t.commands} disjoint=true`,
    `port-safety allowed_loopback=${SAFE_PORT_MIN}..${SAFE_PORT_MAX} forbidden_ports_blocked=true`,
  ];
  for (const e of plan.entries) {
    lines.push(
      `#${e.index} origin=${e.origin.x},${e.origin.z} chunks=${e.chunks.x0},${e.chunks.z0}..${e.chunks.x1},${e.chunks.z1} pipes=${e.pipes} drawers=${e.drawers} mobs=${e.mobs} items=${e.items} forceloaded=${e.forceloadedChunks}`,
    );
  }
  const joined = lines.join("\n");
  return joined.length < 2048 ? joined : joined.slice(0, 2044) + "...";
}

async function runLive(config: Run4BaseConfig): Promise<void> {
  if (!config.pack) {
    console.error(`Missing required --pack <dir> for live execution\n${USAGE}`);
    process.exit(2);
  }
  validatePortRangeEnv();
  const plan = planMultiBase({ bases: config.bases, stride: config.stride });
  assertDisjointBases(plan);

  await main("run-4base", { diskGb: 2, memGb: 4 }, async (run) => {
    const target = await resolveTarget(`pack:${config.pack}`);
    const prep = await prepareServer(target);
    if (target.packSrc) {
      checkIds(plan.entries[0].plan, join(target.packSrc, "mods"));
    }

    const candidatePort = await freePort(SAFE_PORT_MIN, SAFE_PORT_MAX);
    assertSafePortPair(candidatePort, candidatePort + 1);
    releasePort(candidatePort);

    await run.lease();
    const dir = join(ROOT, ".runs", "runs", `4base-${run.id}`);
    mkdirSync(dir, { recursive: true });
    if (prep.prepareDir) await prep.prepareDir(dir);
    const probeOut = join(dir, "probe.jsonl");

    let server: Server | undefined;
    try {
      server = await startServer(run, {
        id: `4base-${run.id.slice(-4)}`,
        t: target,
        prep,
        dir,
        extraJvm: [],
        probeOut,
        cpus: config.cpus,
        properties: {
          ...(prep.packProps ?? {}),
          "allow-flight": true,
          "view-distance": VIEW,
          "simulation-distance": VIEW,
          "sync-chunk-writes": false,
          "network-compression-threshold": 256,
          "rate-limit": 0,
        },
      });
      assertSafePortPair(server.spec.port, server.spec.rconPort);

      const proofs: BaseProof[] = [];
      for (const entry of plan.entries) {
        run.log(`building base #${entry.index} at (${entry.origin.x}, ${entry.origin.z})`);
        proofs.push(await buildBase(server, entry.plan, run.log, config.settleS));
      }

      const t0 = Date.now();
      run.log(`measuring ${plan.bases} bases for ${config.measureS} s`);
      await Promise.race([Bun.sleep(config.measureS * 1000), server.child!.died()]);
      const t1 = Date.now();
      if (server.exited) {
        throw new RunFailure(`server exited during measurement: ${server.child?.describeExit()}`);
      }

      const ticksMs = existsSync(probeOut)
        ? readFileSync(probeOut, "utf8")
            .split("\n")
            .filter(Boolean)
            .map((l) => JSON.parse(l) as { ts?: number; ticks?: number[] })
            .filter((p) => typeof p.ts === "number" && p.ts > t0 && p.ts <= t1 + 500 && Array.isArray(p.ticks))
            .flatMap((p) => p.ticks!.map((n) => n / 1e6))
        : [];

      const summary = summarizeTickSamples(ticksMs);
      console.log(formatMeltdownSummary(plan, summary));

      if (config.out) {
        const outPath = resolve(config.out);
        mkdirSync(dirname(outPath), { recursive: true });
        const receipt = {
          type: "run-4base",
          at: new Date().toISOString(),
          runId: run.id,
          target: target.id,
          mc: target.mc,
          loader: target.loader,
          bases: plan.bases,
          stride: plan.stride,
          totals: plan.totals,
          port: server.spec.port,
          rconPort: server.spec.rconPort,
          settleS: config.settleS,
          measureS: +((t1 - t0) / 1000).toFixed(2),
          cpus: config.cpus,
          proofs,
          summary,
        };
        appendFileSync(outPath, JSON.stringify(receipt) + "\n");
        run.log(`wrote receipt to ${outPath}`);
      }
    } finally {
      await server?.stop();
      for (const sub of ["world", "mods", "logs", "libraries"]) {
        rmSync(join(dir, sub), { recursive: true, force: true });
      }
    }
  });
}

if (import.meta.main) {
  let config: Run4BaseConfig;
  try {
    config = parseRun4BaseArgs(process.argv.slice(2));
  } catch (e) {
    console.error(`${(e as Error).message}\n${USAGE}`);
    process.exit(2);
  }
  if (config.help) {
    console.log(USAGE);
    process.exit(0);
  }
  if (config.dryRun) {
    try {
      validatePortRangeEnv();
      const plan = planMultiBase({ bases: config.bases, stride: config.stride });
      console.log(formatDryRunReport(plan, config));
      process.exit(0);
    } catch (e) {
      console.error(`${(e as Error).message}\n${USAGE}`);
      process.exit(2);
    }
  }
  await runLive(config);
}
