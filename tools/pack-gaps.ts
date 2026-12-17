#!/usr/bin/env bun
// Whole-pack Pareto gap census toolshed wrapper: scans an entire modpack's
// mods/ directory in parallel via pure-Rust mchyper-server --gap-census and
// prints a compact ranked Pareto queue of platform bytecode-lift targets,
// thin host-boundary APIs, unsupported opcodes, and handshake/config gaps.
import { existsSync, statSync } from "node:fs";
import { join } from "node:path";
import { ROOT } from "./lib/machine.ts";

const binExt = process.platform === "win32" ? ".exe" : "";
const releaseBin = join(ROOT, "target", "release", `mchyper-server${binExt}`);
const debugBin = join(ROOT, "target", "debug", `mchyper-server${binExt}`);

const args = process.argv.slice(2);
if (args.length === 0 || args.includes("--help") || args.includes("-h")) {
  console.log(
    "usage: bun tools/pack-gaps.ts <pack-or-mods-dir> [--libs <libs-dir>] [--top <n>] [--json <out.json>]",
  );
  process.exit(0);
}

let bin = "";
const hasRel = existsSync(releaseBin);
const hasDbg = existsSync(debugBin);
if (hasRel && hasDbg) {
  bin = statSync(releaseBin).mtimeMs >= statSync(debugBin).mtimeMs ? releaseBin : debugBin;
} else if (hasRel) {
  bin = releaseBin;
} else if (hasDbg) {
  bin = debugBin;
}
if (!bin) {
  const build = Bun.spawnSync(["cargo", "build", "-p", "mchyper-server", "--quiet"], {
    cwd: ROOT,
    stdout: "inherit",
    stderr: "inherit",
  });
  if (build.exitCode !== 0) process.exit(build.exitCode ?? 1);
  bin = debugBin;
}

const proc = Bun.spawnSync([bin, "--gap-census", ...args], {
  cwd: ROOT,
  stdout: "inherit",
  stderr: "inherit",
});
process.exit(proc.exitCode ?? 1);
