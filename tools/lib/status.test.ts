import { expect, test } from "bun:test";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { ROOT } from "./machine.ts";
import { collectStatus, formatStatus, summarizeMapDir, summarizeResultsDir } from "../status.ts";

const TMP = join(ROOT, ".runs", "test-status");

test("summarizeMapDir counts rows by finder and status plus expect file", () => {
  rmSync(TMP, { recursive: true, force: true });
  mkdirSync(TMP, { recursive: true });
  writeFileSync(join(TMP, "demo.jsonl"), [
    JSON.stringify({ finder: "F1", status: "found" }),
    JSON.stringify({ finder: "F1", status: "proven" }),
    JSON.stringify({ finder: "F3", status: "found" }),
  ].join("\n") + "\n");
  writeFileSync(join(TMP, "demo.expect.json"), JSON.stringify([{ id: 1 }, { id: 2 }]));
  const res = summarizeMapDir(TMP);
  expect(res.length).toBe(1);
  expect(res[0].total).toBe(3);
  expect(res[0].byFinder).toEqual({ F1: 2, F3: 1 });
  expect(res[0].byStatus).toEqual({ found: 2, proven: 1 });
  expect(res[0].expectCases).toBe(2);
  rmSync(TMP, { recursive: true, force: true });
});

test("summarizeResultsDir counts rows in jsonl receipts", () => {
  rmSync(TMP, { recursive: true, force: true });
  mkdirSync(TMP, { recursive: true });
  writeFileSync(join(TMP, "sample.jsonl"), '{"ok":true}\n{"ok":true}\n');
  const res = summarizeResultsDir(TMP, 5);
  expect(res.length).toBe(1);
  expect(res[0].file).toBe("sample.jsonl");
  expect(res[0].rows).toBe(2);
  rmSync(TMP, { recursive: true, force: true });
});

test("collectStatus and formatStatus run cleanly on the repo", () => {
  const s = collectStatus(ROOT);
  expect(s.packs.length).toBeGreaterThan(0);
  expect(s.recipes.timed).toContain("atm10-ticks");
  const out = formatStatus(s);
  expect(out).toContain("MC Hyper Status");
  expect(out).toContain("Server Map");
});
