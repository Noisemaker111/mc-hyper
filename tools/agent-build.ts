// Builds what a timed agent A/B runs, build/mc-hyper.jar with the Blood library inside it (agent/build.ts), through the
// shared run lifecycle (preflight before anything builds, a run log, a status).
//   bun tools/agent-build.ts            (job recipe agent-ab runs it first; bench copies the jar into each run dir)
import { existsSync, statSync } from "node:fs";
import { join } from "node:path";
import { main } from "./lib/run.ts";
import { ROOT } from "./lib/machine.ts";

await main("agent-build", { bins: ["blood"], jdks: [8, 17, 21, 25], diskGb: 2 }, async (run) => {
  const b = run.spawn("agent-build", [process.execPath, join(ROOT, "agent", "build.ts"), "build"], { cwd: ROOT, quiet: true });
  if ((await b.exited).code !== 0) throw new Error(`agent/build.ts failed: ${b.describeExit()}`);
  const jar = join(ROOT, "build", "mc-hyper.jar");
  if (!existsSync(jar)) throw new Error(`agent build finished without ${jar}`);
  run.log(`built ${jar} (${statSync(jar).size} bytes)`);
});
