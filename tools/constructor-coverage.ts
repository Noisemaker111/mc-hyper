#!/usr/bin/env bun
// Read-only: classify jars with zero attempted @Mod constructors in a saved
// constructor run, from the exact jar bytecode pinned by its inputs.tsv.
//   bun tools/constructor-coverage.ts RUN [--inputs-sha256 HEX] [--expected-zero N]
//     [--control JAR]... [--require-no-unknown] [--json]
// Writes nothing. Exit 2 = precondition failed (digest/count/control shape),
// 3 = negative control exhibited evidence labels or unknowns were required away.
import { parseArgs } from "node:util";
import { classifyRun, formatCoverage } from "./lib/constructor-coverage";

const { values, positionals } = parseArgs({
  args: process.argv.slice(2),
  allowPositionals: true,
  options: {
    "inputs-sha256": { type: "string" },
    "expected-zero": { type: "string" },
    control: { type: "string", multiple: true },
    "require-no-unknown": { type: "boolean" },
    json: { type: "boolean" },
  },
});

function fail(code: number, message: string): never {
  console.error(`constructor-coverage: ${message}`);
  process.exit(code);
}

if (positionals.length !== 1) fail(2, "usage: bun tools/constructor-coverage.ts RUN [--inputs-sha256 HEX] [--expected-zero N] [--control JAR]... [--require-no-unknown] [--json]");

const runDir = positionals[0];
const controls = (values.control ?? []).map((v) => {
  const n = Number(v);
  if (!Number.isInteger(n) || n < 1) fail(2, `bad --control value ${v}`);
  return n;
});
const expectedZero = values["expected-zero"] === undefined ? undefined : Number(values["expected-zero"]);
if (expectedZero !== undefined && (!Number.isInteger(expectedZero) || expectedZero < 0))
  fail(2, `bad --expected-zero value ${values["expected-zero"]}`);

let report;
try {
  report = await classifyRun(runDir, {
    inputsSha256: values["inputs-sha256"],
    controls,
    expectedZeroAttempts: expectedZero,
  });
} catch (err) {
  fail(2, err instanceof Error ? err.message : String(err));
}

for (const c of report.controls) {
  if (!c.attempted) fail(2, `control jar ${c.jar} has no returned/failed attempt`);
}
console.log(values.json ? JSON.stringify(report, null, 2) : formatCoverage(report));

if (report.controls.some((c) => c.labels.length))
  fail(3, "negative control exhibited dist/unsupported/unknown evidence labels");
if (values["require-no-unknown"] && report.labels["unknown"] > 0)
  fail(3, `${report.labels["unknown"]} zero-attempt jar(s) remain unknown`);
