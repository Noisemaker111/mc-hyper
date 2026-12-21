#!/usr/bin/env bun
// Command: `bun run check` — the fast tool tests and the Rust runtime edit check in
// parallel, each streamed with its name and timed. It runs on the door's runner
// after every landing (door.json `after`); the door itself checks what a change
// reaches. Pack runs and desktop sessions are release or manual gates.
import { runSteps, type Step } from "./lib/check-steps.ts";

const STEPS: Step[] = [
  // Bun tool unit tests that need no game, pack or network.
  { name: "tools", cmd: ["bun", "run", "test:fast"] },
  // Binding lint plus the JVM runtime and server library tests (cargo test --lib).
  { name: "rust", cmd: ["bun", "tools/edit-check.ts"] },
];

const { code } = await runSteps(STEPS);
process.exit(code);
