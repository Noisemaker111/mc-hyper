#!/usr/bin/env bun
// Command: `bun tools/land-slice.ts --after` (door.json's after on this PC) | `bun tools/land-slice.ts --accept-gate-change "what it exposed"`
// Changes land with `door`; this never gates one. After a landing, on this PC (it holds the pack):
//   1. build the server, run the reference ratchet and the six-mod construct gate against the last landed receipts;
//   2. regenerate the records (scoreboard headline, tools/reference-baseline.json, docs/throughput.tsv) from
//      reference-coverage in a scratch worktree of the landed commit, and land them with one `door --sync` run.
// A landing that touched only the records is skipped, so a records commit never regenerates itself.
// Landings that do not touch the Rust server or reference/construct gate inputs are also skipped.
// Nobody edits the generated records by hand. A construct-gate outcome change fails the run (the door opens an
// issue); once it is judged faithful, `--accept-gate-change` makes that run's receipts the new baseline.
import { existsSync, mkdirSync, mkdtempSync, copyFileSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";

export const GENERATED = ["scoreboard.md", "tools/reference-baseline.json", "docs/throughput.tsv"];
export const HEADLINE_START = "<!-- generated:headline (bun tools/land-slice.ts) -->";
export const HEADLINE_END = "<!-- /generated:headline -->";
const CANONICAL_PACK = ".runs/atm10-frameless-census/stock-atm10-server";
const MAIN = join(homedir(), "Projects/mc-hyper");

export type Coverage = {
  results: { pack: string; jars: number; external: number; original: number; oracleVerified: number; shimmedRefs: number;
    shims: number; shimsWithOriginalBytecode: number; shimsNativeBoundary: number; shimsUnmapped: number;
    staticShims: number; staticShimsWithOriginalBytecode: number }[];
  inventedOpen: number; inventedTotal: number;
};

const n = (v: number) => v.toLocaleString("en-US");
const pct = (a: number, b: number) => (b ? ((100 * a) / b).toFixed(1) : "0.0");

/** A change that touched only the generated records (a records commit): nothing to regenerate after it lands. */
export const onlyGenerated = (paths: string[]) => paths.length > 0 && paths.every((p) => GENERATED.includes(p));

const RUST_SERVER_FILES = new Set([
  "Cargo.toml",
  "Cargo.lock",
  "tools/reference-coverage.ts",
  "tools/construct-gate.sh",
  "docs/invented-semantics.tsv",
]);

/** Whether a change touches the Rust server, its Cargo config, or the reference/construct gate inputs. */
export const touchesRustServer = (paths: string[]) =>
  paths.some((raw) => {
    const p = raw.replace(/\\/g, "/");
    return p.startsWith("crates/") || RUST_SERVER_FILES.has(p);
  });

/** The scoreboard headline, rendered from reference-coverage output and the open ledger rows. */
export function renderHeadline(cov: Coverage, openRows: string[]): string {
  const r = cov.results[0];
  const x = r.original + r.oracleVerified;
  return [
    HEADLINE_START,
    `**External Java/MC call surface run from original bytecode or verified against the Java oracle: ${n(x)}/${n(r.external)} (${pct(x, r.external)}%)**, over the server-side calls ATM10's ${r.jars} jars make into the JDK, Minecraft, NeoForge and libraries (one count per distinct method per jar; calls between mods in the pack excluded). Oracle-verified shims: ${n(r.oracleVerified)}.`,
    "",
    `**Hand-written shims remaining: ${n(r.shims)}.** ${n(r.shimsWithOriginalBytecode)} reimplement pure Java whose original bytecode ships in the pack or the JDK, ${n(r.shimsNativeBoundary)} sit at the native boundary, ${n(r.shimsUnmapped)} are unmapped. They serve ${n(r.shimmedRefs)} of the references above (${pct(r.shimmedRefs, r.external)}%). **Hand-written static field values remaining: ${n(r.staticShims)}** (${n(r.staticShimsWithOriginalBytecode)} stand in for a class whose original initializer ships).`,
    "",
    `**Invented runtime semantics open: ${cov.inventedOpen}/${cov.inventedTotal}** ([ledger](docs/invented-semantics.tsv)): ${openRows.map((id) => `\`${id}\``).join(", ") || "none"}.`,
    HEADLINE_END,
  ].join("\n");
}

export function replaceHeadline(scoreboard: string, headline: string): string {
  const a = scoreboard.indexOf(HEADLINE_START);
  const b = scoreboard.indexOf(HEADLINE_END);
  if (a < 0 || b < a) throw Error(`scoreboard.md lacks the ${HEADLINE_START} block`);
  return scoreboard.slice(0, a) + headline + scoreboard.slice(b + HEADLINE_END.length);
}

export function throughputRow(time: string, commit: string, agents: number, cov: Coverage, rebaseSeconds: number, note: string): string {
  const r = cov.results[0];
  const x = r.original + r.oracleVerified;
  return [time, commit, agents, x, r.external, pct(x, r.external), r.shims, r.staticShims, cov.inventedOpen, rebaseSeconds, note.replace(/\s+/g, " ")].join("\t");
}

function sh(cmd: string[], opts: { cwd: string; allowFail?: boolean; quiet?: boolean }) {
  const p = Bun.spawnSync(cmd, { cwd: opts.cwd, stdout: "pipe", stderr: "pipe", env: process.env, windowsHide: true });
  const out = p.stdout.toString() + p.stderr.toString();
  if (!opts.quiet) process.stdout.write(out.split("\n").slice(-12).join("\n"));
  if (p.exitCode !== 0 && !opts.allowFail) throw Error(`${cmd.join(" ")} failed (exit ${p.exitCode})\n${out.slice(-3000)}`);
  return { code: p.exitCode ?? 1, out };
}

const EXES = ["target/iterate/mchyper-server.exe", "target/iterate/mchyper-server"];
const GATE_OUT = ".runs/land-gate";
const GATE_BASE = join(MAIN, ".runs/shim-slices/latest/construction.tsv");

/** Makes the newest construct-gate receipts the baseline the next after run compares against. */
function acceptGateChange(root: string, why: string) {
  const receipts = join(root, GATE_OUT, "construction.tsv");
  if (!existsSync(receipts)) throw Error(`no construct-gate receipts at ${receipts}: the after run makes them`);
  mkdirSync(join(MAIN, ".runs/shim-slices/latest"), { recursive: true });
  copyFileSync(receipts, GATE_BASE);
  console.log(`construct-gate baseline is now ${receipts} (${why})`);
}

/** door.json's after on this PC: gates against the last landed receipts, then the records, landed by one door run. */
async function after(root: string, agents: number) {
  const git = (args: string[], cwd = root) => sh(["git", ...args], { cwd, quiet: true }).out.trim();
  const head = git(["rev-parse", "HEAD"]);
  const touched = git(["diff-tree", "--no-commit-id", "--name-only", "-r", head]).split(/\r?\n/).filter(Boolean);
  if (onlyGenerated(touched)) return console.log(`${head.slice(0, 9)} touched only the records: nothing to regenerate`);
  if (!touchesRustServer(touched)) return console.log(`${head.slice(0, 9)} did not touch the Rust server or reference gates: skipping land-slice`);
  const pack = existsSync(join(root, CANONICAL_PACK)) ? join(root, CANONICAL_PACK) : join(MAIN, CANONICAL_PACK);

  // 1. Gates.
  sh(["cargo", "build", "-p", "mchyper-server", "--profile", "iterate"], { cwd: root });
  const exe = EXES.map((e) => join(root, e)).find((e) => existsSync(e));
  if (!exe) throw Error("cargo build -p mchyper-server --profile iterate made no server binary");
  const scratch = mkdtempSync(join(tmpdir(), "land-slice-"));
  try {
    const covJson = join(scratch, "coverage.json");
    sh(["bun", "tools/reference-coverage.ts", "--pack", pack, "--exe", exe, "--json", covJson, "--check"], { cwd: root });
    const cov = JSON.parse(readFileSync(covJson, "utf8")) as Coverage;
    const gate = sh(["bash", "tools/construct-gate.sh", join(root, GATE_OUT), ...(existsSync(GATE_BASE) ? [GATE_BASE] : [])], { cwd: root, allowFail: true });
    if (gate.code === 3) throw Error('construct gate outcome changed versus the last landed receipts; if the change is faithful: bun tools/land-slice.ts --accept-gate-change "what it exposed"');
    if (gate.code !== 0) throw Error(`construct gate failed (exit ${gate.code})`);
    acceptGateChange(root, `same outcome at ${head.slice(0, 9)}`);

    // 2. Records, regenerated in a scratch worktree of the landed commit (the live checkout stays clean).
    const wt = join(scratch, "records");
    git(["worktree", "add", "-q", "--detach", wt, head]);
    try {
      sh(["bun", "tools/reference-coverage.ts", "--pack", pack, "--exe", exe, "--update-baseline"], { cwd: wt, quiet: true });
      const baselinePath = join(wt, "tools/reference-baseline.json");
      const baseline = JSON.parse(readFileSync(baselinePath, "utf8"));
      baseline.pack = CANONICAL_PACK;
      writeFileSync(baselinePath, `${JSON.stringify(baseline, null, 2)}\n`);
      const ledger = readFileSync(join(wt, "docs/invented-semantics.tsv"), "utf8").split(/\r?\n/).slice(1).filter(Boolean).map((l) => l.split("\t"));
      const scoreboardPath = join(wt, "scoreboard.md");
      writeFileSync(scoreboardPath, replaceHeadline(readFileSync(scoreboardPath, "utf8"), renderHeadline(cov, ledger.filter((r) => r[1] === "open").map((r) => r[0]))));
      const note = git(["log", "-1", "--format=%s", head]);
      const now = new Date();
      // Local wall-clock time, matching the earlier rows of docs/throughput.tsv. The door does the rebase now: 0 s here.
      const time = new Date(now.getTime() - now.getTimezoneOffset() * 60_000).toISOString().slice(0, 16);
      const tsv = join(wt, "docs/throughput.tsv");
      writeFileSync(tsv, readFileSync(tsv, "utf8").replace(/\n*$/, "\n") + throughputRow(time, head.slice(0, 7), agents, cov, 0, note) + "\n");
      git(["add", ...GENERATED], wt);
      git(["commit", "-q", "-m", `records: ${note}\n\nRegenerated by tools/land-slice.ts --after from reference-coverage.\n\nCo-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`], wt);
      // One synchronous door run, no retry: wait before finally deletes wt; when trunk moved, the newer landing's after run regenerates the records.
      const door = sh(["door", "--sync"], { cwd: wt, allowFail: true });
      if (door.code === 2 && /trunk moved/.test(door.out)) return console.log("trunk moved before the records landed: the newer landing's after run regenerates them");
      if (door.code !== 0) throw Error(`door could not land the records (exit ${door.code})`);
    } finally {
      sh(["git", "worktree", "remove", "--force", wt], { cwd: root, allowFail: true, quiet: true });
    }
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}

async function main() {
  const { values } = parseArgs({
    args: Bun.argv.slice(2),
    options: { after: { type: "boolean" }, agents: { type: "string" }, "accept-gate-change": { type: "string" } },
  });
  const root = resolve(import.meta.dir, "..");
  if (values["accept-gate-change"]) return acceptGateChange(root, values["accept-gate-change"]);
  if (!values.after) throw Error('usage: bun tools/land-slice.ts --after | --accept-gate-change "what it exposed" (changes land with door)');
  await after(root, Number(values.agents ?? process.env.MCHYPER_AGENTS ?? 1));
}

if (import.meta.main) await main();
