import { test, expect } from "bun:test";
import { detectFileConflicts, isTestRustPath, parseLandArgs, scanRustForStubs } from "../land.ts";

test("detectFileConflicts finds shared files between commit pairs", () => {
  const conflicts = detectFileConflicts([
    { sha: "aaa", files: ["crates/a/src/lib.rs", "crates/b/src/lib.rs"] },
    { sha: "bbb", files: ["crates/c/src/lib.rs"] },
    { sha: "ccc", files: ["crates/b/src/lib.rs", "crates/a/src/lib.rs", "crates/a/src/lib.rs"] },
  ]);
  expect(conflicts).toEqual([
    { a: "aaa", b: "ccc", files: ["crates/a/src/lib.rs", "crates/b/src/lib.rs"] },
  ]);
});

test("detectFileConflicts is empty for disjoint file sets and single commits", () => {
  expect(detectFileConflicts([])).toEqual([]);
  expect(
    detectFileConflicts([
      { sha: "aaa", files: ["x.rs"] },
      { sha: "bbb", files: ["y.rs"] },
      { sha: "ccc", files: [] },
    ]),
  ).toEqual([]);
});

test("detectFileConflicts reports every overlapping pair in input order", () => {
  const conflicts = detectFileConflicts([
    { sha: "a1", files: ["shared.rs"] },
    { sha: "b2", files: ["shared.rs"] },
    { sha: "c3", files: ["shared.rs", "other.rs"] },
  ]);
  expect(conflicts.map((c) => c.a + "->" + c.b)).toEqual(["a1->b2", "a1->c3", "b2->c3"]);
});

test("parseLandArgs parses ready and queue forms", () => {
  expect(parseLandArgs(["ready"])).toEqual({
    command: "ready",
    shas: [],
    dryRun: false,
    json: false,
    help: false,
  });
  const queue = parseLandArgs(["queue", "abc1234", "def5678", "--base", "main", "--dry-run", "--json"]);
  expect(queue.command).toBe("queue");
  expect(queue.shas).toEqual(["abc1234", "def5678"]);
  expect(queue.base).toBe("main");
  expect([queue.dryRun, queue.json]).toEqual([true, true]);
  expect(parseLandArgs(["queue", "abc1234", "--base=hyper-v1"]).base).toBe("hyper-v1");
});

test("parseLandArgs rejects unknown commands, flags, and malformed queue input", () => {
  expect(() => parseLandArgs([])).toThrow("missing command");
  expect(() => parseLandArgs(["land"])).toThrow("unknown command");
  expect(() => parseLandArgs(["ready", "--bogus"])).toThrow("unknown flag");
  expect(() => parseLandArgs(["ready", "--dry-run"])).toThrow("--dry-run is only valid for queue");
  expect(() => parseLandArgs(["queue"])).toThrow("at least one commit SHA");
  expect(() => parseLandArgs(["queue", "not-a-sha"])).toThrow("invalid commit SHA");
  expect(() => parseLandArgs(["queue", "abc1234", "--base"])).toThrow("--base needs");
  expect(() => parseLandArgs(["ready", "abc1234"])).toThrow("unexpected argument");
});

test("scanRustForStubs flags stub macros in production code with line numbers", () => {
  const text = "fn f() {\n    todo!()\n}\nfn g() { unimplemented!(); }\n";
  expect(scanRustForStubs("crates/x/src/lib.rs", text)).toEqual([
    "crates/x/src/lib.rs:2: todo!()",
    "crates/x/src/lib.rs:4: unimplemented!()",
  ]);
});

test("scanRustForStubs exempts test modules, test paths, and comments", () => {
  const text = [
    "// todo!() mentioned in a comment",
    "fn f() {}",
    "#[cfg(test)]",
    "mod tests {",
    "    fn t() { todo!() }",
    "}",
    "fn g() {}",
  ].join("\n");
  expect(scanRustForStubs("crates/x/src/lib.rs", text)).toEqual([]);
  expect(scanRustForStubs("crates/x/tests/it.rs", "fn t() { todo!() }")).toEqual([]);
  expect(scanRustForStubs("crates/x/src/lib.rs", "fn f() {}\n")).toEqual([]);
});

test("isTestRustPath recognizes tests/ segments and _test.rs files", () => {
  expect(isTestRustPath("crates/x/tests/it.rs")).toBe(true);
  expect(isTestRustPath("crates/x/src/foo_test.rs")).toBe(true);
  expect(isTestRustPath("crates/x/src/lib.rs")).toBe(false);
  expect(isTestRustPath("crates/x/src/main.rs")).toBe(false);
});
