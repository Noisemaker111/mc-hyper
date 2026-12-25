#!/usr/bin/env bun
// Command: `bun run check` — the fast tool tests and the Rust runtime edit check in
// parallel, each streamed with its name and timed. The door checks what a change
// reaches; after a landing its runner runs `bun run check tools`, and `bun run check
// rust` only when Rust changed (door.json `after`). Pack runs and desktop sessions
// are release or manual gates.
import { runSteps, type Step } from "./lib/check-steps.ts";

const STEPS: Step[] = [
  // Bun tool unit tests that need no game, pack or network.
  { name: "tools", cmd: ["bun", "run", "test:fast"] },
  // Binding lint plus the JVM runtime and server library tests (cargo test --lib).
  { name: "rust", cmd: ["bun", "tools/edit-check.ts"] },
];

const names = process.argv.slice(2);
const unknown = names.filter((name) => !STEPS.some((step) => step.name === name));
if (unknown.length) throw new Error(`unknown check step: ${unknown.join(", ")} (steps: ${STEPS.map((step) => step.name).join(", ")})`);

const { code } = await runSteps(STEPS.filter((step) => !names.length || names.includes(step.name)));
process.exit(code);
