#!/usr/bin/env bun
// Universal multi-pack drop-in smoke CLI:
//   bun tools/dropin-smoke.ts --pack <dir> [--pack <dir>...] [--world <dir>] [--protocol <767|763|340>] [--fml] [--fml3] [--loader vanilla|neoforge|fabric] [--clients <n>] [--aot-limit <n>] [--test-dim <name>] [--live-tick] [--command <cmd>] [--binary <path>] [--cache-dir <dir>] [--json <path>] [--help]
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
    console.log(
      [
        USAGE,
        "",
        "Options:",
        "  --pack <dir>            Pack directory to inspect & smoke (repeatable)",
        "  --world <dir>           External world directory (single --pack only)",
        "  --protocol <767|763|340> Wire protocol version (default: 767)",
        "  --fml                   Enable legacy FML handshake marker (protocol 340)",
        "  --fml3                  Enable Forge FML3 handshake marker (protocol 763)",
        "  --loader <name>         Loader channel profile: vanilla|neoforge|fabric (default: neoforge)",
        "  --clients <n>           Concurrent probe clients (default: 2)",
        "  --aot-limit <n>         Max classes to AOT compile (default: 2)",
        "  --test-dim <name>       Test portal respawn into dimension (protocol 767 only, e.g. nether)",
        "  --live-tick             Enable live 20-TPS background server ticker",
        "  --command <cmd>         Play-phase command to verify (default: /tps)",
        "  --binary <path>         Path to mchyper-server binary",
        "  --cache-dir <dir>       External cache/AOT directory outside pack",
        "  --json <path>           Write JSON receipt to file",
        "  --help, -h              Show this help",
      ].join("\n"),
    );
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
