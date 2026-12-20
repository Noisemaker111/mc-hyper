#!/usr/bin/env bun
// Command: `bun run check` — the one gate for a commit: tool tests and the Rust
// runtime edit check in parallel, each streamed with its name and timed.
// Target 30 s–2 min on Jon's PC. Smoke recipes (`bun tools/job.ts smoke-*`),
// pack runs and desktop sessions are release or manual gates, never per commit.
// The repo is private, so GitHub runs this only when dispatched by hand
// (.github/workflows/tools.yml); there is no push-triggered hosted CI.
import { runSteps, type Step } from "./lib/check-steps.ts";

const STEPS: Step[] = [
  // Bun tool unit tests that need no game, pack or network.
  { name: "tools", cmd: ["bun", "run", "test:fast"] },
  // Binding lint plus the JVM runtime and server library tests (cargo test --lib).
  { name: "rust", cmd: ["bun", "tools/edit-check.ts"] },
];

const { code } = await runSteps(STEPS);
process.exit(code);
