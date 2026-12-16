// pack-matrix: argument parsing, pack_doctor line parsing, matrix
// formatting (<=2 KB), JSON receipts, scan discovery, exit-2 paths.
import { expect, test } from "bun:test";
import { mkdtempSync, mkdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ROOT } from "./machine.ts";
import {
  ArgError,
  buildReceipt,
  discoverDirs,
  formatMatrix,
  parseArgs,
  parsePackDoctorLine,
  type MatrixRow,
} from "../pack-matrix.ts";

const SAMPLE =
  "pack_doctor loader=NeoForge mc=1.21.1 mods=12 plugins=3 coremods=0 mixin_configs=4 mixin_entries=9 claims=2 active_families=F1,F2 yielded=- verdict=ready worlds=1 config=true kubejs=false datapacks=true elapsed_ms=17";

test("parseArgs: repeated --dir/--scan-root, --out, --limit, --help", () => {
  const opts = parseArgs([
    "--dir", "alpha=/srv/example/alpha",
    "--dir", "beta=/srv/example/beta",
    "--scan-root", "/srv/example/root",
    "--scan-root", "/srv/example/other",
    "--out", "/tmp/receipt.json",
    "--limit", "5",
  ]);
  expect(opts.dirs).toEqual([
    { label: "alpha", path: "/srv/example/alpha" },
    { label: "beta", path: "/srv/example/beta" },
  ]);
  expect(opts.scanRoots).toEqual(["/srv/example/root", "/srv/example/other"]);
  expect(opts.out).toBe("/tmp/receipt.json");
  expect(opts.limit).toBe(5);
  expect(opts.help).toBe(false);
  expect(parseArgs(["--help"]).help).toBe(true);
  expect(parseArgs([])).toEqual({ dirs: [], scanRoots: [], help: false });
});

test("parseArgs: unknown flags and malformed values throw exit-2 ArgError", () => {
  const bad: string[][] = [
    ["--bogus"],
    ["positional"],
    ["--dir"],
    ["--dir", "no-equals-sign"],
    ["--dir", "=path-only"],
    ["--dir", "label="],
    ["--scan-root"],
    ["--limit", "0"],
    ["--limit", "-3"],
    ["--limit", "1.5"],
    ["--limit", "many"],
  ];
  for (const argv of bad) {
    try {
      parseArgs(argv);
      throw new Error(`expected ArgError for ${argv.join(" ")}`);
    } catch (e) {
      expect(e).toBeInstanceOf(ArgError);
      expect((e as ArgError).exitCode).toBe(2);
    }
  }
});

test("parsePackDoctorLine: loader/era/jars/mixins/verdict/active-yielded/elapsed", () => {
  const row = parsePackDoctorLine("alpha", SAMPLE);
  expect(row).toEqual({
    label: "alpha",
    path: "",
    era: "1.21.1",
    loader: "NeoForge",
    jars: 15,
    mixins: 4,
    verdict: "ready",
    active: "F1,F2",
    yielded: "-",
    activeYielded: "F1,F2/-",
    elapsedMs: 17,
  });
  expect(parsePackDoctorLine("x", "not a doctor line")).toBeNull();
  expect(parsePackDoctorLine("x", "pack_doctor loader=Vanilla elapsed_ms=1")).toBeNull();
});

function row(label: string, overrides: Partial<MatrixRow> = {}): MatrixRow {
  return {
    label,
    path: `/srv/example/${label}`,
    era: "1.20.1",
    loader: "Fabric",
    jars: 3,
    mixins: 1,
    verdict: "ready",
    active: "F1",
    yielded: "-",
    activeYielded: "F1/-",
    elapsedMs: 2,
    ...overrides,
  };
}

test("formatMatrix: header + sorted rows, stays <=2 KB", () => {
  const out = formatMatrix([row("beta"), row("alpha")]);
  const lines = out.split("\n");
  expect(lines[0]).toBe("label | era | loader | jars | mixins | verdict | active_yielded | elapsed_ms");
  expect(lines[1].startsWith("alpha | 1.20.1 | Fabric | 3 | 1 | ready | F1/- | 2")).toBe(true);
  expect(lines[2].startsWith("beta |")).toBe(true);
  const many = Array.from({ length: 500 }, (_, i) => row(`pack-${String(i).padStart(4, "0")}`));
  expect(formatMatrix(many).length).toBeLessThanOrEqual(2048);
});

test("buildReceipt: deterministic JSON regardless of input order", () => {
  const a = buildReceipt([row("beta"), row("alpha")]);
  const b = buildReceipt([row("alpha"), row("beta")]);
  expect(JSON.stringify(a)).toBe(JSON.stringify(b));
  const parsed = JSON.parse(JSON.stringify(a)) as { rows: MatrixRow[] };
  expect(parsed.rows.map((r) => r.label)).toEqual(["alpha", "beta"]);
  expect(parsed.rows[0].activeYielded).toBe("F1/-");
});

test("discoverDirs: finds mods/, plugins/ and jar dirs, skips empty dirs, missing root throws", () => {
  const root = mkdtempSync(join(tmpdir(), "pack-matrix-"));
  const withMods = join(root, "with-mods", "server");
  const withPlugins = join(root, "with-plugins");
  const withJars = join(root, "with-jars");
  const empty = join(root, "empty");
  mkdirSync(join(withMods, "mods"), { recursive: true });
  mkdirSync(withPlugins, { recursive: true });
  mkdirSync(join(withPlugins, "plugins"), { recursive: true });
  mkdirSync(withJars, { recursive: true });
  mkdirSync(empty, { recursive: true });
  writeFileSync(join(withJars, "artifact.jar"), "x");
  const found = discoverDirs([root]);
  expect(found.map((t) => t.label)).toEqual(["server", "with-jars", "with-plugins"]);
  expect(found.map((t) => t.path)).toEqual([withMods, withJars, withPlugins]);
  expect(() => discoverDirs([join(root, "missing-root")])).toThrow(ArgError);
});

function runCli(args: string[]): { code: number; out: string } {
  const p = Bun.spawnSync(["bun", join(ROOT, "tools", "pack-matrix.ts"), ...args], {
    stdout: "pipe",
    stderr: "pipe",
  });
  return { code: p.exitCode, out: `${p.stdout.toString()}${p.stderr.toString()}` };
}

test("CLI: unknown flag, missing dir and no targets exit 2; --help exits 0", () => {
  expect(runCli(["--bogus"]).code).toBe(2);
  expect(runCli(["--dir", "ghost=/definitely/not/here-pack-matrix"]).code).toBe(2);
  expect(runCli(["--scan-root", "/definitely/not/here-pack-matrix"]).code).toBe(2);
  expect(runCli([]).code).toBe(2);
  const help = runCli(["--help"]);
  expect(help.code).toBe(0);
  expect(help.out).toContain("Usage:");
});
