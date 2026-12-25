// Unit and CLI dry-run tests for the 4-base disjoint-island runner.
import { expect, test } from "bun:test";
import { assertSafePortPair, isForbiddenServicePort, summarizeTickSamples, validatePortRangeEnv } from "./run-4base.ts";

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

