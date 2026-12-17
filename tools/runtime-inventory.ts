#!/usr/bin/env bun
// tools/runtime-inventory.ts — Convert-Once upfront whole-classpath inventory runner.
// Scans Minecraft server/extra JARs + NeoForge libraries + JDK jmods + modpack mods
// in one pass and reports exact ACC_NATIVE leaves, data/** JSON assets, reflection/Unsafe
// footprint, and redundant pure-Java shims in mod_shims.rs.

import { existsSync, mkdirSync, statSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

const ROOT = resolve(import.meta.dir, "..");
const BIN_EXT = process.platform === "win32" ? ".exe" : "";

function pickNewestBinary(): string {
  const releaseBin = join(ROOT, "target", "release", `mchyper-server${BIN_EXT}`);
  const debugBin = join(ROOT, "target", "debug", `mchyper-server${BIN_EXT}`);
  const hasRelease = existsSync(releaseBin);
  const hasDebug = existsSync(debugBin);
  if (hasRelease && hasDebug) {
    return statSync(releaseBin).mtimeMs >= statSync(debugBin).mtimeMs ? releaseBin : debugBin;
  }
  if (hasRelease) return releaseBin;
  if (hasDebug) return debugBin;
  const built = Bun.spawnSync(["cargo", "build", "-p", "mchyper-server", "--quiet"], {
    cwd: ROOT,
    stdout: "inherit",
    stderr: "inherit",
  });
  if (built.exitCode !== 0) process.exit(built.exitCode ?? 1);
  return debugBin;
}

function autoDiscoverDefaults(): string[] {
  const args: string[] = [];
  const home = homedir();
  const candidatesMc = [
    join(home, ".mmt", "packs", "minecraft", "1.21.1", "server-mojang.jar"),
    join(
      home,
      ".mmt",
      "packs",
      "loaders",
      "neoforge-client-1.21.1-21.1.267",
      "libraries",
      "net",
      "minecraft",
      "client",
      "1.21.1-20240808.144430",
      "client-1.21.1-20240808.144430-extra.jar",
    ),
  ];
  for (const p of candidatesMc) {
    if (existsSync(p)) args.push("--mc-jar", p);
  }
  const libs = join(home, ".mmt", "packs", "loaders", "neoforge-client-1.21.1-21.1.267", "libraries");
  if (existsSync(libs)) args.push("--libs", libs);

  const jmodCandidates = [
    process.env.JAVA_HOME ? join(process.env.JAVA_HOME, "jmods") : "",
    "C:\\Program Files\\Microsoft\\jdk-21.0.13.21-hotspot\\jmods",
    "/usr/lib/jvm/java-21-openjdk-amd64/jmods",
  ].filter(Boolean);
  for (const j of jmodCandidates) {
    if (existsSync(j)) {
      args.push("--jmods", j);
      break;
    }
  }
  const atm10 = join(home, ".mmt", "packs", "atm10-8.7", "server");
  if (existsSync(atm10)) args.push("--pack", atm10);
  return args;
}

const bin = pickNewestBinary();
const userArgs = process.argv.slice(2);
const cliArgs = userArgs.length > 0 ? userArgs : autoDiscoverDefaults();
const res = Bun.spawnSync([bin, "--runtime-inventory", ...cliArgs], {
  cwd: ROOT,
  stdout: "pipe",
  stderr: "pipe",
});

const out = new TextDecoder().decode(res.stdout);
const err = new TextDecoder().decode(res.stderr);
if (res.exitCode !== 0) {
  console.error(err || out);
  process.exit(res.exitCode ?? 1);
}

mkdirSync(join(ROOT, ".runs"), { recursive: true });
const receiptPath = join(ROOT, ".runs", "runtime-inventory-latest.txt");
writeFileSync(receiptPath, out, "utf8");
process.stdout.write(out);
console.log(`Receipt: ${receiptPath}`);
