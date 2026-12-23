import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { HEADLINE_END, HEADLINE_START, type Coverage, onlyGenerated, renderHeadline, replaceHeadline, throughputRow, touchesRustServer } from "../land-slice.ts";

const cov: Coverage = {
  results: [{ pack: "p", jars: 468, external: 284710, original: 176201, oracleVerified: 0, shimmedRefs: 94521, shims: 2130,
    shimsWithOriginalBytecode: 1696, shimsNativeBoundary: 400, shimsUnmapped: 34, staticShims: 5433, staticShimsWithOriginalBytecode: 5433 }],
  inventedOpen: 15, inventedTotal: 16,
};

test("a change that touched only the generated records is a records commit", () => {
  expect(onlyGenerated(["scoreboard.md", "docs/throughput.tsv"])).toBe(true);
  expect(onlyGenerated(["scoreboard.md", "crates/mchyper-jvmrt/src/mod_shims.rs"])).toBe(false);
  expect(onlyGenerated([])).toBe(false);
});

test("touchesRustServer skips pure-Blood and docs landings while matching Rust server and gate inputs", () => {
  expect(touchesRustServer(["blood-server/mc-world/chunk.blood", "blood-mod-aot/lower.blood"])).toBe(false);
  expect(touchesRustServer(["blood-jvm/interp.blood", "blood-anvil/arena.blood", "AGENTS.md", "README.md"])).toBe(false);
  expect(touchesRustServer(["docs/PLAN_SCALABLE_SUBSTRATE.md", "scoreboard.md", "workspace.blood"])).toBe(false);
  expect(touchesRustServer(["tools/land-slice.ts", "tools/lib/land-slice.test.ts"])).toBe(false);
  expect(touchesRustServer([])).toBe(false);

  expect(touchesRustServer(["crates/mchyper-server/src/main.rs"])).toBe(true);
  expect(touchesRustServer(["blood-server/README.md", "crates/mchyper-jvmrt/src/mod_shims.rs"])).toBe(true);
  expect(touchesRustServer(["crates\\mchyper-world\\src\\lib.rs"])).toBe(true);
  expect(touchesRustServer(["Cargo.toml"])).toBe(true);
  expect(touchesRustServer(["Cargo.lock"])).toBe(true);
  expect(touchesRustServer(["tools/reference-coverage.ts"])).toBe(true);
  expect(touchesRustServer(["tools/construct-gate.sh"])).toBe(true);
  expect(touchesRustServer(["docs/invented-semantics.tsv"])).toBe(true);
});

test("land-slice invokes door --sync so the scratch worktree is not removed while door runs", () => {
  const src = readFileSync(join(import.meta.dir, "../land-slice.ts"), "utf8");
  expect(src).toContain('sh(["door", "--sync"], { cwd: wt, allowFail: true })');
  expect(src).not.toContain('sh(["door"], { cwd: wt');
});

test("the headline is rendered from coverage numbers and replaces only the marked block", () => {
  const headline = renderHeadline(cov, ["exec-step-budget", "aot-int-div-zero"]);
  expect(headline).toContain("176,201/284,710 (61.9%)");
  expect(headline).toContain("Hand-written shims remaining: 2,130.");
  expect(headline).toContain("**Invented runtime semantics open: 15/16**");
  expect(headline).toContain("`exec-step-budget`, `aot-int-div-zero`");
  const doc = `before\n${HEADLINE_START}\nold\n${HEADLINE_END}\nafter\n`;
  expect(replaceHeadline(doc, headline)).toBe(`before\n${headline}\nafter\n`);
  expect(() => replaceHeadline("no markers", headline)).toThrow();
});

test("the real scoreboard carries exactly one generated headline block", () => {
  const text = readFileSync(join(import.meta.dir, "../../scoreboard.md"), "utf8");
  expect(text.split(HEADLINE_START).length).toBe(2);
  expect(text.split(HEADLINE_END).length).toBe(2);
});

test("a throughput row has one cell per header column", () => {
  const header = readFileSync(join(import.meta.dir, "../../docs/throughput.tsv"), "utf8").split("\n")[0].split("\t");
  const row = throughputRow("2026-12-20T19:00", "abc1234", 4, cov, 12, "a  note\twith tab").split("\t");
  expect(row.length).toBe(header.length);
  expect(row[header.indexOf("rebase_s")]).toBe("12");
  expect(row[header.indexOf("percent")]).toBe("61.9");
});
