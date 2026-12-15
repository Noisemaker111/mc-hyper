import { test, expect } from "bun:test";
import {
  DEFAULT_CRATES,
  buildCheckPlan,
  buildCloudArgv,
  encodeCloudScript,
  parseCheckArgs,
  shellQuote,
} from "../native-check.ts";

test("default plan tests every crates/* crate in one cargo test step", () => {
  const plan = buildCheckPlan({});
  expect(plan.crates).toEqual([...DEFAULT_CRATES]);
  expect(plan.steps).toHaveLength(1);
  const argv = plan.steps[0].argv;
  expect(argv.slice(0, 2)).toEqual(["cargo", "test"]);
  for (const crate of DEFAULT_CRATES) expect(argv).toContain(crate);
  expect(argv).not.toContain("--release");
  expect(plan.cloud).toBe(false);
});

test("--clippy adds a warnings-as-errors clippy step after the test step", () => {
  const plan = buildCheckPlan({ clippy: true });
  expect(plan.steps.map((s) => s.name)).toEqual(["cargo test", "cargo clippy"]);
  const clippy = plan.steps[1].argv;
  expect(clippy.slice(0, 2)).toEqual(["cargo", "clippy"]);
  expect(clippy).toContain("--all-targets");
  expect(clippy.slice(clippy.indexOf("--"))).toEqual(["--", "-D", "warnings"]);
});

test("--release and --ts shape the plan", () => {
  const plan = buildCheckPlan({ release: true, ts: true, crates: ["mchyper-core", "mchyper-proto"] });
  expect(plan.release).toBe(true);
  expect(plan.crates).toEqual(["mchyper-core", "mchyper-proto"]);
  expect(plan.steps[0].argv).toContain("--release");
  expect(plan.steps[0].argv).not.toContain("mchyper-world");
  expect(plan.steps[1]).toEqual({ name: "test:fast", argv: ["bun", "run", "test:fast"] });
});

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

test("buildCloudArgv dispatches ONE compute job carrying the encoded script", () => {
  const plan = buildCheckPlan({ clippy: true });
  const argv = buildCloudArgv(plan);
  expect(argv.slice(0, 5)).toEqual(["compute", "--need", "cpu:8g", "--", "bash"]);
  expect(argv[5]).toBe("-c");
  const decoded = Buffer.from(argv[6].split(" ")[1], "base64").toString("utf8");
  expect(decoded).toContain("cargo test");
  expect(decoded).toContain("cargo clippy");
  expect(argv[6]).toContain("| base64 -d | bash");
});
