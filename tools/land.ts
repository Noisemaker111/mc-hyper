// Worktree batch landing for MC Hyper: `ready` proves HEAD is clean, based
// on the target branch, and free of stub macros in changed Rust; `queue`
// cherry-picks a batch of SHAs onto the current branch in order, or reports
// the plan with --dry-run. A queue run either lands every commit or stops
// at the conflicting SHA, aborts, and rolls back — never half-applied.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { ROOT } from "./lib/machine.ts";

export interface LandArgs {
  command: "ready" | "queue" | "help";
  shas: string[];
  base?: string;
  dryRun: boolean;
  json: boolean;
  help: boolean;
}

export interface FileConflict {
  a: string;
  b: string;
  files: string[];
}

const USAGE = [
  "Usage: bun tools/land.ts ready [--base <branch>] [--json]",
  "       bun tools/land.ts queue <sha1> [sha2...] [--base <branch>] [--dry-run] [--json]",
  "  ready            clean tree + based on target branch + no stub macros in changed Rust -> READY <sha>",
  "  queue            cherry-pick SHAs onto the current branch, in order (all-or-nothing)",
  "  --dry-run        queue only: print the plan, apply nothing",
  "  --base <branch>  target branch to verify against (default: origin/HEAD, else main/master)",
  "  --json           machine-readable result",
].join("\n");

const SHA_RE = /^[0-9a-f]{7,40}$/i;

/** Parses argv for `ready` / `queue`. Closed flags: anything unknown throws. */
export function parseLandArgs(argv: string[]): LandArgs {
  if (!argv.length) throw new Error("missing command (ready or queue)");
  const [first, ...rest] = argv;
  if (first === "--help" || first === "-h") {
    return { command: "help", shas: [], dryRun: false, json: false, help: true };
  }
  if (first !== "ready" && first !== "queue") throw new Error("unknown command: " + first);
  const args: LandArgs = { command: first, shas: [], dryRun: false, json: false, help: false };
  for (let i = 0; i < rest.length; i++) {
    const arg = rest[i];
    if (arg === "--json") args.json = true;
    else if (arg === "--help" || arg === "-h") args.help = true;
    else if (arg === "--dry-run") {
      if (args.command !== "queue") throw new Error("--dry-run is only valid for queue");
      args.dryRun = true;
    } else if (arg === "--base" || arg.startsWith("--base=")) {
      const value = arg === "--base" ? rest[++i] : arg.slice("--base=".length);
      if (!value) throw new Error("--base needs a branch name");
      args.base = value;
    } else if (arg.startsWith("--")) {
      throw new Error("unknown flag: " + arg);
    } else if (args.command === "queue") {
      if (!SHA_RE.test(arg)) throw new Error("invalid commit SHA: " + arg);
      args.shas.push(arg);
    } else {
      throw new Error("unexpected argument for ready: " + arg);
    }
  }
  if (args.command === "queue" && !args.shas.length) throw new Error("queue needs at least one commit SHA");
  return args;
}

/**
 * Every pair of commits that touch a common file, with the shared files
 * sorted. Pairs come out in input order. Pure: spawns nothing. An empty
 * result means the batch's file sets are disjoint.
 */
export function detectFileConflicts(commits: { sha: string; files: string[] }[]): FileConflict[] {
  const unique = commits.map((c) => ({ sha: c.sha, files: new Set(c.files) }));
  const conflicts: FileConflict[] = [];
  for (let i = 0; i < unique.length; i++) {
    for (let j = i + 1; j < unique.length; j++) {
      const shared = [...unique[i].files].filter((f) => unique[j].files.has(f)).sort();
      if (shared.length) conflicts.push({ a: unique[i].sha, b: unique[j].sha, files: shared });
    }
  }
  return conflicts;
}

/** Whether a repo-relative Rust path is test code (exempt from stub scans). */
export function isTestRustPath(relPath: string): boolean {
  const parts = relPath.split("/");
  const base = parts[parts.length - 1];
  return parts.includes("tests") || base.endsWith("_test.rs") || base.startsWith("test_");
}

/** Blanks out `#[cfg(test)] mod ... { ... }` blocks, preserving newlines (and so line numbers). */
export function stripTestModules(text: string): string {
  let out = text;
  for (;;) {
    const attr = out.indexOf("#[cfg(test)]");
    if (attr < 0) return out;
    const modAt = out.indexOf("mod", attr);
    const openBrace = out.indexOf("{", modAt < 0 ? attr : modAt);
    if (modAt < 0 || openBrace < 0) return out;
    let depth = 0;
    let end = openBrace;
    for (; end < out.length; end++) {
      if (out[end] === "{") depth++;
      else if (out[end] === "}" && --depth === 0) {
        end++;
        break;
      }
    }
    const blanked = out.slice(attr, end).replace(/[^\n]/g, " ");
    out = out.slice(0, attr) + blanked + out.slice(end);
  }
}

