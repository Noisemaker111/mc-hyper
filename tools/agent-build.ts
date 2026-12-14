// Builds what a timed agent A/B runs: libmchyper.so with the pinned cargo profile (tools/manifest.toml [cargo]) and
// build/mc-hyper.jar with the library beside it, through the shared run lifecycle (preflight before anything builds,
// a run log, a status). It fails instead of shipping a jar without its library: agent/build.ts alone prints a note and
// builds a jar whose compression then runs stock, which would time the wrong thing.
//   bun tools/agent-build.ts            (job recipe agent-ab runs it first; bench copies the jar into each run dir)
import { copyFileSync, existsSync, statSync } from "node:fs";
import { basename, join } from "node:path";
import { main } from "./lib/run.ts";
import { ROOT } from "./lib/machine.ts";
import { cargoProfile } from "./lib/manifest.ts";

const profile = cargoProfile("mchyper");

await main("agent-build", { cargo: true, jdks: [8, 17, 21, 25], diskGb: 2 }, async (run) => {
  run.log(`cargo build --profile ${profile} -p mchyper`);
  // cargo's own artifact messages name the library: the target dir moves (CARGO_TARGET_DIR on compute machines put it
  // outside the checkout, and a guessed target/release path failed the first agent-ab job).
  const c = run.spawn("cargo", ["cargo", "build", "--profile", profile, "-q", "-p", "mchyper", "--message-format=json-render-diagnostics"], { cwd: ROOT, quiet: true, stdout: true });
  if ((await c.exited).code !== 0) throw new Error(`cargo build failed: ${c.describeExit()}`);
  const lib = c.lines.flatMap((l) => { try { const m = JSON.parse(l); return m.reason === "compiler-artifact" ? (m.filenames as string[]) : []; } catch { return []; } }).find((f) => basename(f) === "libmchyper.so");
  if (!lib || !existsSync(lib)) throw new Error(`cargo build named no libmchyper.so among its artifacts`);
  const b = run.spawn("agent-build", [process.execPath, join(ROOT, "agent", "build.ts"), "build"], { cwd: ROOT, quiet: true });
  if ((await b.exited).code !== 0) throw new Error(`agent/build.ts failed: ${b.describeExit()}`);
  const jar = join(ROOT, "build", "mc-hyper.jar"), so = join(ROOT, "build", "libmchyper.so");
  copyFileSync(lib, so); // the agent loads libmchyper.so from beside its jar
  if (!existsSync(jar)) throw new Error(`agent build finished without ${jar}`);
  run.log(`built ${jar} (${statSync(jar).size} bytes) with ${so}`);
});
