import { describe, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { extractExportedSymbols, scanDerivedHygiene } from "../derived-hygiene.ts";

describe("derived-hygiene", () => {
  test("extractExportedSymbols extracts pub/priv symbols and skips test, comments, and main", () => {
    const syms = extractExportedSymbols(`
      // pub fn commented_out() {}
      priv fn pkg_helper() {}
      test "ignored" {}
      pub fn main() {}
      pub fn live_fn(x: i32) -> i32 { x }
      fn Foo.bar() {}
      pub struct Widget { x: i32 }
      const LIMIT: i32 = 5
    `);
    expect(syms.sort()).toEqual(["Foo", "LIMIT", "Widget", "bar", "live_fn", "pkg_helper"]);
  });

  test("flags a @derived file with zero production callers even if a test file calls it", () => {
    const dir = mkdtempSync(join(tmpdir(), "derived-hygiene-"));
    try {
      mkdirSync(join(dir, "blood-client/client"), { recursive: true });
      writeFileSync(
        join(dir, "blood-client/client/dead_stub.blood"),
        `/// @derived net/minecraft/client/Foo.bar\npub fn dead_stub_fn() -> i32 { 1 }\n`,
      );
      writeFileSync(
        join(dir, "blood-client/client/dead_stub_tests.blood"),
        `test "only test calls it" { let _ = dead_stub_fn() }\n`,
      );
      writeFileSync(
        join(dir, "blood-client/client/main.blood"),
        `pub fn main() {}\n`,
      );
      const report = scanDerivedHygiene(dir);
      expect(report.checked).toBe(1);
      expect(report.violations.map((v) => v.file)).toEqual(["blood-client/client/dead_stub.blood"]);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("passes when another production file calls a symbol from the @derived file", () => {
    const dir = mkdtempSync(join(tmpdir(), "derived-hygiene-"));
    try {
      mkdirSync(join(dir, "blood-client/client"), { recursive: true });
      writeFileSync(
        join(dir, "blood-client/client/live_mod.blood"),
        `/// @derived net/minecraft/client/Foo.bar\npub fn live_mod_fn() -> i32 { 1 }\n`,
      );
      writeFileSync(
        join(dir, "blood-client/client/main.blood"),
        `pub fn main() { let _ = live_mod_fn() }\n`,
      );
      const report = scanDerivedHygiene(dir);
      expect(report.checked).toBe(1);
      expect(report.violations).toEqual([]);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
