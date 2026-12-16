// Unit & live synthetic E2E tests for tools/lib/dropin-smoke.ts:
// CLI arg parsing, read-only dir snapshotting/diffing, doctor output parsing,
// compact <=2 KB summary formatting, and live mchyper-server drop-in smoke.
import { expect, test } from "bun:test";
import { existsSync, mkdirSync, mkdtempSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ROOT } from "./machine.ts";
import {
  ArgError,
  diffDirSnapshots,
  formatSmokeTable,
  parseDoctorOutput,
  parseDropInSmokeArgs,
  resolveServerBinary,
  runDropInSmoke,
  snapshotDirTree,
  type SmokeRow,
} from "./dropin-smoke.ts";

test("parseDropInSmokeArgs: repeatable --pack, options, and validation errors", () => {
  const cfg = parseDropInSmokeArgs([
    "--pack", "/tmp/pack-a",
    "--pack", "/tmp/pack-b",
    "--loader", "fabric",
    "--clients", "4",
    "--aot-limit", "0",
    "--command", "/profiler",
    "--binary", "/tmp/server-bin",
    "--cache-dir", "/tmp/cache",
    "--json", "/tmp/out.json",
  ]);
  expect(cfg.packs).toEqual(["/tmp/pack-a", "/tmp/pack-b"]);
  expect(cfg.loader).toBe("fabric");
  expect(cfg.clients).toBe(4);
  expect(cfg.aotLimit).toBe(0);
  expect(cfg.command).toBe("/profiler");
  expect(cfg.binary).toBe("/tmp/server-bin");
  expect(cfg.cacheDir).toBe("/tmp/cache");
  expect(cfg.jsonPath).toBe("/tmp/out.json");
  expect(cfg.help).toBe(false);

  const single = parseDropInSmokeArgs(["--pack", "/tmp/one", "--world", "/tmp/w"]);
  expect(single.world).toBe("/tmp/w");
  expect(single.loader).toBe("neoforge");
  expect(single.clients).toBe(2);
  expect(single.aotLimit).toBe(2);
  expect(single.command).toBe("/tps");

  expect(parseDropInSmokeArgs(["--help"]).help).toBe(true);

  const badArgvs: string[][] = [
    [],
    ["--bogus"],
    ["positional"],
    ["--pack", "/tmp/a", "--pack", "/tmp/b", "--world", "/tmp/w"],
    ["--pack", "/tmp/a", "--loader", "unknown"],
    ["--pack", "/tmp/a", "--clients", "0"],
    ["--pack", "/tmp/a", "--clients", "abc"],
    ["--pack", "/tmp/a", "--aot-limit", "-1"],
    ["--pack", "/tmp/a", "--command", "   "],
    ["--pack"],
  ];
  for (const argv of badArgvs) {
    expect(() => parseDropInSmokeArgs(argv)).toThrow(ArgError);
  }
});

