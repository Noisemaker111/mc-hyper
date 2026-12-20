#!/usr/bin/env bun
// Command: `bun tools/reference-coverage.ts [--pack SERVER_DIR]... [--jmods DIR] [--exe PATH] [--json OUT] [--check | --update-baseline]`
// Scoreboard headline for reference.json: how much of the external Java/MC
// call surface a pack's mods use runs from original bytecode, versus our
// hand-written shims. Wraps the existing `--gap-census` and
// `--runtime-inventory` scans; no new classification lives here.
//
// Per pack (server-side refs; a ref is one distinct method per jar):
//   Y = external refs into the JDK, Minecraft, loader and libraries
//       (pack-sibling and client-only refs excluded)
//   X = refs routed to original bytecode (owner found in pack libraries
//       or JDK jmods and not intercepted by a shim) + shimmed refs
//       verified against the Java oracle (not mapped yet: counted 0)
// Also prints the hand-written shim count, how many of those duplicate
// pure Java that exists as real bytecode, and the open invented-semantics
// rows in docs/invented-semantics.tsv.
// --check exits 1 when, against tools/reference-baseline.json, the shim
// count or open invented semantics rose or original-bytecode refs fell.
// --update-baseline records the current numbers after a verified change.
import { existsSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";

const root = resolve(import.meta.dir, "..");
const { values } = parseArgs({
  args: Bun.argv.slice(2),
  options: {
    pack: { type: "string", multiple: true },
    jmods: { type: "string" },
    exe: { type: "string" },
    json: { type: "string" },
    check: { type: "boolean" },
    "update-baseline": { type: "boolean" },
  },
});
const packs = values.pack ?? [join(root, ".runs/atm10-frameless-census/stock-atm10-server")];
// The reference is the pinned JDK 21 class library, never whatever JAVA_HOME points at.
const javaHome = process.env.MCHYPER_JDK ?? "C:/Program Files/Microsoft/jdk-21.0.13.21-hotspot";
const jmods = values.jmods ?? join(javaHome, "jmods");
const exe = values.exe ?? ["target/iterate/mchyper-server.exe", "target/release/mchyper-server.exe", "target/iterate/mchyper-server", "target/release/mchyper-server"]
  .map((p) => join(root, p)).find(existsSync);
if (!exe) throw Error("build mchyper-server first (cargo build -p mchyper-server --profile iterate) or pass --exe");
if (!existsSync(jmods)) throw Error(`JDK jmods not found at ${jmods}; set MCHYPER_JDK to a JDK 21 or pass --jmods`);

const run = (args: string[]) => {
  const proc = Bun.spawnSync([exe, ...args], { cwd: root, stdout: "pipe", stderr: "pipe" });
  if (proc.exitCode !== 0) throw Error(`${args[0]} failed: ${proc.stderr.toString()}`);
  return proc.stdout.toString();
};
const minecraftJar = (pack: string) => {
  const dir = join(pack, "libraries/net/minecraft/server");
  if (!existsSync(dir)) return undefined;
  for (const version of readdirSync(dir)) {
    const jar = readdirSync(join(dir, version)).find((f) => f.endsWith("-srg.jar"));
    if (jar) return join(dir, version, jar);
  }
};

type PackResult = {
  pack: string; jars: number; external: number; original: number; oracleVerified: number;
  shimmedRefs: number; unclassified: number; shims: number; shimsWithOriginalBytecode: number;
  shimsNativeBoundary: number; shimsUnmapped: number; staticShims: number; staticShimsWithOriginalBytecode: number;
};
const results: PackResult[] = [];
const scratch = mkdtempSync(join(tmpdir(), "reference-coverage-"));
for (const pack of packs) {
  const gapJson = join(scratch, `gap-${results.length}.json`);
  run(["--gap-census", join(pack, "mods"), "--libs", join(pack, "libraries"), "--libs", jmods, "--json", gapJson]);
  const gap = JSON.parse(readFileSync(gapJson, "utf8"));
  const mc = minecraftJar(pack);
  const inventory = run(["--runtime-inventory", ...(mc ? ["--mc-jar", mc] : []), "--libs", join(pack, "libraries"), "--jmods", jmods, "--pack", pack]);
  const audit = /Redundancy Audit \(total=(\d+)\):\s*true_native_or_kernel=(\d+)\s+redundant_pure_java_in_mc_libs=(\d+)\s+redundant_pure_java_in_jmods=(\d+)\s+unmapped=(\d+)/.exec(inventory);
  if (!audit) throw Error("runtime inventory printed no shim redundancy audit");
  const [, total, native, inLibs, inJmods, unmapped] = audit.map(Number);
  const statics = /Static field shims \(total=(\d+)\):\s*owner_in_mc_libs=(\d+)\s+owner_in_jmods=(\d+)/.exec(inventory);
  if (!statics) throw Error("runtime inventory printed no static field shim audit (rebuild mchyper-server)");
  const [, staticTotal, staticInLibs, staticInJmods] = statics.map(Number);
  const original = gap.refs_platform_liftable_in_libs + gap.refs_jdk_stdlib_in_jmods;
  const external = gap.refs_shimmed + gap.refs_platform_liftable + gap.refs_jdk_stdlib + gap.refs_thin_host_boundary;
  results.push({
    pack, jars: gap.jars_scanned, external, original, oracleVerified: 0,
    shimmedRefs: gap.refs_shimmed, unclassified: external - original - gap.refs_shimmed,
    shims: total, shimsWithOriginalBytecode: inLibs + inJmods, shimsNativeBoundary: native, shimsUnmapped: unmapped,
    staticShims: staticTotal, staticShimsWithOriginalBytecode: staticInLibs + staticInJmods,
  });
}

const ledgerPath = join(root, "docs/invented-semantics.tsv");
const ledger = existsSync(ledgerPath)
  ? readFileSync(ledgerPath, "utf8").split(/\r?\n/).slice(1).filter(Boolean).map((line) => line.split("\t"))
  : [];
const openInvented = ledger.filter((row) => row[1] === "open");

const pct = (n: number, d: number) => (d ? ((100 * n) / d).toFixed(1) : "0.0");
for (const r of results) {
  const x = r.original + r.oracleVerified;
  console.log(`${r.pack} (${r.jars} jars)`);
  console.log(`  external Java/MC call surface run from original bytecode or verified against the Java oracle: ${x}/${r.external} (${pct(x, r.external)}%)`);
  console.log(`    routed to original bytecode ${r.original}, oracle-verified shims ${r.oracleVerified} (shim-to-oracle mapping not built yet)`);
  console.log(`    hand-written shim refs ${r.shimmedRefs} (${pct(r.shimmedRefs, r.external)}%), host-boundary or unindexed ${r.unclassified}`);
  console.log(`  hand-written shims remaining: ${r.shims} (${r.shimsWithOriginalBytecode} duplicate pure Java with original bytecode, ${r.shimsNativeBoundary} at the native boundary, ${r.shimsUnmapped} unmapped)`);
  console.log(`  hand-written static field values remaining: ${r.staticShims} (${r.staticShimsWithOriginalBytecode} stand in for a class whose original initializer ships)`);
}
console.log(`invented runtime semantics open: ${openInvented.length}/${ledger.length} (docs/invented-semantics.tsv)`);
if (values.json) writeFileSync(values.json, JSON.stringify({ results, inventedOpen: openInvented.length, inventedTotal: ledger.length }, null, 2));

// Ratchet over the first pack (the scoreboard's headline pack).
const baselinePath = join(root, "tools/reference-baseline.json");
const now = { pack: results[0].pack.replace(/\\/g, "/").replace(`${root.replace(/\\/g, "/")}/`, ""), original: results[0].original + results[0].oracleVerified, external: results[0].external, shims: results[0].shims, staticShims: results[0].staticShims, inventedOpen: openInvented.length };
if (values["update-baseline"]) {
  writeFileSync(baselinePath, `${JSON.stringify(now, null, 2)}\n`);
  console.log(`baseline updated: ${baselinePath}`);
} else if (values.check) {
  const base = JSON.parse(readFileSync(baselinePath, "utf8"));
  const problems: string[] = [];
  if (now.shims > base.shims) problems.push(`hand-written shims rose ${base.shims} -> ${now.shims}`);
  if (now.staticShims > (base.staticShims ?? Infinity)) problems.push(`hand-written static field values rose ${base.staticShims} -> ${now.staticShims}`);
  if (now.inventedOpen > base.inventedOpen) problems.push(`open invented semantics rose ${base.inventedOpen} -> ${now.inventedOpen}`);
  if (now.original < base.original) problems.push(`original-bytecode refs fell ${base.original} -> ${now.original}`);
  if (problems.length) {
    console.error(`reference ratchet failed:\n  ${problems.join("\n  ")}`);
    process.exit(1);
  }
  console.log("reference ratchet ok");
}
