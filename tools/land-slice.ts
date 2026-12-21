#!/usr/bin/env bun
// Command: `compute --here -- bun tools/land-slice.ts --note "what landed" [--agents N] [--accept-gate-change "what it exposed"] [--dry-run]`
// Lands the current branch's commits on trunk (`origin hyper-v1`) for a shim-family owner:
//   1. rebase onto origin/hyper-v1, resolving conflicts in generated records by regeneration
//      (scoreboard headline, tools/reference-baseline.json, docs/throughput.tsv) and timing it;
//   2. build the server, run the reference ratchet, the six-mod construct gate and `bun run check`;
//   3. regenerate the records from `reference-coverage`, commit them, push; on a push race, repeat.
// Nobody edits the generated records by hand, so parallel slices never conflict on bookkeeping.
import { existsSync, mkdirSync, mkdtempSync, copyFileSync, readFileSync, writeFileSync } from "node:fs";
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

/** Conflicted paths that only touch generated records can be resolved by regenerating them. */
export const onlyGenerated = (paths: string[]) => paths.length > 0 && paths.every((p) => GENERATED.includes(p));
// A push loses a race only when the remote moved; anything else (a hook, credentials) must surface.
export const pushRaced = (out: string) => /\[rejected\]|fetch first|non-fast-forward|cannot lock ref/.test(out);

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
  const p = Bun.spawnSync(cmd, { cwd: opts.cwd, stdout: "pipe", stderr: "pipe", env: process.env });
  const out = p.stdout.toString() + p.stderr.toString();
  if (!opts.quiet) process.stdout.write(out.split("\n").slice(-12).join("\n"));
  if (p.exitCode !== 0 && !opts.allowFail) throw Error(`${cmd.join(" ")} failed (exit ${p.exitCode})\n${out.slice(-3000)}`);
  return { code: p.exitCode ?? 1, out };
}

