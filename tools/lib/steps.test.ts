// tools/job.ts's preflight phase against real step processes (tools/lib/steps.ts). Replays the first Colab run
// (2026-12-14): pass 1 found cargo missing, rustup was installed, pass 2 failed for another reason that a third pass
// (run only to print the causes) no longer hit, so the job exited 2 printing no cause at all.
import { test, expect, beforeAll } from "bun:test";
import { mkdirSync, writeFileSync, rmSync, existsSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { ROOT } from "./machine.ts";
import { preflightJob, preflightSteps, preflightReport } from "./steps.ts";

const T = join(ROOT, ".runs", "test-steps");
const RUN = JSON.stringify(join(import.meta.dir, "run.ts"));
beforeAll(() => { rmSync(T, { recursive: true, force: true }); mkdirSync(T, { recursive: true }); });

const step = (name: string, body: string) => { const p = join(T, `${name}.ts`); writeFileSync(p, body); return p; };

test("the report comes from the pass that decided, even when a later pass would have passed (the Colab run)", () => {
  const state = join(T, "state");
  // pass 1: `cargo-xyz` missing; pass 2 (after the "install"): a flaky check fails; any later pass: fine
  const p = step("flaky", `import { main } from ${RUN};
import { existsSync, writeFileSync, readFileSync } from "node:fs";
const n = existsSync(${JSON.stringify(state)}) ? Number(readFileSync(${JSON.stringify(state)}, "utf8")) : 0;
writeFileSync(${JSON.stringify(state)}, String(n + 1));
await main("flaky", n === 0 ? { bins: ["cargo-xyz"] } : { check: () => n === 1 ? ["https://example.invalid/ is unreachable (flaky)"] : [] }, async () => {});`);
  let installed: string[] = [];
  const r = preflightJob([[p]], (bins) => { installed = bins; return []; }, process.env, T);
  expect(installed).toEqual(["cargo-xyz"]);
  expect(r.ok).toBe(false);
  expect(r.report).toContain("example.invalid/ is unreachable (flaky)");
  expect(r.report).toContain("preflight failed (exit 2)");
});

test("a step that crashes before its verdict is named with its exit and what it printed", () => {
  const p = step("crash", `console.error("TypeError: boom at import"); process.exit(3);`);
  const pre = preflightSteps([[p]], process.env, T);
  expect(pre[0].verdict).toBeNull();
  const rep = preflightReport(pre);
  expect(rep).toContain("ended before its preflight verdict (exit 3)");
  expect(rep).toContain("TypeError: boom at import");
});

test("a step killed by a signal is named, with no output", () => {
  const p = step("killed", `process.kill(process.pid, "SIGKILL");`);
  const rep = preflightReport(preflightSteps([[p]], process.env, T));
  expect(rep).toContain("killed by SIGKILL");
  expect(rep).toContain("(it printed nothing)");
});

test("steps that can run report nothing, and leave no run folder behind", () => {
  const p = step("fine", `import { main } from ${RUN};\nawait main("fine", {}, async () => { throw new Error("body must not run in preflight"); });`);
  // This step's own folders, by its name: other test files run at the same time and keep theirs beside them.
  const logs = join(ROOT, ".runs", "logs"), kept = () => (existsSync(logs) ? readdirSync(logs).filter((f) => f.startsWith("fine-")).sort() : []);
  const before = kept();
  const r = preflightJob([[p]], () => { throw new Error("nothing to install"); }, process.env, T);
  expect(r.ok).toBe(true);
  expect(r.report).toBe("");
  expect(kept()).toEqual(before);
});
