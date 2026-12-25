#!/usr/bin/env bun
import { resolve } from "node:path";
import { analyzeRecording, FAMILIES, formatMapReport, loadTruthRecording } from "./lib/dropin-map.ts";

const DEFAULT_RECORDING = resolve(import.meta.dir, "../fixtures/dropin-map/atm10-truth.json.gz");

function usage(): string {
  return [
    "usage: bun tools/dropin-map.ts [options]",
    "  --family <id>        Measure one named family in detail",
    "  --list-families      Print all named family IDs and exit",
    "  --json               Emit machine-readable JSON analysis",
    "  --recording <path>   Override truth recording path (default: fixtures/dropin-map/atm10-truth.json.gz)",
    "  --check-coverage     Exit non-zero if classified active coverage < 95%",
    "  --help               Show this help",
  ].join("\n");
}

function main() {
  const argv = process.argv.slice(2);
  let family: string | undefined;
  let recordingPath = DEFAULT_RECORDING;
  let jsonOut = false;
  let listFamilies = false;
  let checkCoverage = false;

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--help" || arg === "-h") {
      console.log(usage());
      process.exit(0);
    } else if (arg === "--list-families") {
      listFamilies = true;
    } else if (arg === "--json") {
      jsonOut = true;
    } else if (arg === "--check-coverage") {
      checkCoverage = true;
    } else if (arg === "--family") {
      family = argv[++i];
      if (!family) throw new Error("--family requires a family id");
    } else if (arg.startsWith("--family=")) {
      family = arg.slice("--family=".length);
    } else if (arg === "--recording") {
      recordingPath = argv[++i];
      if (!recordingPath) throw new Error("--recording requires a path");
    } else if (arg.startsWith("--recording=")) {
      recordingPath = arg.slice("--recording=".length);
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }

  if (listFamilies) {
    for (const f of FAMILIES) {
      if (f.id === "unclassified") continue;
      console.log(`${f.id.padEnd(20)} [${f.side.padEnd(6)}] ${f.title} — ${f.description}`);
    }
    process.exit(0);
  }

  const t0 = performance.now();
  const rec = loadTruthRecording(recordingPath);
  const analysis = analyzeRecording(rec);
  const elapsedMs = performance.now() - t0;

  if (jsonOut) {
    const payload = family
      ? {
          elapsedMs: Math.round(elapsedMs * 10) / 10,
          meta: analysis.meta,
          family: analysis.families.find((f) => f.id === family) ?? null,
        }
      : { elapsedMs: Math.round(elapsedMs * 10) / 10, ...analysis };
    console.log(JSON.stringify(payload, null, 2));
  } else {
    console.log(formatMapReport(analysis, family));
    console.log(`\nOffline replay completed in ${elapsedMs.toFixed(1)} ms`);
  }

  if (checkCoverage && analysis.classifiedActivePct < 95) {
    console.error(`FAIL: classified active coverage ${analysis.classifiedActivePct.toFixed(2)}% < 95.00%`);
    process.exit(1);
  }
}

main();
