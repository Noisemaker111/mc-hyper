// Fast ($0) Cargo error sifter: runs Cargo once with JSON messages, then prints at most a handful of
// deduplicated root errors in one compact line each so compiler failures never blow up a context window.
// The full raw Cargo output always lands in .runs/last-build.log for the one time the detail is needed.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { ROOT, which } from "./lib/machine.ts";

export interface SiftResult {
  ok: boolean;
  errorCount: number;
  warningCount: number;
  omittedErrors: number;
  errors: string[];
  warnings: string[];
}

const USAGE =
  "Usage: bun tools/cargo-sift.ts <check|test|clippy|build> [crate] [--release] [--all-targets] [--max N] [--json] [-- <extra cargo args>]";
const SUBCOMMANDS = new Set(["check", "test", "clippy", "build"]);
const LOG_PATH = ".runs/last-build.log";

const collapse = (s: string) => s.replace(/\s+/g, " ").trim();

interface SpanLike {
  file_name?: unknown;
  line_start?: unknown;
  is_primary?: unknown;
}

function formatMessage(code: string, file: string, line: number | null, text: string): string {
  let out = "";
  if (code) out += `${code} `;
  if (file && line !== null) out += `${file}:${line} — `;
  else if (file) out += `${file} — `;
  return out + text;
}

/** Pure parser over Cargo's `--message-format=json` output (JSONL on stdout). No cargo invocation. */
export function siftCargoJson(jsonl: string, maxErrors = 8): SiftResult {
  const limit = Number.isFinite(maxErrors) ? Math.max(0, Math.floor(maxErrors)) : 8;
  const errorsAll: string[] = [];
  const warningsAll: string[] = [];
  const seenErrors = new Set<string>();
  const seenWarnings = new Set<string>();

  for (const rawLine of jsonl.split("\n")) {
    const line = rawLine.trim();
    if (!line) continue;
    let rec: unknown;
    try {
      rec = JSON.parse(line);
    } catch {
      continue;
    }
    if (!rec || typeof rec !== "object") continue;
    const r = rec as { reason?: unknown; message?: unknown };
    if (r.reason !== "compiler-message") continue;
    if (!r.message || typeof r.message !== "object") continue;
    const msg = r.message as { level?: unknown; code?: { code?: unknown } | null; message?: unknown; spans?: unknown };
    const level = typeof msg.level === "string" ? msg.level : "";
    if (level !== "error" && level !== "warning") continue;
    const text = collapse(typeof msg.message === "string" ? msg.message : "");
    if (!text) continue;
    const code = msg.code && typeof msg.code === "object" && typeof msg.code.code === "string" ? msg.code.code : "";
    const spans = Array.isArray(msg.spans) ? (msg.spans as SpanLike[]) : [];
    const primary = spans.find((s) => s && s.is_primary === true) ?? spans[0];
    const file = primary && typeof primary.file_name === "string" ? primary.file_name : "";
    const lineStart =
      primary && typeof primary.line_start === "number" && Number.isFinite(primary.line_start) ? primary.line_start : null;
    const key = `${code}\0${file}:${lineStart ?? ""}\0${text}`;
    const formatted = formatMessage(code, file, lineStart, text);
    if (level === "error") {
      if (seenErrors.has(key)) continue;
      seenErrors.add(key);
      errorsAll.push(formatted);
    } else {
      if (seenWarnings.has(key)) continue;
      seenWarnings.add(key);
      warningsAll.push(formatted);
    }
  }

  const errors = errorsAll.slice(0, limit);
  return {
    ok: errorsAll.length === 0,
    errorCount: errorsAll.length,
    warningCount: warningsAll.length,
    omittedErrors: Math.max(0, errorsAll.length - errors.length),
    errors,
    warnings: warningsAll,
  };
}

