import { test, expect } from "bun:test";
import { buildCheckPlan, encodeCloudScript, parseCheckArgs, shellQuote } from "../native-check.ts";

test("unknown crates are rejected by both the parser and the plan builder", () => {
  expect(() => buildCheckPlan({ crates: ["mchyper"] })).toThrow("unknown crate");
  expect(() => parseCheckArgs(["--crates", "nope"])).toThrow("unknown crate");
});

test("parseCheckArgs handles --crates forms and rejects unknown flags", () => {
  expect(parseCheckArgs(["--crates", "mchyper-core,mchyper-ir"]).crates).toEqual(["mchyper-core", "mchyper-ir"]);
  expect(parseCheckArgs(["--crates=mchyper-core"]).crates).toEqual(["mchyper-core"]);
  expect(() => parseCheckArgs(["--bogus"])).toThrow("unknown flag");
  expect(() => parseCheckArgs(["--crates"])).toThrow("--crates needs");
  const opts = parseCheckArgs(["--clippy", "--cloud", "--ts", "--json", "--release"]);
  expect([opts.clippy, opts.cloud, opts.ts, opts.json, opts.release]).toEqual([true, true, true, true, true]);
});

test("encodeCloudScript round-trips to a strict POSIX script with quoted args", () => {
  const b64 = encodeCloudScript([
    ["cargo", "test", "-p", "mchyper-core"],
    ["echo", "hello world", "it's"],
  ]);
  const script = Buffer.from(b64, "base64").toString("utf8");
  expect(script).toContain("#!/usr/bin/env bash\nset -euo pipefail\n");
  expect(script).toContain("cargo test -p mchyper-core\n");
  expect(script).toContain("echo 'hello world' 'it'\\''s'\n");
});

test("shellQuote leaves safe words bare and quotes the rest", () => {
  expect(shellQuote("cargo")).toBe("cargo");
  expect(shellQuote("-D")).toBe("-D");
  expect(shellQuote("a b")).toBe("'a b'");
  expect(shellQuote("")).toBe("''");
});

