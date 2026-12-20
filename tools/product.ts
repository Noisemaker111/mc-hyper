/** MC Hyper local workspace checks. Run without arguments for discovery. */
import { which } from "./lib/machine.ts";
import { resolve } from "node:path";
import { existsSync } from "node:fs";

const server = resolve(import.meta.dir, "..");
const client = resolve(server, "../mc-client-hyper");
const mmt = resolve(process.env.MMT_ROOT ?? resolve(server, "../modding-accelerator"));
const mode = process.argv[2] ?? "overview";
if (!["overview", "check", "proof", "api"].includes(mode) || process.argv.length > 3) {
  console.error("Usage: bun tools/product.ts [overview|check|proof|api]");
  process.exit(2);
}

const missing = [server,client,mmt].filter(dir => !existsSync(resolve(dir,".git")));
if (missing.length) {
  console.error("Workspace overview needs all three checkouts on the same machine. Missing",missing.join(", "));
  process.exit(2);
}
let failed = false;
for (const [dir, branch] of [[server,"hyper-v1"],[client,"main"],[mmt,"main"]]) {
  const git = Bun.spawnSync(["git","status","-sb","--untracked-files=normal"], {cwd:dir});
  const status = git.stdout.toString().trim();
  console.log(dir, status);
  if (!git.success || status.split(/[.\s]/)[1] !== branch) {
    console.error("Expected trunk", branch, git.stderr.toString());
    failed = true;
  }
}
for (const [label, dir] of [["Server", server], ["Client", client]]) {
  const graph = Bun.spawnSync(["cargo","metadata","--format-version","1","--no-deps"], {cwd:dir});
  if (!graph.success) {
    console.error(graph.stderr.toString());
    failed = true;
    continue;
  }
  const consumers = JSON.parse(graph.stdout.toString()).packages.filter(
    (p: {dependencies: {name:string}[]}) => p.dependencies.some(d => d.name === "mmt-layer")
  ).map((p: {name:string}) => p.name);
  console.log(label, "direct mmt-layer dependencies:", consumers.join(", ") || "NONE (integration gap)");
}
console.log("mmt-oracle.ts check = Java, server and Horizon replay with negative controls");
console.log("api-demand.ts JARS = ranked compiled dependencies | compiled-proof.ts [RUN SIDE] = Java/Rust replay");
console.log("pack-reuse.ts MODS_A MODS_B SHARED_NAMESPACE = static overlap excluding identical jars");
console.log("pack-wave.ts --run --local BASE_A INDEX_A BASE_B INDEX_B = repeat full startup checks with per-caller loss controls");
console.log("pack-stops.ts RUN_A RUN_B [--exact] [--json] = distinct affected archives, exact failures and overlapping symptoms | docs/compatibility-workflow.md");
console.log("pack-blockers.ts DEMAND [--compare RUN [--focus TEXT | --initializer TEXT | [--enums] [--match TEXT]... [--plan]]] = rank isolated NeoForge constructor failures");
console.log("api = stock method inventory and differential tests | check = component tests | proof = client gaps");
if (failed) process.exit(1);

function run(cwd:string, ...cmd:string[]) {
  console.log(">", cmd.join(" "));
  const result = Bun.spawnSync(cmd, {cwd, stdout:"inherit", stderr:"inherit", env:{...process.env, MMT_ROOT:mmt, MC_HYPER_ROOT:server, HORIZON_ROOT:client}});
  if (!result.success) {
    console.error("Failed:", cmd.join(" "), result.exitCode);
    failed = true;
  }
}
if (mode === "check") {
  run(server, "bun", "run", "test:fast");
  run(mmt, "bun", "bench/oracle/run.ts", "check");
  run(server, "cargo", "test", "--locked", "-p", "mchyper-ir", "--test", "call_census_proof");
  run(server, ...(which("compute") ? ["compute", "cargo"] : ["cargo"]),
    "test", "-p", "mchyper-server", "--no-fail-fast", "--lib", "--test", "live_survival_loop_e2e", "--test", "pack_gap_census_proof");
  run(mmt, "cargo", "test", "--manifest-path", "crates/mmt-layer/Cargo.toml");
  run(client, "bun", "test", "tools/hyper");
  run(client, "bun", "tools/hyper/sift.ts", "test");
}
if (mode === "proof") run(client, "bun", "tools/hyper/prove-client.ts");
if (mode === "api") run(server, "bun", "tools/api-parity.ts");
if (failed) process.exit(1);
