// pack-matrix: argument parsing, pack_doctor line parsing (legacy and
// superseded forms), matrix formatting (<=2 KB), JSON receipts, smart
// label derivation, nested discovery, --min-jars/--filter/--sort-by-jars.
import { expect, test } from "bun:test";
import { mkdtempSync, mkdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ROOT } from "./machine.ts";
import {
  ArgError,
  buildReceipt,
  countShallowJars,
  discoverDirs,
  formatMatrix,
  parseArgs,
  parsePackDoctorLine,
  resolveTargets,
  smartLabel,
  type MatrixRow,
} from "../pack-matrix.ts";

const SAMPLE =
  "pack_doctor loader=LoaderA mc=era-v1 mods=12 plugins=3 coremods=0 mixin_configs=4 mixin_entries=9 claims=2 active_families=F1,F2 yielded=- verdict=ready worlds=1 config=true datapacks=true elapsed_ms=17";

const TRUMPS =
  "pack_doctor loader=LoaderB mc=era-v2 mods=20 plugins=2 coremods=1 mixin_configs=6 mixin_entries=30 claims=3 active_families=12/12 superseded=6 suppressed_mixins=14 yielded=0 verdict=ReadyMcHyperTrumps elapsed_ms=9";

test("parseArgs: repeated --dir/--scan-root/--filter, --out, --limit, --min-jars, --sort-by-jars, --help", () => {
  const opts = parseArgs([
    "--dir", "pack-a=/srv/example/pack-a",
    "--dir", "pack-b=/srv/example/pack-b",
    "--scan-root", "/srv/example/root",
    "--scan-root", "/srv/example/other",
    "--filter", "PACK",
    "--filter", "corpus",
    "--out", "/tmp/receipt.json",
    "--limit", "5",
    "--min-jars", "50",
    "--sort-by-jars",
  ]);
  expect(opts.dirs).toEqual([
    { label: "pack-a", path: "/srv/example/pack-a" },
    { label: "pack-b", path: "/srv/example/pack-b" },
  ]);
  expect(opts.scanRoots).toEqual(["/srv/example/root", "/srv/example/other"]);
  expect(opts.filters).toEqual(["PACK", "corpus"]);
  expect(opts.out).toBe("/tmp/receipt.json");
  expect(opts.limit).toBe(5);
  expect(opts.minJars).toBe(50);
  expect(opts.sortByJars).toBe(true);
  expect(opts.help).toBe(false);
  expect(parseArgs(["--help"]).help).toBe(true);
  expect(parseArgs([])).toEqual({ dirs: [], scanRoots: [], minJars: 1, filters: [], sortByJars: false, help: false });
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
    ["--min-jars", "0"],
    ["--min-jars", "-1"],
    ["--min-jars", "2.5"],
    ["--min-jars", "many"],
    ["--min-jars"],
    ["--filter"],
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

test("parsePackDoctorLine: legacy loader/era/jars/mixins/verdict/active-yielded/elapsed", () => {
  const row = parsePackDoctorLine("pack-a", SAMPLE);
  expect(row).toEqual({
    label: "pack-a",
    path: "",
    era: "era-v1",
    loader: "LoaderA",
    jars: 15,
    mixins: 4,
    verdict: "ready",
    active: "F1,F2",
    yielded: "-",
    superseded: "-",
    suppressedMixins: 0,
    activeYielded: "F1,F2/-",
    activeSuperseded: "F1,F2/-",
    elapsedMs: 17,
  });
  expect(parsePackDoctorLine("x", "not a doctor line")).toBeNull();
  expect(parsePackDoctorLine("x", "pack_doctor loader=LoaderZ elapsed_ms=1")).toBeNull();
});

test("parsePackDoctorLine: superseded fraction, suppressed_mixins and trumps verdict", () => {
  const row = parsePackDoctorLine("corpus-v2", TRUMPS);
  expect(row?.active).toBe("12/12");
  expect(row?.superseded).toBe("6");
  expect(row?.suppressedMixins).toBe(14);
  expect(row?.yielded).toBe("0");
  expect(row?.activeSuperseded).toBe("12/12 (sup=6)");
  expect(row?.verdict).toBe("ReadyMcHyperTrumps");
  expect(row?.jars).toBe(22);
  // superseded without yielded also wins over the legacy form
  const bare = parsePackDoctorLine(
    "pack-b",
    "pack_doctor loader=LoaderB mc=era-v3 mods=1 plugins=0 mixin_configs=1 active_families=3/12 superseded=2 verdict=ready elapsed_ms=1",
  );
  expect(bare?.activeSuperseded).toBe("3/12 (sup=2)");
  expect(bare?.yielded).toBe("-");
  expect(bare?.suppressedMixins).toBe(0);
});

function row(label: string, overrides: Partial<MatrixRow> = {}): MatrixRow {
  return {
    label,
    path: `/srv/example/${label}`,
    era: "era-v1",
    loader: "LoaderA",
    jars: 3,
    mixins: 1,
    verdict: "ready",
    active: "F1",
    yielded: "-",
    superseded: "-",
    suppressedMixins: 0,
    activeYielded: "F1/-",
    activeSuperseded: "F1/-",
    elapsedMs: 2,
    ...overrides,
  };
}

test("formatMatrix: header + sorted rows, stays <=2 KB even with 30 rows", () => {
  const out = formatMatrix([row("pack-b"), row("pack-a")]);
  const lines = out.split("\n");
  expect(lines[0]).toBe("label | era | loader | jars | mixins | verdict | active_superseded | elapsed_ms");
  expect(lines[1].startsWith("pack-a | era-v1 | LoaderA | 3 | 1 | ready | F1/- | 2")).toBe(true);
  expect(lines[2].startsWith("pack-b |")).toBe(true);
  const trumps = formatMatrix([row("pack-a", { active: "12/12", superseded: "6", activeSuperseded: "12/12 (sup=6)" })]);
  expect(trumps).toContain("12/12 (sup=6)");
  const many30 = Array.from({ length: 30 }, (_, i) => row(`pack-${String(i).padStart(2, "0")}`));
  expect(new TextEncoder().encode(formatMatrix(many30)).length).toBeLessThanOrEqual(2048);
  const many = Array.from({ length: 500 }, (_, i) => row(`pack-${String(i).padStart(4, "0")}`));
  expect(formatMatrix(many).length).toBeLessThanOrEqual(2048);
});

test("formatMatrix/buildReceipt: --sort-by-jars orders descending by jars then label", () => {
  const rows = [row("pack-small", { jars: 2 }), row("pack-big", { jars: 90 }), row("pack-mid", { jars: 40 })];
  const lines = formatMatrix(rows, true).split("\n");
  expect(lines[1].startsWith("pack-big |")).toBe(true);
  expect(lines[2].startsWith("pack-mid |")).toBe(true);
  expect(lines[3].startsWith("pack-small |")).toBe(true);
  expect(buildReceipt(rows, true).rows.map((r) => r.label)).toEqual(["pack-big", "pack-mid", "pack-small"]);
  expect(buildReceipt(rows).rows.map((r) => r.label)).toEqual(["pack-big", "pack-mid", "pack-small"]);
});

test("buildReceipt: deterministic JSON with superseded fields regardless of input order", () => {
  const a = buildReceipt([row("pack-b"), row("pack-a")]);
  const b = buildReceipt([row("pack-a"), row("pack-b")]);
  expect(JSON.stringify(a)).toBe(JSON.stringify(b));
  const parsed = JSON.parse(JSON.stringify(a)) as { rows: MatrixRow[] };
  expect(parsed.rows.map((r) => r.label)).toEqual(["pack-a", "pack-b"]);
  expect(parsed.rows[0].activeYielded).toBe("F1/-");
  expect(parsed.rows[0].superseded).toBe("-");
  expect(parsed.rows[0].suppressedMixins).toBe(0);
});

test("smartLabel: generic basenames take the parent name, others keep their own", () => {
  expect(smartLabel("/srv/example/pack-alpha/server")).toBe("pack-alpha");
  expect(smartLabel("/srv/example/pack-alpha/mods")).toBe("pack-alpha");
  expect(smartLabel("/srv/example/pack-alpha/plugins")).toBe("pack-alpha");
  expect(smartLabel("/srv/example/corpus-v1")).toBe("corpus-v1");
  expect(smartLabel("server")).toBe("server");
});

function tree(): string {
  return mkdtempSync(join(tmpdir(), "pack-matrix-"));
}

function jars(dir: string, n: number): void {
  mkdirSync(dir, { recursive: true });
  for (let i = 0; i < n; i++) writeFileSync(join(dir, `artifact-${i}.jar`), "x");
}

test("discoverDirs: finds mods/, plugins/ and jar dirs with smart labels, skips empty dirs, missing root throws", () => {
  const root = tree();
  const withMods = join(root, "with-mods", "server");
  const withPlugins = join(root, "with-plugins");
  const withJars = join(root, "with-jars");
  const empty = join(root, "empty");
  mkdirSync(join(withMods, "mods"), { recursive: true });
  writeFileSync(join(withMods, "mods", "artifact-0.jar"), "x");
  mkdirSync(withPlugins, { recursive: true });
  mkdirSync(join(withPlugins, "plugins"), { recursive: true });
  writeFileSync(join(withPlugins, "plugins", "artifact-0.jar"), "x");
  mkdirSync(empty, { recursive: true });
  jars(withJars, 1);
  const found = discoverDirs([root]);
  expect(found.map((t) => t.label)).toEqual(["with-jars", "with-mods", "with-plugins"]);
  expect(found.map((t) => t.path)).toEqual([withJars, withMods, withPlugins]);
  expect(found[1].jars).toBe(1);
  expect(() => discoverDirs([join(root, "missing-root")])).toThrow(ArgError);
});

test("discoverDirs: nested server/ pack is preferred over a parent with a loose root jar", () => {
  const root = tree();
  const packRoot = join(root, "pack-alpha");
  const server = join(packRoot, "server");
  jars(packRoot, 1);
  jars(join(server, "mods"), 3);
  const found = discoverDirs([root]);
  expect(found.map((t) => t.label)).toEqual(["pack-alpha"]);
  expect(found.map((t) => t.path)).toEqual([server]);
});

test("discoverDirs: --min-jars filters tiny dirs, --filter matches label/path case-insensitively", () => {
  const root = tree();
  jars(join(root, "tiny-cache"), 1);
  jars(join(root, "pack-beta", "mods"), 4);
  jars(join(root, "corpus-v1"), 60);
  expect(countShallowJars(join(root, "corpus-v1"))).toBe(60);
  expect(discoverDirs([root]).map((t) => t.label).sort()).toEqual(["corpus-v1", "pack-beta", "tiny-cache"]);
  expect(discoverDirs([root], { minJars: 50 }).map((t) => t.label)).toEqual(["corpus-v1"]);
  expect(discoverDirs([root], { minJars: 4 }).map((t) => t.label)).toEqual(["corpus-v1", "pack-beta"]);
  expect(discoverDirs([root], { filters: ["PACK-BETA"] }).map((t) => t.label)).toEqual(["pack-beta"]);
  expect(discoverDirs([root], { filters: ["corpus"] }).map((t) => t.label)).toEqual(["corpus-v1"]);
});

test("resolveTargets: --sort-by-jars puts the largest packs first, --filter narrows explicit dirs", () => {
  const root = tree();
  jars(join(root, "pack-small", "mods"), 2);
  jars(join(root, "pack-large", "server", "mods"), 9);
  const opts = parseArgs(["--scan-root", root, "--sort-by-jars"]);
  const targets = resolveTargets(opts);
  expect(targets.map((t) => t.label)).toEqual(["pack-large", "pack-small"]);
  expect(targets.map((t) => t.jars)).toEqual([9, 2]);
  const limited = resolveTargets(parseArgs(["--scan-root", root, "--sort-by-jars", "--limit", "1"]));
  expect(limited.map((t) => t.label)).toEqual(["pack-large"]);
  const explicit = resolveTargets(
    parseArgs(["--dir", `pack-x=${join(root, "pack-small")}`, "--dir", `pack-y=${join(root, "pack-large", "server")}`, "--filter", "Y"]),
  );
  expect(explicit.map((t) => t.label)).toEqual(["pack-y"]);
});

function runCli(args: string[]): { code: number; out: string } {
  const p = Bun.spawnSync(["bun", join(ROOT, "tools", "pack-matrix.ts"), ...args], {
    stdout: "pipe",
    stderr: "pipe",
  });
  return { code: p.exitCode, out: `${p.stdout.toString()}${p.stderr.toString()}` };
}

test("CLI: unknown flag, --min-jars 0, missing dir and no targets exit 2; --help exits 0", () => {
  expect(runCli(["--bogus"]).code).toBe(2);
  expect(runCli(["--min-jars", "0"]).code).toBe(2);
  expect(runCli(["--dir", "ghost=/definitely/not/here-pack-matrix"]).code).toBe(2);
  expect(runCli(["--scan-root", "/definitely/not/here-pack-matrix"]).code).toBe(2);
  expect(runCli([]).code).toBe(2);
  const help = runCli(["--help"]);
  expect(help.code).toBe(0);
  expect(help.out).toContain("Usage:");
  expect(help.out).toContain("--min-jars");
  expect(help.out).toContain("--sort-by-jars");
});
