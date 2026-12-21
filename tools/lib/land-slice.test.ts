import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { HEADLINE_END, HEADLINE_START, type Coverage, onlyGenerated, pushRaced, renderHeadline, replaceHeadline, throughputRow } from "../land-slice.ts";

const cov: Coverage = {
  results: [{ pack: "p", jars: 468, external: 284710, original: 176201, oracleVerified: 0, shimmedRefs: 94521, shims: 2130,
    shimsWithOriginalBytecode: 1696, shimsNativeBoundary: 400, shimsUnmapped: 34, staticShims: 5433, staticShimsWithOriginalBytecode: 5433 }],
  inventedOpen: 15, inventedTotal: 16,
};

test("only conflicts in generated records are resolved by regeneration", () => {
  expect(onlyGenerated(["scoreboard.md", "docs/throughput.tsv"])).toBe(true);
  expect(onlyGenerated(["scoreboard.md", "crates/mchyper-jvmrt/src/mod_shims.rs"])).toBe(false);
  expect(onlyGenerated([])).toBe(false);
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

test("only a moved remote counts as a push race; hook failures surface", () => {
  expect(pushRaced(" ! [rejected]        HEAD -> hyper-v1 (fetch first)\nerror: failed to push some refs")).toBe(true);
  expect(pushRaced(" ! [rejected]        HEAD -> hyper-v1 (non-fast-forward)")).toBe(true);
  expect(pushRaced("error: failed to push some refs to 'origin'\n4thwall pre-push: blocked")).toBe(false);
});
