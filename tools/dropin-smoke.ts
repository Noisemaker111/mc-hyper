#!/usr/bin/env bun
// Universal multi-pack drop-in smoke CLI:
//   bun tools/dropin-smoke.ts --pack <dir> [--pack <dir>...] [--world <dir>] [--loader vanilla|neoforge|fabric] [--clients <n>] [--aot-limit <n>] [--command <cmd>] [--binary <path>] [--cache-dir <dir>] [--json <path>] [--help]
// Exits 0 only if every pack passes doctor + live client probe + read-only check,
// 1 on smoke failure, and 2 on invalid CLI arguments.
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import {
  ArgError,
  USAGE,
  formatSmokeTable,
  parseDropInSmokeArgs,
  runDropInSmoke,
} from "./lib/dropin-smoke.ts";

if (import.meta.main) {
  let config;
  try {
    config = parseDropInSmokeArgs(process.argv.slice(2));
  } catch (e) {
    console.error(e instanceof ArgError ? e.message : String(e));
    console.error(USAGE);
    process.exit(2);
  }

  if (config.help) {
    console.log(USAGE);
    process.exit(0);
  }

  try {
    const result = await runDropInSmoke(config);
    console.log(formatSmokeTable(result.rows));
    for (const row of result.rows) {
      if (row.status !== "PASS" && row.error) {
        console.error(`${row.packLabel}: ${row.error}`);
      }
    }
    if (config.jsonPath) {
      const outPath = resolve(config.jsonPath);
      mkdirSync(dirname(outPath), { recursive: true });
      writeFileSync(outPath, `${JSON.stringify(result, null, 2)}\n`);
    }
    process.exit(result.ok ? 0 : 1);
  } catch (e) {
    if (e instanceof ArgError) {
      console.error(e.message);
      console.error(USAGE);
      process.exit(2);
    }
    console.error(`dropin-smoke: FAIL ${e instanceof Error ? e.message : String(e)}`);
    process.exit(1);
  }
}