/**
 * Stub-macro hits (`todo!()` / `unimplemented!()`) in non-test Rust code,
 * as `path:line: macro!()` strings. Test files, `#[cfg(test)]` modules,
 * and `//` comments are exempt.
 */
export function scanRustForStubs(relPath: string, text: string): string[] {
  if (isTestRustPath(relPath)) return [];
  const hits: string[] = [];
  stripTestModules(text)
    .split("\n")
    .forEach((line, i) => {
      const code = line.split("//")[0];
      const match = code.match(/\b(todo|unimplemented)!\s*\(/);
      if (match) hits.push(relPath + ":" + (i + 1) + ": " + match[1] + "!()");
    });
  return hits;
}

function git(args: string[], extraEnv: Record<string, string> = {}): { ok: boolean; out: string } {
  const r = Bun.spawnSync(["git", ...args], {
    cwd: ROOT,
    env: { ...process.env, ...extraEnv },
    stdout: "pipe",
    stderr: "pipe",
  });
  return { ok: r.exitCode === 0, out: new TextDecoder().decode(r.stdout ?? new Uint8Array()).trim() };
}

const gitOut = (args: string[]) => {
  const r = git(args);
  return r.ok ? r.out : null;
};

const short = (sha: string) => sha.slice(0, 8);
const branchName = () => gitOut(["rev-parse", "--abbrev-ref", "HEAD"]) ?? "HEAD";

/** The target branch: explicit --base, else origin/HEAD, else main, else master. */
function resolveBase(explicit?: string): { base: string | null; error?: string } {
  if (explicit) {
    return gitOut(["rev-parse", "--verify", "--quiet", explicit + "^{commit}"])
      ? { base: explicit }
      : { base: null, error: "unknown base branch: " + explicit };
  }
  const originHead = gitOut(["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"]);
  const fromOrigin = originHead?.startsWith("origin/") ? originHead.slice("origin/".length) : null;
  for (const candidate of [fromOrigin, "main", "master"]) {
    if (candidate && gitOut(["rev-parse", "--verify", "--quiet", candidate + "^{commit}"])) {
      return { base: candidate };
    }
  }
  return { base: null, error: "cannot determine the target branch (pass --base <branch>)" };
}

export interface ReadyResult {
  ready: boolean;
  sha: string | null;
  base: string | null;
  reasons: string[];
  checkedRustFiles: string[];
}

/** The `ready` verdict: clean tree, HEAD based on the target branch, no stub macros. */
export function readyCheck(explicitBase?: string): ReadyResult {
  const reasons: string[] = [];
  const sha = gitOut(["rev-parse", "HEAD"]);
  if (!sha) reasons.push("no HEAD commit in this checkout");

  const porcelain = gitOut(["status", "--porcelain"]) ?? "";
  const dirty = porcelain ? porcelain.split("\n").filter(Boolean) : [];
  if (dirty.length) {
    const shown = dirty.slice(0, 3).join(", ");
    reasons.push("working tree is dirty (" + dirty.length + " path(s): " + shown + (dirty.length > 3 ? ", ..." : "") + ")");
  }

  const { base, error } = resolveBase(explicitBase);
  if (error) reasons.push(error);

  const checkedRustFiles: string[] = [];
  if (base && sha) {
    if (!git(["merge-base", "--is-ancestor", base, "HEAD"]).ok) {
      reasons.push("HEAD is not based on " + base + " (tip of " + base + " is not an ancestor of HEAD)");
    }
    const changed = gitOut(["diff", "--name-only", base + "...HEAD"]) ?? "";
    for (const rel of changed.split("\n").filter((f) => f.endsWith(".rs") && !isTestRustPath(f))) {
      checkedRustFiles.push(rel);
      const shown = gitOut(["show", "HEAD:" + rel]);
      const text = shown ?? (existsSync(join(ROOT, rel)) ? readFileSync(join(ROOT, rel), "utf8") : "");
      for (const hit of scanRustForStubs(rel, text)) reasons.push("stub macro in changed Rust: " + hit);
    }
  }
  return { ready: reasons.length === 0, sha, base, reasons, checkedRustFiles };
}

interface QueueEntry {
  input: string;
  sha: string;
  files: string[];
}

function resolveQueueEntry(input: string): QueueEntry | null {
  const sha = gitOut(["rev-parse", "--verify", "--quiet", input + "^{commit}"]);
  if (!sha) return null;
  const files = (gitOut(["diff-tree", "--root", "--no-commit-id", "--name-only", "-r", sha]) ?? "")
    .split("\n")
    .filter(Boolean);
  return { input, sha, files };
}

/** Cherry-picks in order; on conflict aborts and resets to `startHead`. Caller guarantees a clean tree. */
function applyQueue(shas: string[], startHead: string): { applied: number; failedSha: string | null } {
  let applied = 0;
  for (const sha of shas) {
    const r = git(["-c", "core.editor=true", "cherry-pick", sha], { GIT_EDITOR: "true" });
    if (!r.ok) {
      git(["cherry-pick", "--abort"]);
      git(["reset", "--hard", startHead]);
      return { applied, failedSha: sha };
    }
    applied++;
  }
  return { applied, failedSha: null };
}

if (import.meta.main) {
  let args: LandArgs;
  try {
    args = parseLandArgs(process.argv.slice(2));
  } catch (e) {
    console.error((e as Error).message + "\n" + USAGE);
    process.exit(2);
  }
  if (args.help || args.command === "help") {
    console.log(USAGE);
    process.exit(0);
  }

  if (args.command === "ready") {
    const result = readyCheck(args.base);
    if (args.json) {
      console.log(JSON.stringify(result));
    } else if (result.ready) {
      console.log("READY " + result.sha);
    } else {
      for (const reason of result.reasons) console.log("NOT READY: " + reason);
    }
    process.exit(result.ready ? 0 : 1);
  }

  // queue
  const head = gitOut(["rev-parse", "HEAD"]);
  const entries: QueueEntry[] = [];
  const missing: string[] = [];
  for (const input of args.shas) {
    const entry = resolveQueueEntry(input);
    if (entry) entries.push(entry);
    else missing.push(input);
  }
  const { base, error: baseError } = resolveBase(args.base);
  const problems: string[] = [
    ...missing.map((s) => "unknown commit SHA: " + s),
    ...(baseError ? [baseError] : []),
  ];
  if (!head) problems.push("no HEAD commit in this checkout");
  if (base && head && !git(["merge-base", "--is-ancestor", base, "HEAD"]).ok) {
    problems.push("HEAD is not based on " + base + " (tip of " + base + " is not an ancestor of HEAD)");
  }
  const conflicts = detectFileConflicts(entries);
  const plan = {
    branch: branchName(),
    head,
    base,
    commits: entries.map((e) => ({ sha: e.sha, files: e.files })),
    conflicts,
  };

  if (problems.length) {
    if (args.json) console.log(JSON.stringify({ ok: false, dryRun: args.dryRun, problems, ...plan }));
    else for (const p of problems) console.log("QUEUE BLOCKED: " + p);
    process.exit(1);
  }

  if (args.dryRun) {
    if (args.json) {
      console.log(JSON.stringify({ ok: true, dryRun: true, applied: false, ...plan }));
    } else {
      console.log("QUEUE PLAN onto " + plan.branch + "@" + short(head as string) + " (base " + base + "):");
      entries.forEach((e, i) => console.log("  " + (i + 1) + ". " + short(e.sha) + " (" + e.files.length + " files)"));
      for (const c of conflicts) {
        console.log("  OVERLAP " + short(c.a) + " <-> " + short(c.b) + ": " + c.files.join(", ") + " (sequential cherry-pick order applies)");
      }
      console.log("DRY RUN: nothing applied");
    }
    process.exit(0);
  }

  const porcelain = gitOut(["status", "--porcelain"]) ?? "";
  if (porcelain) {
    const msg = "working tree is dirty; refusing to cherry-pick (commit or stash first)";
    if (args.json) console.log(JSON.stringify({ ok: false, dryRun: false, problems: [msg], ...plan }));
    else console.log("QUEUE BLOCKED: " + msg);
    process.exit(1);
  }

  const outcome = applyQueue(entries.map((e) => e.sha), head as string);
  if (outcome.failedSha) {
    const msg =
      "cherry-pick stopped at " + short(outcome.failedSha) + "; aborted and reset to " + short(head as string) + " (no half-applied state)";
    if (args.json) console.log(JSON.stringify({ ok: false, dryRun: false, failedSha: outcome.failedSha, rolledBackTo: head, ...plan }));
    else console.log("CONFLICT: " + msg);
    process.exit(1);
  }
  const newHead = gitOut(["rev-parse", "HEAD"]);
  if (args.json) {
    console.log(JSON.stringify({ ok: true, dryRun: false, applied: entries.length, newHead, ...plan }));
  } else {
    console.log("LANDED " + entries.length + " commit(s) onto " + plan.branch + (newHead ? " (now " + short(newHead) + ")" : ""));
  }
  process.exit(0);
}
