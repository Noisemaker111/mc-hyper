// Builds what a timed agent A/B runs: libmchyper.so with the pinned cargo profile (tools/manifest.toml [cargo]) and
// build/mc-hyper.jar with the library beside it, through the shared run lifecycle (preflight before anything builds,
// a run log, a status). It fails instead of shipping a jar without its library: agent/build.ts alone prints a note and
// builds a jar whose compression then runs stock, which would time the wrong thing.
//   bun tools/agent-build.ts            (job recipe agent-ab runs it first; bench copies the jar into each run dir)
import { existsSync, statSync } from "node:fs";
import { join } from "node:path";
import { main } from "./lib/run.ts";
import { ROOT } from "./lib/machine.ts";
import { cargoProfile } from "./lib/manifest.ts";

const profile = cargoProfile("mchyper");

await main("agent-build", { cargo: true, jdks: [8, 17, 21, 25], diskGb: 2 }, async (run) => {
  run.log(`cargo build --profile ${profile} -p mchyper`);
  const c = run.spawn("cargo", ["cargo", "build", "--profile", profile, "-q", "-p", "mchyper"], { cwd: ROOT, quiet: true });
  if ((await c.exited).code !== 0) throw new Error(`cargo build failed: ${c.describeExit()}`);
  const dir = profile === "dev" ? "debug" : profile;
  const lib = join(ROOT, "target", dir, "libmchyper.so");
  if (!existsSync(lib)) throw new Error(`cargo built but ${lib} is missing`);
  if (dir !== "release") throw new Error(`agent/build.ts copies target/release/libmchyper.so; the pinned profile ${profile} builds target/${dir}`);
  const b = run.spawn("agent-build", [process.execPath, join(ROOT, "agent", "build.ts"), "build"], { cwd: ROOT, quiet: true });
  if ((await b.exited).code !== 0) throw new Error(`agent/build.ts failed: ${b.describeExit()}`);
  const jar = join(ROOT, "build", "mc-hyper.jar"), so = join(ROOT, "build", "libmchyper.so");
  for (const f of [jar, so]) if (!existsSync(f)) throw new Error(`agent build finished without ${f}`);
  run.log(`built ${jar} (${statSync(jar).size} bytes) with ${so}`);
});
