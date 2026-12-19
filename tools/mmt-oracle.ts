import { resolve } from "node:path";

export const mmtRoot = resolve(process.env.MMT_ROOT ?? resolve(import.meta.dir, "../../modding-accelerator"));

/** Keep local command names and relative inputs while MMT owns the comparison. */
export function oracle(command?: string) {
  const server = resolve(import.meta.dir, "..");
  const runner = resolve(mmtRoot, "bench/oracle/run.ts");
  if (!Bun.file(runner).size) throw Error("Set MMT_ROOT to a Minecraft Modding Tools checkout with bench/oracle");
  const result = Bun.spawnSync([process.execPath, runner, ...(command ? [command] : []), ...Bun.argv.slice(2)], {
    env: { ...process.env, MC_HYPER_ROOT: server, HORIZON_ROOT: process.env.HORIZON_ROOT ?? resolve(server, "../mc-client-hyper") },
    stdin: "inherit", stdout: "inherit", stderr: "inherit",
  });
  process.exit(result.exitCode ?? 1);
}

if (import.meta.main) oracle();
