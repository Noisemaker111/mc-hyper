// crate-shovel pure functions plus --check-scopes CLI: workspace DAG parsing and brief scope disjointness.
import { expect, test } from "bun:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ROOT } from "./machine.ts";
import { checkScopeOverlaps, formatWorkspaceDag, parseOwnedFiles, parseWorkspaceDag } from "../crate-shovel.ts";

const decode = (b: Uint8Array | undefined) => new TextDecoder().decode(b);

const metadata = {
  workspace_root: "/ws",
  workspace_members: ["path+file:///ws/crates/alpha#0.1.0", "path+file:///ws/crates/beta#0.1.0"],
  packages: [
    {
      name: "alpha",
      id: "path+file:///ws/crates/alpha#0.1.0",
      manifest_path: "/ws/crates/alpha/Cargo.toml",
      dependencies: [{ name: "beta" }, { name: "serde" }],
    },
    { name: "beta", id: "path+file:///ws/crates/beta#0.1.0", manifest_path: "/ws/crates/beta/Cargo.toml", dependencies: [] },
    { name: "serde", id: "registry+https://example.invalid/serde@1.0.0", manifest_path: "/ws/vendor/serde/Cargo.toml", dependencies: [] },
  ],
};

test("parseWorkspaceDag keeps workspace crates and only workspace-internal deps, from object or JSON text", () => {
  const expected = [
    { name: "alpha", path: "crates/alpha", deps: ["beta"] },
    { name: "beta", path: "crates/beta", deps: [] },
  ];
  expect(parseWorkspaceDag(metadata)).toEqual(expected);
  expect(parseWorkspaceDag(JSON.stringify(metadata))).toEqual(expected);
});

test("formatWorkspaceDag prints one compact line per crate", () => {
  const lines = formatWorkspaceDag(parseWorkspaceDag(metadata)).split("\n");
  expect(lines).toEqual(["alpha  crates/alpha  deps=[beta]", "beta  crates/beta  deps=[]"]);
});

test("exactly disjoint briefs have no overlaps", () => {
  const overlaps = checkScopeOverlaps([
    { name: "a.md", owned: ["tools/cargo-sift.ts", "crates/foo/**"] },
    { name: "b.md", owned: ["tools/crate-shovel.ts", "crates/bar/**"] },
  ]);
  expect(overlaps).toEqual([]);
});

test("exact, directory, and glob overlaps are each reported naming both briefs", () => {
  expect(
    checkScopeOverlaps([
      { name: "a.md", owned: ["tools/x.ts"] },
      { name: "b.md", owned: ["tools/x.ts"] },
    ]),
  ).toEqual([{ a: "a.md", b: "b.md", aPath: "tools/x.ts", bPath: "tools/x.ts" }]);

  expect(
    checkScopeOverlaps([
      { name: "a.md", owned: ["tools/lib/"] },
      { name: "b.md", owned: ["tools/lib/foo.ts"] },
    ]).length,
  ).toBe(1);

  expect(
    checkScopeOverlaps([
      { name: "a.md", owned: ["tools/**"] },
      { name: "b.md", owned: ["tools/lib/foo.ts"] },
    ]).length,
  ).toBe(1);

  expect(
    checkScopeOverlaps([
      { name: "a.md", owned: ["**/*.rs"] },
      { name: "b.md", owned: ["crates/foo/src/main.rs"] },
    ]).length,
  ).toBe(1);
});

test("disjoint globs and extensions do not overlap", () => {
  expect(
    checkScopeOverlaps([
      { name: "a.md", owned: ["**/*.rs"] },
      { name: "b.md", owned: ["**/*.ts"] },
    ]),
  ).toEqual([]);
  expect(
    checkScopeOverlaps([
      { name: "a.md", owned: ["tools/lib"] },
      { name: "b.md", owned: ["tools/lib2/foo.ts"] },
    ]),
  ).toEqual([]);
});

test("parseOwnedFiles reads only the Owned Files bullets, backticked or plain", () => {
  const text = [
    "# Brief",
    "",
    "## Owned Files (ONLY create/edit these)",
    "- `tools/cargo-sift.ts`",
    "- tools/crate-shovel.ts — the shovel",
    "",
    "## Prove",
    "- `tools/not-owned.ts`",
  ].join("\n");
  expect(parseOwnedFiles(text)).toEqual(["tools/cargo-sift.ts", "tools/crate-shovel.ts"]);
});

test("parseOwnedFiles accepts ## Own, inline Own: and inline Owned files: forms", () => {
  expect(parseOwnedFiles("# Brief\n\n## Own\n- `tools/a.ts`\n- crates/foo/**\n")).toEqual([
    "tools/a.ts",
    "crates/foo/**",
  ]);
  expect(parseOwnedFiles("# Brief\nOwn: `tools/a.ts`, `tools/lib/b.ts`\n")).toEqual([
    "tools/a.ts",
    "tools/lib/b.ts",
  ]);
  expect(parseOwnedFiles("Owned files: tools/a.ts - the thing, crates/bar/src/lib.rs\n")).toEqual([
    "tools/a.ts",
    "crates/bar/src/lib.rs",
  ]);
  expect(parseOwnedFiles("- **Own:** `native/mchyper/src/lib.rs`\n")).toEqual(["native/mchyper/src/lib.rs"]);
});

test("CLI --check-scopes fails closed with exit 1 naming a brief with 0 owned paths", () => {
  const dir = mkdtempSync(join(tmpdir(), "crate-shovel-empty-"));
  try {
    const empty = join(dir, "empty-brief.md");
    const good = join(dir, "good-brief.md");
    const tool = join(ROOT, "tools", "crate-shovel.ts");
    writeFileSync(empty, "# Empty brief\n\n## Prove\n- `bun test`\n");
    writeFileSync(good, "# Good\n\n## Own\n- `tools/a.ts`\n");
    const run = Bun.spawnSync([process.execPath, tool, "--check-scopes", good, empty], { stdout: "pipe", stderr: "pipe" });
    expect(run.exitCode).toBe(1);
    expect(decode(run.stdout)).toContain("empty-brief.md");
    expect(decode(run.stdout)).toContain("0 owned paths");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("CLI --check-scopes exits 0 when disjoint and 1 naming the pair when not", () => {
  const dir = mkdtempSync(join(tmpdir(), "crate-shovel-"));
  try {
    const a = join(dir, "brief-a.md");
    const b = join(dir, "brief-b.md");
    const tool = join(ROOT, "tools", "crate-shovel.ts");
    writeFileSync(a, "# A\n\n## Owned Files\n- `tools/**`\n");
    writeFileSync(b, "# B\n\n## Owned Files\n- `native/**`\n");
    const okRun = Bun.spawnSync([process.execPath, tool, "--check-scopes", a, b], { stdout: "pipe", stderr: "pipe" });
    expect(okRun.exitCode).toBe(0);

    writeFileSync(b, "# B\n\n## Owned Files\n- `tools/lib/foo.ts`\n");
    const badRun = Bun.spawnSync([process.execPath, tool, "--check-scopes", a, b], { stdout: "pipe", stderr: "pipe" });
    expect(badRun.exitCode).toBe(1);
    expect(decode(badRun.stdout)).toContain("brief-a.md");
    expect(decode(badRun.stdout)).toContain("brief-b.md");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
