#!/usr/bin/env bun
// Command: `bun run check` — the fast tool tests, streamed with their name and timed.
import { runSteps, type Step } from "./lib/check-steps.ts";

const STEPS: Step[] = [
  // Bun tool unit tests that need no game, pack or network.
  { name: "tools", cmd: ["bun", "run", "test:fast"] },
  // Anti-gaming guard: every @derived Blood file must have at least one production caller.
  { name: "derived-hygiene", cmd: ["bun", "tools/derived-hygiene.ts"] },
];

const names = process.argv.slice(2);
const unknown = names.filter((name) => !STEPS.some((step) => step.name === name));
if (unknown.length) throw new Error(`unknown check step: ${unknown.join(", ")} (steps: ${STEPS.map((step) => step.name).join(", ")})`);

const { code } = await runSteps(STEPS.filter((step) => !names.length || names.includes(step.name)));
process.exit(code);