function usageExit(message?: string): never {
  if (message) console.error(message);
  console.error(USAGE);
  process.exit(2);
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  if (args.length === 1 && (args[0] === "-h" || args[0] === "--help")) {
    console.log(USAGE);
    process.exit(0);
  }
  const sub = args[0];
  if (!sub || !SUBCOMMANDS.has(sub)) usageExit(`Unknown or missing subcommand: ${sub ?? ""}`);

  let crate: string | null = null;
  let release = false;
  let allTargets = false;
  let maxErrors = 8;
  let asJson = false;
  const extra: string[] = [];

  for (let i = 1; i < args.length; i++) {
    const a = args[i];
    if (a === "--") {
      extra.push(...args.slice(i + 1));
      break;
    } else if (a === "--release") release = true;
    else if (a === "--all-targets") allTargets = true;
    else if (a === "--json") asJson = true;
    else if (a === "-h" || a === "--help") {
      console.log(USAGE);
      process.exit(0);
    } else if (a === "--max") {
      const v = args[++i];
      if (v === undefined || !/^\d+$/.test(v)) usageExit("Invalid --max value");
      maxErrors = Number(v);
    } else if (a.startsWith("--max=")) {
      const v = a.slice("--max=".length);
      if (!/^\d+$/.test(v)) usageExit("Invalid --max value");
      maxErrors = Number(v);
    } else if (a.startsWith("-")) {
      usageExit(`Unknown flag: ${a}`);
    } else if (crate === null) {
      crate = a;
    } else {
      usageExit(`Unexpected argument: ${a}`);
    }
  }

  const cargo = which("cargo");
  if (!cargo) {
    console.error("cargo is not on PATH");
    process.exit(127);
  }

  const argv = [
    cargo,
    sub,
    ...(crate ? ["-p", crate] : []),
    ...(release ? ["--release"] : []),
    ...(allTargets ? ["--all-targets"] : []),
    "--message-format=json",
    ...(extra.length ? ["--", ...extra] : []),
  ];
  const res = Bun.spawnSync(argv, { cwd: ROOT, stdout: "pipe", stderr: "pipe" });
  const stdoutText = new TextDecoder().decode(res.stdout);
  const stderrText = new TextDecoder().decode(res.stderr);
  const exitCode = res.exitCode ?? 1;

  mkdirSync(join(ROOT, ".runs"), { recursive: true });
  const separator = stdoutText && stderrText && !stdoutText.endsWith("\n") ? "\n" : "";
  writeFileSync(join(ROOT, LOG_PATH), stdoutText + separator + stderrText);

  const sifted = siftCargoJson(stdoutText, maxErrors);
  const ok = exitCode === 0 && sifted.errorCount === 0;

  if (asJson) {
    console.log(
      JSON.stringify({
        ok,
        exitCode,
        errorCount: sifted.errorCount,
        warningCount: sifted.warningCount,
        omittedErrors: sifted.omittedErrors,
        errors: sifted.errors,
        logPath: LOG_PATH,
      }),
    );
    process.exit(exitCode);
  }

  const lines: string[] = sifted.errors.map((l) => (l.length > 200 ? `${l.slice(0, 199)}…` : l));
  if (sifted.omittedErrors > 0) lines.push(`+${sifted.omittedErrors} more errors omitted`);
  if (sifted.warningCount > 0) lines.push(`${sifted.warningCount} warning${sifted.warningCount === 1 ? "" : "s"}`);
  if (!ok) {
    if (sifted.errorCount === 0) lines.push(`cargo ${sub} failed (exit ${exitCode})`);
    lines.push(`log: ${LOG_PATH}`);
  } else if (sifted.warningCount === 0) {
    lines.push("ok");
  }
  let out = lines.join("\n");
  // Default stdout stays <= 2 KB regardless of how verbose Cargo was.
  while (new TextEncoder().encode(out).length > 2048 && out.length > 0) out = out.slice(0, -1);
  console.log(out);
  process.exit(exitCode);
}