test("snapshotDirTree + diffDirSnapshots: catches added, modified, and removed files", () => {
  const dir = mkdtempSync(join(tmpdir(), "dropin-smoke-snap-"));
  try {
    mkdirSync(join(dir, "mods"), { recursive: true });
    writeFileSync(join(dir, "server.properties"), "max-players=10\n");
    writeFileSync(join(dir, "mods", "alpha.jar"), "jar-bytes");

    const before = snapshotDirTree(dir);
    expect(before.size).toBe(2);
    expect(before.has("server.properties")).toBe(true);
    expect(before.has("mods/alpha.jar")).toBe(true);

    // Clean re-snapshot
    const cleanAfter = snapshotDirTree(dir);
    expect(diffDirSnapshots(before, cleanAfter)).toEqual({
      added: [],
      removed: [],
      modified: [],
      clean: true,
    });

    // Added file
    writeFileSync(join(dir, "extra.txt"), "planted");
    const afterAdd = snapshotDirTree(dir);
    expect(diffDirSnapshots(before, afterAdd)).toEqual({
      added: ["extra.txt"],
      removed: [],
      modified: [],
      clean: false,
    });
    unlinkSync(join(dir, "extra.txt"));

    // Modified file (different size)
    writeFileSync(join(dir, "server.properties"), "max-players=999\n");
    const afterMod = snapshotDirTree(dir);
    expect(diffDirSnapshots(before, afterMod)).toEqual({
      added: [],
      removed: [],
      modified: ["server.properties"],
      clean: false,
    });

    // Removed file
    unlinkSync(join(dir, "mods", "alpha.jar"));
    const afterDel = snapshotDirTree(dir);
    const delDiff = diffDirSnapshots(before, afterDel);
    expect(delDiff.removed).toEqual(["mods/alpha.jar"]);
    expect(delDiff.clean).toBe(false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("parseDoctorOutput: parses realistic doctor output and handles absent fields", () => {
  const sample = [
    "drop-in pack: /srv/packs/pack-a",
    'properties: port=25565 motd="Test Pack" max_players=20 view_distance=10 compression=256 level="world" online_mode=false',
    "coexistence: verdict=ReadyMcHyperTrumps active_families=12/12 superseded=4 suppressed_mixins=11 yielded=1 mixin_overlaps=2 plugin_bridges=1 coremods=0",
    "world: /srv/packs/pack-a/world exists=true dims=[world]",
    'mods: jars=42 java=0 plugins=3 mixins=9 loader="neoforge"',
    "readiness: ready (read-only inspection; no files modified)",
  ].join("\n");

  expect(parseDoctorOutput(sample)).toEqual({
    mods: 42,
    plugins: 3,
    activeFamilies: "12/12",
    superseded: 4,
    yielded: 1,
    suppressedMixins: 11,
    verdict: "ReadyMcHyperTrumps",
  });

  expect(parseDoctorOutput("mods=7 active_families=10/12")).toEqual({
    mods: 7,
    plugins: null,
    activeFamilies: "10/12",
    superseded: null,
    yielded: null,
    suppressedMixins: null,
    verdict: null,
  });

  expect(parseDoctorOutput("")).toEqual({
    mods: null,
    plugins: null,
    activeFamilies: null,
    superseded: null,
    yielded: null,
    suppressedMixins: null,
    verdict: null,
  });
});

test("formatSmokeTable: aligned PASS/FAIL rows stay <= 2 KB", () => {
  const mkRow = (label: string, status: "PASS" | "FAIL"): SmokeRow => ({
    pack: `/tmp/${label}`,
    packLabel: label,
    loader: "neoforge",
    doctor: {
      mods: 10,
      plugins: 1,
      activeFamilies: "12/12",
      superseded: 0,
      yielded: 0,
      suppressedMixins: 0,
      verdict: "ready",
    },
    doctorOk: true,
    probeOk: status === "PASS",
    probeMs: 42,
    moveOk: status === "PASS",
    chestOk: status === "PASS",
    cmdOk: status === "PASS",
    readOnlyClean: status === "PASS",
    diff: { added: [], removed: [], modified: [], clean: status === "PASS" },
    status,
  });

  const table = formatSmokeTable([mkRow("pack-alpha", "PASS"), mkRow("pack-beta", "FAIL")]);
  expect(table).toContain("pack");
  expect(table).toContain("read_only");
  expect(table).toContain("PASS");
  expect(table).toContain("FAIL");
  expect(table).toContain("CLEAN");
  expect(Buffer.byteLength(table, "utf8")).toBeLessThanOrEqual(2048);

  const many = Array.from({ length: 60 }, (_, i) => mkRow(`pack-${i}`, "PASS"));
  expect(Buffer.byteLength(formatSmokeTable(many), "utf8")).toBeLessThanOrEqual(2048);
});

let prebuiltServer: string | undefined;
try {
  prebuiltServer = resolveServerBinary();
} catch {
  prebuiltServer = undefined;
}

test("runs end-to-end dropin-smoke against a synthetic server pack", async () => {
  if (!prebuiltServer) {
    // Binary not built in this checkout; skip live binary check when absent.
    return;
  }
  const packDir = mkdtempSync(join(tmpdir(), "dropin-smoke-pack-"));
  const cacheDir = mkdtempSync(join(tmpdir(), "dropin-smoke-cache-"));
  try {
    mkdirSync(join(packDir, "mods"), { recursive: true });
    writeFileSync(
      join(packDir, "server.properties"),
      "motd=Synthetic Smoke Pack\nmax-players=8\nnetwork-compression-threshold=256\nlevel-name=world\nonline-mode=false\n",
    );

    const result = await runDropInSmoke({
      packs: [packDir],
      loader: "neoforge",
      clients: 2,
      aotLimit: 0,
      command: "/tps",
      binary: prebuiltServer,
      cacheDir,
      help: false,
      timeoutMs: 10_000,
    });

    expect(result.ok).toBe(true);
    expect(result.rows.length).toBe(1);
    const row = result.rows[0];
    expect(row.doctorOk).toBe(true);
    expect(row.probeOk).toBe(true);
    expect(row.readOnlyClean).toBe(true);
    expect(row.status).toBe("PASS");

    // Also verify the CLI entrypoint end-to-end with --json receipt output.
    const jsonOut = join(cacheDir, "receipt.json");
    const cli = Bun.spawnSync(
      [
        process.execPath,
        join(ROOT, "tools", "dropin-smoke.ts"),
        "--pack",
        packDir,
        "--binary",
        prebuiltServer,
        "--cache-dir",
        cacheDir,
        "--json",
        jsonOut,
      ],
      { cwd: ROOT, stdout: "pipe", stderr: "pipe" },
    );
    expect(cli.exitCode).toBe(0);
    const out = cli.stdout.toString();
    expect(out).toContain("pack");
    expect(out).toContain("PASS");
    expect(Buffer.byteLength(out, "utf8")).toBeLessThanOrEqual(2048);
    expect(existsSync(jsonOut)).toBe(true);
  } finally {
    rmSync(packDir, { recursive: true, force: true });
    rmSync(cacheDir, { recursive: true, force: true });
  }
});

test("CLI --help exits 0 and unknown flags exit 2", () => {
  const help = Bun.spawnSync([process.execPath, join(ROOT, "tools", "dropin-smoke.ts"), "--help"], {
    cwd: ROOT,
    stdout: "pipe",
    stderr: "pipe",
  });
  expect(help.exitCode).toBe(0);
  expect(help.stdout.toString()).toContain("Usage:");

  const bad = Bun.spawnSync([process.execPath, join(ROOT, "tools", "dropin-smoke.ts"), "--bogus"], {
    cwd: ROOT,
    stdout: "pipe",
    stderr: "pipe",
  });
  expect(bad.exitCode).toBe(2);
});
