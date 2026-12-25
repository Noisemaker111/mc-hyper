// aot-bucket: stub gate (pure), baseline diff (pure), tier-0 corpus scan and CLI exit codes.
import { expect, test } from "bun:test";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ROOT } from "./machine.ts";
import { diffBucket, scanBucket, scanStubsInRust, defaultCorpus, type BucketItem } from "../aot-bucket.ts";

const item = (patch: Partial<BucketItem>): BucketItem => ({
  name: "example/Thing",
  kind: "class",
  methods: 3,
  unsupportedOpcodes: [],
  scanMs: 1,
  shapeHashesCount: 2,
  ...patch,
});

test("stub gate: todo, unimplemented and silent swallows are reported with file and line", () => {
  const text = [
    "fn a() {", // 1
    "    todo!()", // 2
    "}", // 3
    "fn b() { unimplemented!() }", // 4
    "fn c(x: Result<i32, i32>) { match x { Err(_) => {}, _ => {} } }", // 5
    "fn d() -> i32 { let _ = compute(); 1 }", // 6
    "// todo!() inside a comment is not a stub", // 7
    "fn e() { let s = \"todo!()\"; }", // 8
    "#[cfg(test)]", // 9
    "mod tests { fn t() { todo!() } }", // 10
  ].join("\n");
  const report = scanStubsInRust([{ path: "src/lib.rs", text }]);
  expect(report.total).toBe(4);
  expect(report.stubs.map((s) => s.line)).toEqual([2, 4, 5, 6]);
  expect(report.byKind.todo).toBe(1);
  expect(report.byKind.unimplemented).toBe(1);
  expect(report.byKind["silent-swallow"]).toBe(2);
  expect(report.stubs.every((s) => s.path === "src/lib.rs")).toBe(true);
});

test("diff: identical buckets are ok, scan-time noise alone is not a regression", () => {
  const base = [item({})];
  const cur = [item({ scanMs: 99 })];
  const d = diffBucket(cur, base);
  expect(d.ok).toBe(true);
  expect(d.rows[0].status).toBe("same");
  expect(d.regressions).toEqual([]);
});

test("diff: fewer methods, fewer hashes, new unsupported opcodes and removals regress; additions do not", () => {
  const base = [
    item({ name: "a/Same" }),
    item({ name: "b/Fewer" }),
    item({ name: "c/Hashes" }),
    item({ name: "d/Opcodes" }),
    item({ name: "e/Gone" }),
  ];
  const cur = [
    item({ name: "a/Same" }),
    item({ name: "b/Fewer", methods: 2 }),
    item({ name: "c/Hashes", shapeHashesCount: 1 }),
    item({ name: "d/Opcodes", unsupportedOpcodes: ["op186"] }),
    item({ name: "f/New" }),
  ];
  const d = diffBucket(cur, base);
  expect(d.ok).toBe(false);
  expect(d.regressions.map((r) => r.name).sort()).toEqual(["b/Fewer", "c/Hashes", "d/Opcodes", "e/Gone"]);
  const byName = new Map(d.rows.map((r) => [r.name, r]));
  expect(byName.get("f/New")!.status).toBe("new");
  expect(byName.get("e/Gone")!.status).toBe("regression");
  expect(byName.get("d/Opcodes")!.newUnsupported).toEqual(["op186"]);
  expect(byName.get("b/Fewer")!.methodsDelta).toBe(-1);
  expect(d.counts.regression).toBe(4);
});

test("tier 0 scan covers fixture classes and sources with per-item facts and no JVM", () => {
  const bucket = scanBucket(defaultCorpus(0), 0);
  expect(bucket.tier).toBe(0);
  expect(bucket.items.length).toBeGreaterThanOrEqual(20);
  const kinds = new Set(bucket.items.map((i) => i.kind));
  expect(kinds.has("class")).toBe(true);
  expect(kinds.has("java")).toBe(true);
  for (const i of bucket.items) {
    expect(typeof i.name).toBe("string");
    expect(i.methods).toBeGreaterThanOrEqual(0);
    expect(Array.isArray(i.unsupportedOpcodes)).toBe(true);
    expect(i.unsupportedOpcodes.length).toBeLessThanOrEqual(5);
    expect(i.scanMs).toBeGreaterThanOrEqual(0);
    expect(i.shapeHashesCount).toBeGreaterThanOrEqual(0);
  }
  const netClass = bucket.items.find((i) => i.kind === "class" && i.name === "mod/Network");
  expect(netClass).toBeDefined();
  expect(netClass!.methods).toBeGreaterThanOrEqual(2);
  expect(netClass!.shapeHashesCount).toBeGreaterThanOrEqual(1);
  const netJava = bucket.items.find((i) => i.kind === "java" && i.name.endsWith("Network.java"));
  expect(netJava).toBeDefined();
  expect(netJava!.methods).toBe(2);
});

function runCli(args: string[]): { code: number; out: string } {
  const p = Bun.spawnSync(["bun", join(ROOT, "tools", "aot-bucket.ts"), ...args], { stdout: "pipe", stderr: "pipe" });
  return { code: p.exitCode, out: `${p.stdout.toString()}${p.stderr.toString()}` };
}

test("CLI: save then compare a baseline; a tampered baseline regresses with exit 1", () => {
  const dir = mkdtempSync(join(tmpdir(), "aot-bucket-"));
  try {
    const basePath = join(dir, "baseline.json");
    const save = runCli(["--tier", "0", "--save-baseline", basePath]);
    expect(save.code).toBe(0);
    expect(existsSync(basePath)).toBe(true);
    const parsed = JSON.parse(readFileSync(basePath, "utf8")) as { items: BucketItem[] };
    expect(parsed.items.length).toBeGreaterThan(0);

    const same = runCli(["--tier", "0", "--baseline", basePath]);
    expect(same.code).toBe(0);
    expect(same.out).toContain("regressions=0");
    expect(same.out.length).toBeLessThanOrEqual(2048);

    parsed.items[0].methods += 5;
    writeFileSync(basePath, JSON.stringify(parsed));
    const regressed = runCli(["--tier", "0", "--baseline", basePath]);
    expect(regressed.code).toBe(1);
    expect(regressed.out).toContain("regression");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

