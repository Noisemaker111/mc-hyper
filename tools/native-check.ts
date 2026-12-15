// Batched verification for the pure-Rust workspace in ONE command: cargo test
// for the crates/* crates (8 by default), optional clippy with warnings as
// errors, optional TypeScript fast gate. Local mode spawns argv arrays here;
// --cloud packs every step into ONE base64-encoded POSIX bash script (immune
// to Windows PowerShell quoting) and dispatches a single compute job.
import { ROOT, which } from "./lib/machine.ts";

/** Every pure-Rust crate under crates/, in workspace order. */
export const DEFAULT_CRATES = [
  "mchyper-core",
  "mchyper-proto",
  "mchyper-world",
  "mchyper-ir",
  "mchyper-mmt",
  "mchyper-aot",
  "mchyper-jvmrt",
  "mchyper-server",
] as const;

export interface CheckOpts {
  crates: string[];
  clippy: boolean;
  release: boolean;
  cloud: boolean;
  ts: boolean;
  json: boolean;
  help: boolean;
}

export interface CheckStep {
  name: string;
  argv: string[];
}

export interface CheckPlan {
  crates: string[];
  release: boolean;
  cloud: boolean;
  steps: CheckStep[];
}

export interface StepResult {
  name: string;
  ok: boolean;
  exitCode: number;
  ms: number;
  tail: string;
}

export interface CheckSummary {
  mode: "local" | "cloud";
  crates: string[];
  release: boolean;
  ok: boolean;
  steps: StepResult[];
}

const USAGE = [
  "Usage: bun tools/native-check.ts [--crates a,b] [--clippy] [--release] [--cloud] [--ts] [--json]",
  "  --crates a,b  crates to test (default: all crates/*)",
  "  --clippy      also run cargo clippy --all-targets -- -D warnings",
  "  --release     build in release mode",
  "  --cloud       run once on a compute VM (cpu:8g) instead of locally",
  "  --ts          also run bun run test:fast",
  "  --json        machine-readable summary (stdout stays under 2 KB either way)",
].join("\n");

/** Parses argv into check options. Closed flags: anything unknown throws. */
export function parseCheckArgs(argv: string[]): CheckOpts {
  const opts: CheckOpts = {
    crates: [...DEFAULT_CRATES],
    clippy: false,
    release: false,
    cloud: false,
    ts: false,
    json: false,
    help: false,
  };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--clippy") opts.clippy = true;
    else if (arg === "--release") opts.release = true;
    else if (arg === "--cloud") opts.cloud = true;
    else if (arg === "--ts") opts.ts = true;
    else if (arg === "--json") opts.json = true;
    else if (arg === "--help" || arg === "-h") opts.help = true;
    else if (arg === "--crates" || arg.startsWith("--crates=")) {
      const value = arg === "--crates" ? argv[++i] : arg.slice("--crates=".length);
      if (!value || value.startsWith("--")) throw new Error("--crates needs a comma-separated crate list");
      opts.crates = parseCrates(value);
    } else {
      throw new Error("unknown flag: " + arg);
    }
  }
  return opts;
}

function parseCrates(value: string): string[] {
  const names = [...new Set(value.split(",").map((s) => s.trim()).filter(Boolean))];
  if (!names.length) throw new Error("--crates needs at least one crate name");
  for (const name of names) {
    if (!(DEFAULT_CRATES as readonly string[]).includes(name)) {
      throw new Error("unknown crate: " + name + " (known: " + DEFAULT_CRATES.join(", ") + ")");
    }
  }
  return names;
}

function cratesArgv(crates: string[]): string[] {
  return crates.flatMap((c) => ["-p", c]);
}

/** Builds the ordered step list for a check run. Pure: spawns nothing. */
export function buildCheckPlan(
  opts: { crates?: string[]; clippy?: boolean; release?: boolean; cloud?: boolean; ts?: boolean } = {},
): CheckPlan {
  const crates = opts.crates?.length ? [...opts.crates] : [...DEFAULT_CRATES];
  for (const name of crates) {
    if (!(DEFAULT_CRATES as readonly string[]).includes(name)) {
      throw new Error("unknown crate: " + name + " (known: " + DEFAULT_CRATES.join(", ") + ")");
    }
  }
  const release = opts.release ?? false;
  const releaseArg = release ? ["--release"] : [];
  const steps: CheckStep[] = [
    { name: "cargo test", argv: ["cargo", "test", ...releaseArg, ...cratesArgv(crates)] },
  ];
  if (opts.clippy) {
    steps.push({
      name: "cargo clippy",
      argv: ["cargo", "clippy", ...releaseArg, ...cratesArgv(crates), "--all-targets", "--", "-D", "warnings"],
    });
  }
  if (opts.ts) {
    steps.push({ name: "test:fast", argv: ["bun", "run", "test:fast"] });
  }
  return { crates, release, cloud: opts.cloud ?? false, steps };
}