async function main() {
  const { values } = parseArgs({
    args: Bun.argv.slice(2),
    options: {
      note: { type: "string" },
      agents: { type: "string" },
      "accept-gate-change": { type: "string" },
      "dry-run": { type: "boolean" },
    },
  });
  if (!values.note) throw Error('usage: bun tools/land-slice.ts --note "what landed" [--agents N] [--accept-gate-change "..."]');
  const root = resolve(import.meta.dir, "..");
  const git = (args: string[], allowFail = false) => sh(["git", ...args], { cwd: root, allowFail, quiet: true });
  if (git(["status", "--porcelain", "--untracked-files=no"]).out.trim()) throw Error("commit or stash your changes first");
  const pack = existsSync(join(root, CANONICAL_PACK)) ? join(root, CANONICAL_PACK) : join(MAIN, CANONICAL_PACK);
  const gateBase = join(MAIN, ".runs/shim-slices/latest/construction.tsv");

  for (let attempt = 1; attempt <= 5; attempt++) {
    // 1. Rebase, regenerating any record conflicts.
    const t0 = performance.now();
    git(["fetch", "-q", "origin", "hyper-v1"]);
    let rebase = git(["rebase", "origin/hyper-v1"], true);
    while (rebase.code !== 0) {
      const conflicted = git(["diff", "--name-only", "--diff-filter=U"]).out.split(/\r?\n/).filter(Boolean);
      if (!onlyGenerated(conflicted)) {
        git(["rebase", "--abort"], true);
        throw Error(`rebase conflicts outside generated records, resolve them by hand: ${conflicted.join(", ") || rebase.out.slice(-500)}`);
      }
      // During a rebase "ours" is the upstream side; the records are regenerated below anyway.
      git(["checkout", "--ours", "--", ...conflicted]);
      git(["add", "--", ...conflicted]);
      rebase = sh(["git", "-c", "core.editor=true", "rebase", "--continue"], { cwd: root, allowFail: true, quiet: true });
    }
    const rebaseSeconds = Math.round((performance.now() - t0) / 1000);
    console.log(`rebased onto origin/hyper-v1 in ${rebaseSeconds} s`);

    // 2. Gates.
    sh(["cargo", "build", "-p", "mchyper-server", "--profile", "iterate"], { cwd: root });
    const scratch = mkdtempSync(join(tmpdir(), "land-slice-"));
    const covJson = join(scratch, "coverage.json");
    sh(["bun", "tools/reference-coverage.ts", "--pack", pack, "--json", covJson, "--check"], { cwd: root });
    const cov = JSON.parse(readFileSync(covJson, "utf8")) as Coverage;
    const gateOut = join(root, ".runs/land-gate");
    const gate = sh(["bash", "tools/construct-gate.sh", gateOut, ...(existsSync(gateBase) ? [gateBase] : [])], { cwd: root, allowFail: true });
    if (gate.code === 3 && !values["accept-gate-change"]) {
      throw Error("construct gate outcome changed; if the change is faithful, rerun with --accept-gate-change \"what it exposed\"");
    }
    if (gate.code !== 0 && gate.code !== 3) throw Error(`construct gate failed (exit ${gate.code})`);
    sh(["bun", "run", "check"], { cwd: root });

    // 3. Regenerate records and commit them.
    const head = git(["rev-parse", "--short", "HEAD"]).out.trim();
    sh(["bun", "tools/reference-coverage.ts", "--pack", pack, "--update-baseline"], { cwd: root, quiet: true });
    const baselinePath = join(root, "tools/reference-baseline.json");
    const baseline = JSON.parse(readFileSync(baselinePath, "utf8"));
    baseline.pack = CANONICAL_PACK;
    writeFileSync(baselinePath, `${JSON.stringify(baseline, null, 2)}\n`);
    const ledger = readFileSync(join(root, "docs/invented-semantics.tsv"), "utf8").split(/\r?\n/).slice(1).filter(Boolean).map((l) => l.split("\t"));
    const scoreboardPath = join(root, "scoreboard.md");
    writeFileSync(scoreboardPath, replaceHeadline(readFileSync(scoreboardPath, "utf8"), renderHeadline(cov, ledger.filter((r) => r[1] === "open").map((r) => r[0]))));
    const note = values["accept-gate-change"] ? `${values.note} (gate change: ${values["accept-gate-change"]})` : values.note;
    const now = new Date();
    // Local wall-clock time, matching the earlier rows of docs/throughput.tsv.
    const time = new Date(now.getTime() - now.getTimezoneOffset() * 60_000).toISOString().slice(0, 16);
    const agents = Number(values.agents ?? process.env.MCHYPER_AGENTS ?? 1);
    writeFileSync(join(root, "docs/throughput.tsv"), readFileSync(join(root, "docs/throughput.tsv"), "utf8").replace(/\n*$/, "\n") + throughputRow(time, head, agents, cov, rebaseSeconds, note) + "\n");
    git(["add", ...GENERATED]);
    git(["commit", "-q", "-m", `records: ${values.note}\n\nRegenerated by tools/land-slice.ts from reference-coverage.\n\nCo-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`]);
    if (values["dry-run"]) {
      console.log("dry run: not pushing");
      return;
    }
    const push = git(["push", "origin", "HEAD:hyper-v1"], true);
    if (push.code === 0) {
      if (gate.code === 0 || values["accept-gate-change"]) {
        mkdirSync(join(MAIN, ".runs/shim-slices/latest"), { recursive: true });
        copyFileSync(join(gateOut, "construction.tsv"), gateBase);
      }
      console.log(`landed ${head} + records on hyper-v1 (attempt ${attempt}, rebase ${rebaseSeconds} s)`);
      return;
    }
    git(["reset", "-q", "--hard", "HEAD~1"]);
    if (!pushRaced(push.out)) throw Error(`push failed (not a race with another landing):\n${push.out.slice(-3000)}`);
    console.log(`push raced another landing (attempt ${attempt}); dropping the records commit and retrying`);
  }
  throw Error("could not land after 5 attempts");
}

if (import.meta.main) await main();
