// cargo-sift pure parser: dedup, caps, formatting, and warning counts without invoking cargo.
import { expect, test } from "bun:test";
import { join } from "node:path";
import { ROOT } from "./machine.ts";
import { siftCargoJson } from "../cargo-sift.ts";

function msg(level: string, code: string | null, file: string | null, line: number | null, message: string): string {
  return JSON.stringify({
    reason: "compiler-message",
    message: {
      level,
      code: code ? { code, explanation: null } : null,
      message,
      spans:
        file === null
          ? []
          : [{ file_name: file, line_start: line, is_primary: true, text: [{ text: "x", highlight_start: 1, highlight_end: 2 }] }],
      children: [],
    },
  });
}

const decode = (b: Uint8Array | undefined) => new TextDecoder().decode(b);

test("deduplicates identical (code, file:line, message) errors and formats one compact line each", () => {
  const err = msg("error", "E0382", "crates/foo/src/lib.rs", 42, "use of moved value");
  const jsonl = [err, err, msg("error", "E0308", "crates/foo/src/lib.rs", 7, "mismatched types")].join("\n");
  const r = siftCargoJson(jsonl);
  expect(r.ok).toBe(false);
  expect(r.errorCount).toBe(2);
  expect(r.omittedErrors).toBe(0);
  expect(r.errors).toEqual([
    "E0382 crates/foo/src/lib.rs:42 — use of moved value",
    "E0308 crates/foo/src/lib.rs:7 — mismatched types",
  ]);
});

test("emits at most maxErrors and reports the total omitted count (default cap 8)", () => {
  const lines = Array.from({ length: 10 }, (_, i) => msg("error", "E0001", "src/lib.rs", i + 1, `error number ${i + 1}`));
  const capped = siftCargoJson(lines.join("\n"), 3);
  expect(capped.errors.length).toBe(3);
  expect(capped.errorCount).toBe(10);
  expect(capped.omittedErrors).toBe(7);
  const dflt = siftCargoJson(lines.join("\n"));
  expect(dflt.errors.length).toBe(8);
  expect(dflt.omittedErrors).toBe(2);
});

test("counts deduplicated warnings separately and stays ok with warnings only", () => {
  const warn = msg("warning", null, "src/main.rs", 3, "unused variable");
  const r = siftCargoJson([warn, warn, msg("warning", null, "src/main.rs", 9, "dead code")].join("\n"));
  expect(r.ok).toBe(true);
  expect(r.errorCount).toBe(0);
  expect(r.warningCount).toBe(2);
  expect(r.warnings).toEqual(["src/main.rs:3 — unused variable", "src/main.rs:9 — dead code"]);
});

test("ignores non-compiler records, non-JSON lines, and note/help levels", () => {
  const artifact = JSON.stringify({ reason: "compiler-artifact", package_id: "foo 0.1.0" });
  const note = msg("note", null, "src/lib.rs", 1, "some note");
  const r = siftCargoJson(["not json at all", artifact, note, ""].join("\n"));
  expect(r).toEqual({ ok: true, errorCount: 0, warningCount: 0, omittedErrors: 0, errors: [], warnings: [] });
});

test("formats errors without a code or span as the bare collapsed message", () => {
  const r = siftCargoJson(msg("error", null, null, null, "something\n  broke   badly"));
  expect(r.errors).toEqual(["something broke badly"]);
});

test("CLI rejects unknown flags and bad subcommands with exit 2 and usage", () => {
  const tool = join(ROOT, "tools", "cargo-sift.ts");
  const badFlag = Bun.spawnSync([process.execPath, tool, "check", "--bogus"], { stdout: "pipe", stderr: "pipe" });
  expect(badFlag.exitCode).toBe(2);
  expect(decode(badFlag.stderr)).toContain("Usage:");
  const badSub = Bun.spawnSync([process.execPath, tool, "frobnicate"], { stdout: "pipe", stderr: "pipe" });
  expect(badSub.exitCode).toBe(2);
  expect(decode(badSub.stderr)).toContain("Usage:");
});
