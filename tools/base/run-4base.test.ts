// Unit and CLI dry-run tests for the 4-base disjoint-island runner.
import { expect, test } from "bun:test";
import { join } from "node:path";
import { ROOT } from "../lib/machine.ts";
import { planMultiBase } from "./multi-base.ts";
import {
  assertSafePortPair,
  formatDryRunReport,
  formatMeltdownSummary,
  isForbiddenServicePort,
  parseRun4BaseArgs,
  summarizeTickSamples,
  validatePortRangeEnv,
} from "./run-4base.ts";

test("isForbiddenServicePort blocks all forbidden host service ports and allows safe loopback ports", () => {
  for (const p of [7777, 7785, 7799, 7877, 7878, 8080, 8790, 27015, 27025, 27035, 27115, 27120]) {
    expect(isForbiddenServicePort(p), `port ${p}`).toBe(true);
    expect(() => assertSafePortPair(p, p + 1)).toThrow(/forbidden/i);
  }
  for (const p of [7776, 7800, 7876, 7879, 8081, 8791, 27014, 27036, 25600, 25601, 25798, 25799]) {
    expect(isForbiddenServicePort(p), `port ${p}`).toBe(false);
  }
  expect(() => assertSafePortPair(25600, 25601)).not.toThrow();
  expect(() => assertSafePortPair(25798, 25799)).not.toThrow();
  expect(() => assertSafePortPair(25598, 25599)).toThrow(/outside safe loopback range/);
  expect(() => validatePortRangeEnv("7777-7799")).toThrow(/25600..25799|forbidden/i);
  expect(() => validatePortRangeEnv("25600-25610")).not.toThrow();
});

test("parseRun4BaseArgs parses valid flags and rejects out-of-range or unknown flags", () => {
  expect(parseRun4BaseArgs([])).toEqual({
    bases: 4,
    stride: 256,
    settleS: 20,
    measureS: 45,
    cpus: 4,
    dryRun: false,
    help: false,
  });

  expect(
    parseRun4BaseArgs([
      "--pack",
      "demo-pack",
      "--bases",
      "4",
      "--stride",
      "512",
      "--settle-s",
      "10",
      "--measure-s",
      "30",
      "--cpus",
      "6",
      "--out",
      "results/4base.jsonl",
      "--dry-run",
    ]),
  ).toEqual({
    pack: "demo-pack",
    bases: 4,
    stride: 512,
    settleS: 10,
    measureS: 30,
    cpus: 6,
    out: "results/4base.jsonl",
    dryRun: true,
    help: false,
  });

  expect(parseRun4BaseArgs(["--help"]).help).toBe(true);
  expect(() => parseRun4BaseArgs(["--bases", "99"])).toThrow(/Invalid --bases 99/);
  expect(() => parseRun4BaseArgs(["--bases", "0"])).toThrow(/Invalid --bases 0/);
  expect(() => parseRun4BaseArgs(["--stride", "0"])).toThrow(/Invalid --stride 0/);
  expect(() => parseRun4BaseArgs(["--measure-s", "0"])).toThrow(/Invalid --measure-s 0/);
  expect(() => parseRun4BaseArgs(["--bogus"])).toThrow("Unknown flag: --bogus");
  expect(() => parseRun4BaseArgs(["--pack"])).toThrow("Missing value for --pack");
});

test("summarizeTickSamples computes healthy 20-TPS vs meltdown summaries accurately", () => {
  const healthy = summarizeTickSamples([12, 12, 12, 12, 12]);
  expect(healthy).toEqual({
    count: 5,
    p50Ms: 12,
    p95Ms: 12,
    maxMs: 12,
    tps: 20.0,
    overBudgetPct: 0,
  });

  const meltdown = summarizeTickSamples([210, 210, 210, 210, 210]);
  expect(meltdown).toEqual({
    count: 5,
    p50Ms: 210,
    p95Ms: 210,
    maxMs: 210,
    tps: 4.76,
    overBudgetPct: 100,
  });

  const mixed = summarizeTickSamples([10, 20, 60, 80]);
  expect(mixed.count).toBe(4);
  expect(mixed.p50Ms).toBe(20);
  expect(mixed.maxMs).toBe(80);
  expect(mixed.tps).toBe(20);
  expect(mixed.overBudgetPct).toBe(50);

  expect(summarizeTickSamples([])).toEqual({
    count: 0,
    p50Ms: 0,
    p95Ms: 0,
    maxMs: 0,
    tps: 0,
    overBudgetPct: 0,
  });
});

test("formatMeltdownSummary and formatDryRunReport stay compact under 2 KB", () => {
  const plan = planMultiBase({ bases: 4, stride: 256 });
  const cfg = parseRun4BaseArgs(["--dry-run", "--bases", "4"]);
  const dry = formatDryRunReport(plan, cfg);
  expect(dry.length).toBeLessThan(2048);

  const summary = summarizeTickSamples([210, 215, 220, 225]);
  const table = formatMeltdownSummary(plan, summary, 420);
  expect(table.length).toBeLessThan(2048);
  expect(table).toContain("stock");
  expect(table).toContain("native-rt");
  expect(table).toContain("4.65");
});

test("CLI --dry-run --bases 4 runs in <1s, exits 0, and prints expected totals and disjoint=true", () => {
  const script = join(ROOT, "tools", "base", "run-4base.ts");
  const t0 = performance.now();
  const proc = Bun.spawnSync([process.execPath, script, "--dry-run", "--bases", "4"], {
    cwd: ROOT,
    stdout: "pipe",
    stderr: "pipe",
  });
  const elapsedMs = performance.now() - t0;
  const out = proc.stdout.toString();

  expect(proc.exitCode).toBe(0);
  expect(elapsedMs).toBeLessThan(1000);
  expect(out.length).toBeLessThan(2048);
  for (const frag of [
    "bases=4",
    "pipes=800",
    "drawers=256",
    "mobs=160",
    "items=400",
    "forceloaded=392",
    "disjoint=true",
  ]) {
    expect(out).toContain(frag);
  }

  const bogus = Bun.spawnSync([process.execPath, script, "--bogus"], {
    cwd: ROOT,
    stdout: "pipe",
    stderr: "pipe",
  });
  expect(bogus.exitCode).toBe(2);

  const help = Bun.spawnSync([process.execPath, script, "--help"], {
    cwd: ROOT,
    stdout: "pipe",
    stderr: "pipe",
  });
  expect(help.exitCode).toBe(0);
});
