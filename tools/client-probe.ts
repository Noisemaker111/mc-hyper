#!/usr/bin/env bun
// Headless wire probe (protocols 767 = 1.21.1, 763 = 1.20.1 + FML3, 340 = 1.12.2 + FML): verify
// a live server over real TCP in status or play mode, optionally testing loader
// channel negotiation, movement, container open/close, and /dim switching.
//   bun tools/client-probe.ts --host 127.0.0.1 --port <p> [--mode status|play] [--protocol 767|763|340] [--fml] [--fml3] [--loader vanilla|neoforge|fabric] [--timeout-ms 5000] [--clients <n>] [--expect-registries <n>] [--expect-chunks <n>] [--cmd <command>] [--test-move] [--test-chest] [--test-dim <name>] [--help]
// Exits 0 on success, 1 on wire/connection failure, 2 on invalid flags.
import { ArgError, USAGE, formatVerdict, parseArgs, runProbe, type ParsedProbeOpts } from "./lib/client-probe.ts";

export * from "./lib/client-probe.ts";

if (import.meta.main) {
  let opts: ParsedProbeOpts;
  try {
    opts = parseArgs(process.argv.slice(2));
  } catch (e) {
    console.error(e instanceof ArgError ? e.message : String(e));
    console.error(USAGE);
    process.exit(2);
  }
  if (opts.help) {
    console.log(USAGE);
    process.exit(0);
  }
  try {
    const r = await runProbe(opts);
    console.log(formatVerdict(r));
    process.exit(0);
  } catch (e) {
    if (e instanceof ArgError) {
      console.error(e.message);
      console.error(USAGE);
      process.exit(2);
    }
    console.error(`client-probe: FAIL ${e instanceof Error ? e.message : String(e)}`);
    process.exit(1);
  }
}