/** POSIX-single-quotes one argv word (safe for any bytes except NUL). */
export function shellQuote(word: string): string {
  if (/^[A-Za-z0-9_@%+=:,./-]+$/.test(word)) return word;
  return "'" + word.replaceAll("'", "'\\''") + "'";
}

/**
 * Encodes command argv arrays as ONE base64 POSIX bash script: a strict-mode
 * header, then one shell-quoted command per line. Base64 keeps the script
 * intact through shells (notably Windows PowerShell) that would otherwise
 * mangle quotes and operators. Pure: spawns nothing.
 */
export function encodeCloudScript(cmds: string[][]): string {
  const lines = ["#!/usr/bin/env bash", "set -euo pipefail", ...cmds.map((argv) => argv.map(shellQuote).join(" "))];
  return Buffer.from(lines.join("\n") + "\n", "utf8").toString("base64");
}

/** The single compute dispatch for a cloud run, as an argv array. */
export function buildCloudArgv(plan: CheckPlan): string[] {
  const script = encodeCloudScript(plan.steps.map((s) => s.argv));
  return ["compute", "--need", "cpu:8g", "--", "bash", "-c", "echo " + script + " | base64 -d | bash"];
}

function tailOf(text: string, max = 400): string {
  const trimmed = text.trim();
  return trimmed.length <= max ? trimmed : "..." + trimmed.slice(-max);
}

function runStep(step: CheckStep): StepResult {
  const started = Date.now();
  const r = Bun.spawnSync(step.argv, { cwd: ROOT, stdout: "pipe", stderr: "pipe" });
  const exitCode = r.exitCode ?? 1;
  const out = new TextDecoder().decode(r.stdout ?? new Uint8Array());
  const err = new TextDecoder().decode(r.stderr ?? new Uint8Array());
  return { name: step.name, ok: exitCode === 0, exitCode, ms: Date.now() - started, tail: tailOf(out + "\n" + err) };
}

export function formatCheckSummary(summary: CheckSummary): string {
  const lines = [
    "native-check (" + summary.mode + (summary.release ? ", release" : "") + "): " + summary.crates.join(", "),
  ];
  for (const step of summary.steps) {
    lines.push("  " + step.name + ": " + (step.ok ? "ok" : "FAILED exit " + step.exitCode) + " (" + step.ms + "ms)");
    if (!step.ok && step.tail) lines.push("    " + step.tail.replaceAll("\n", "\n    "));
  }
  lines.push("OVERALL: " + (summary.ok ? "PASS" : "FAIL"));
  return lines.join("\n");
}

if (import.meta.main) {
  let opts: CheckOpts;
  try {
    opts = parseCheckArgs(process.argv.slice(2));
  } catch (e) {
    console.error((e as Error).message + "\n" + USAGE);
    process.exit(2);
  }
  if (opts.help) {
    console.log(USAGE);
    process.exit(0);
  }
  const plan = buildCheckPlan(opts);
  let summary: CheckSummary;
  if (opts.cloud) {
    if (!which("compute")) {
      console.error("native-check: `compute` is not on PATH (cloud mode needs it)");
      process.exit(1);
    }
    const started = Date.now();
    const r = Bun.spawnSync(buildCloudArgv(plan), { cwd: ROOT, stdout: "pipe", stderr: "pipe" });
    const exitCode = r.exitCode ?? 1;
    const out = new TextDecoder().decode(r.stdout ?? new Uint8Array());
    const err = new TextDecoder().decode(r.stderr ?? new Uint8Array());
    const cloudTail = tailOf(out + "\n" + err);
    summary = {
      mode: "cloud",
      crates: plan.crates,
      release: plan.release,
      ok: exitCode === 0,
      steps: plan.steps.map((s, i) => ({
        name: s.name,
        ok: exitCode === 0,
        exitCode,
        ms: Date.now() - started,
        tail: i === plan.steps.length - 1 ? cloudTail : "",
      })),
    };
  } else {
    if (!which("cargo")) {
      console.error("native-check: `cargo` is not on PATH: install Rust (rustup) or run with --cloud");
      process.exit(1);
    }
    const results: StepResult[] = [];
    for (const step of plan.steps) {
      const result = runStep(step);
      results.push(result);
      if (!result.ok) break; // fail fast: later steps cannot rescue a red earlier one
    }
    summary = {
      mode: "local",
      crates: plan.crates,
      release: plan.release,
      ok: results.every((r) => r.ok) && results.length === plan.steps.length,
      steps: results,
    };
  }
  console.log(opts.json ? JSON.stringify(summary) : formatCheckSummary(summary));
  process.exit(summary.ok ? 0 : 1);
}
