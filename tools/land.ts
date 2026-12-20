// Worktree batch landing for MC Hyper: `ready` proves HEAD is clean, based
// on the target branch, free of stub macros in changed Rust, and passes the
// golden guard; `queue` cherry-picks a batch of SHAs onto the current branch
// in order, or reports the plan with --dry-run; `prune-worktrees` removes
// merged/patch-equivalent worktrees (dry-run by default, fail-closed).
import { existsSync, readFileSync, statSync } from "node:fs";
import { join, resolve as resolvePath } from "node:path";
import { ROOT, which } from "./lib/machine.ts";
import { checkGoldenGuard } from "./parity-diff.ts";

export interface LandArgs {
  command: "ready" | "queue" | "prune-worktrees" | "help";
  shas: string[];
  base?: string;
  dryRun: boolean;
  apply?: boolean;
  minAgeMin?: number;
  branch?: string;
  allowOverlap?: boolean;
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
  "       bun tools/land.ts queue <sha1> [sha2...] [--base <branch>] [--allow-overlap] [--dry-run] [--json]",
  "       bun tools/land.ts prune-worktrees [--dry-run|--apply] [--min-age-min <N>] [--branch <name>] [--json]",
  "  ready            clean tree + based on target branch + no stub macros + golden guard -> READY <sha>",
  "  queue            cherry-pick SHAs onto the current branch, in order (all-or-nothing)",
  "  --allow-overlap  queue only: permit queued SHAs that touch the same files",
  "  --dry-run        queue/prune-worktrees: print the plan, apply nothing (prune default)",
  "  --apply          prune-worktrees only: actually remove eligible worktrees",
  "  --min-age-min N  prune-worktrees only: skip worktrees younger than N minutes (default 30)",
  "  --branch <name>  prune-worktrees only: only this branch (age filter waived)",
  "  --base <branch>  target branch to verify against (default: @{u}, origin/HEAD, hyper-v1, main, master)",
  "  --json           machine-readable result",
].join("\n");

const SHA_RE = /^[0-9a-f]{7,40}$/i;

/** Parses argv for `ready` / `queue` / `prune-worktrees`. Closed flags: anything unknown throws. */
export function parseLandArgs(argv: string[]): LandArgs {
  if (!argv.length) throw new Error("missing command (ready, queue, or prune-worktrees)");
  const [first, ...rest] = argv;
  if (first === "--help" || first === "-h") {
    return { command: "help", shas: [], dryRun: false, json: false, help: true };
  }
  if (first !== "ready" && first !== "queue" && first !== "prune-worktrees") {
    throw new Error("unknown command: " + first);
  }
  const args: LandArgs = {
    command: first,
    shas: [],
    dryRun: first === "prune-worktrees",
    json: false,
    help: false,
  };
  if (first === "prune-worktrees") {
    args.apply = false;
    args.minAgeMin = 30;
  }
  if (first === "queue") args.allowOverlap = false;
  let sawDryRun = false;
  let sawApply = false;
  for (let i = 0; i < rest.length; i++) {
    const arg = rest[i];
    if (arg === "--json") args.json = true;
    else if (arg === "--help" || arg === "-h") args.help = true;
    else if (arg === "--dry-run") {
      if (args.command !== "queue" && args.command !== "prune-worktrees") throw new Error("--dry-run is only valid for queue or prune-worktrees");
      args.dryRun = true;
      sawDryRun = true;
    } else if (arg === "--apply") {
      if (args.command !== "prune-worktrees") throw new Error("--apply is only valid for prune-worktrees");
      args.apply = true;
      args.dryRun = false;
      sawApply = true;
    } else if (arg === "--allow-overlap") {
      if (args.command !== "queue") throw new Error("--allow-overlap is only valid for queue");
      args.allowOverlap = true;
    } else if (arg === "--min-age-min" || arg.startsWith("--min-age-min=")) {
      if (args.command !== "prune-worktrees") throw new Error("--min-age-min is only valid for prune-worktrees");
      const value = arg === "--min-age-min" ? rest[++i] : arg.slice("--min-age-min=".length);
      const n = Number(value);
      if (value === undefined || !Number.isFinite(n) || n < 0) throw new Error("--min-age-min needs a non-negative number");
      args.minAgeMin = n;
    } else if (arg === "--branch" || arg.startsWith("--branch=")) {
      if (args.command !== "prune-worktrees") throw new Error("--branch is only valid for prune-worktrees");
      const value = arg === "--branch" ? rest[++i] : arg.slice("--branch=".length);
      if (!value) throw new Error("--branch needs a branch name");
      args.branch = value.replace(/^refs\/heads\//, "");
    } else if (arg === "--base" || arg.startsWith("--base=")) {
      if (args.command === "prune-worktrees") throw new Error("--base is not valid for prune-worktrees");
      const value = arg === "--base" ? rest[++i] : arg.slice("--base=".length);
      if (!value) throw new Error("--base needs a branch name");
      args.base = value;
    } else if (arg.startsWith("--")) {
      throw new Error("unknown flag: " + arg);
    } else if (args.command === "queue") {
      if (!SHA_RE.test(arg)) throw new Error("invalid commit SHA: " + arg);
      args.shas.push(arg);
    } else {
      throw new Error("unexpected argument for " + args.command + ": " + arg);
    }
  }
  if (sawDryRun && sawApply) throw new Error("--dry-run and --apply are mutually exclusive");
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

function git(args: string[], extraEnv: Record<string, string> = {}, root = ROOT): { ok: boolean; out: string } {
  const r = Bun.spawnSync(["git", ...args], {
    cwd: root,
    env: { ...process.env, ...extraEnv },
    stdout: "pipe",
    stderr: "pipe",
  });
  return { ok: r.exitCode === 0, out: new TextDecoder().decode(r.stdout ?? new Uint8Array()).trim() };
}

const gitOut = (args: string[], root = ROOT) => {
  const r = git(args, {}, root);
  return r.ok ? r.out : null;
};

const short = (sha: string) => sha.slice(0, 8);
const branchName = (root = ROOT) => gitOut(["rev-parse", "--abbrev-ref", "HEAD"], root) ?? "HEAD";

/** The repo the CLI runs against: cwd's git top-level when inside a repo, else this checkout. */
function detectRepoRoot(): string {
  const r = Bun.spawnSync(["git", "rev-parse", "--show-toplevel"], { cwd: process.cwd(), stdout: "pipe", stderr: "pipe" });
  if (r.exitCode === 0) {
    const top = new TextDecoder().decode(r.stdout).trim();
    if (top) return top;
  }
  return ROOT;
}

/** The target branch: explicit --base, else @{u}, origin/HEAD, hyper-v1, main, master. */
export function resolveBase(explicit?: string, root = ROOT): { base: string | null; error?: string } {
  if (explicit) {
    return gitOut(["rev-parse", "--verify", "--quiet", explicit + "^{commit}"], root)
      ? { base: explicit }
      : { base: null, error: "unknown base branch: " + explicit };
  }
  const upstream = gitOut(["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"], root);
  const originHead = gitOut(["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"], root);
  const fromOrigin = originHead?.startsWith("origin/") ? originHead.slice("origin/".length) : null;
  for (const candidate of [upstream, fromOrigin, "hyper-v1", "origin/hyper-v1", "main", "master"]) {
    if (candidate && gitOut(["rev-parse", "--verify", "--quiet", candidate + "^{commit}"], root)) {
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

/** The `ready` verdict: clean tree, HEAD based on the target branch, no stub macros, golden guard clear. */
export function readyCheck(explicitBase?: string, root = ROOT): ReadyResult {
  const reasons: string[] = [];
  const sha = gitOut(["rev-parse", "HEAD"], root);
  if (!sha) reasons.push("no HEAD commit in this checkout");

  const porcelain = gitOut(["status", "--porcelain"], root) ?? "";
  const dirty = porcelain ? porcelain.split("\n").filter(Boolean) : [];
  if (dirty.length) {
    const shown = dirty.slice(0, 3).join(", ");
    reasons.push("working tree is dirty (" + dirty.length + " path(s): " + shown + (dirty.length > 3 ? ", ..." : "") + ")");
  }

  const { base, error } = resolveBase(explicitBase, root);
  if (error) reasons.push(error);

  const checkedRustFiles: string[] = [];
  if (base && sha) {
    if (!git(["merge-base", "--is-ancestor", base, "HEAD"], {}, root).ok) {
      reasons.push("HEAD is not based on " + base + " (tip of " + base + " is not an ancestor of HEAD)");
    }
    const changed = gitOut(["diff", "--name-only", base + "...HEAD"], root) ?? "";
    const changedFiles = changed.split("\n").filter(Boolean);
    const guard = checkGoldenGuard(changedFiles);
    if (!guard.ok) reasons.push("golden guard violation: " + guard.message);
    for (const rel of changedFiles.filter((f) => f.endsWith(".rs") && !isTestRustPath(f))) {
      checkedRustFiles.push(rel);
      const shown = gitOut(["show", "HEAD:" + rel], root);
      const text = shown ?? (existsSync(join(root, rel)) ? readFileSync(join(root, rel), "utf8") : "");
      for (const hit of scanRustForStubs(rel, text)) reasons.push("stub macro in changed Rust: " + hit);
    }
    // `/// Java `net.minecraft.pkg.Class#method`` tags in changed Rust must name real vanilla symbols, and
    // changed code that clearly recreates a vanilla method says which (.portmap.toml; skips without portmap/jar).
    const portmap = checkedRustFiles.length && existsSync(join(root, ".portmap.toml")) ? which("portmap") : null;
    if (portmap) {
      const r = Bun.spawnSync([portmap, "lint", "--changed", "--base", base], { cwd: root, stdout: "pipe", stderr: "pipe" });
      const out = r.stdout.toString().trim().split(/\r?\n/);
      if (r.exitCode === 1) reasons.push("portmap lint: " + out.filter((l) => !l.startsWith("portmap lint:")).slice(0, 6).join(" | "));
    }
  }
  return { ready: reasons.length === 0, sha, base, reasons, checkedRustFiles };
}

export interface WorktreeEntry {
  path: string;
  head: string | null;
  branch: string | null;
  detached: boolean;
  locked: boolean;
  prunable: boolean;
  bare: boolean;
}

export interface WorktreeProbe {
  dirty: boolean;
  ageMin: number;
  merged: boolean;
  patchEquivalent: boolean;
}

export interface WorktreeDecision {
  eligible: boolean;
  reason: string;
}

export interface PruneOptions {
  root?: string;
  dryRun?: boolean;
  minAgeMin?: number;
  branch?: string;
  json?: boolean;
}

export interface PrunedWorktree extends WorktreeEntry {
  ageMin: number | null;
  dirty: boolean | null;
  merged: boolean | null;
  patchEquivalent: boolean | null;
  eligible: boolean;
  reason: string;
  removed?: boolean;
}

export interface PruneResult {
  ok: boolean;
  dryRun: boolean;
  minAgeMin: number;
  branch: string | null;
  worktrees: PrunedWorktree[];
  candidates: number;
  removed: string[];
  skipped: number;
  errors: string[];
}

/** Parses `git worktree list --porcelain` blocks into entries. */
export function parseWorktreePorcelain(text: string): WorktreeEntry[] {
  const entries: WorktreeEntry[] = [];
  let cur: WorktreeEntry | null = null;
  const push = () => {
    if (cur) entries.push(cur);
    cur = null;
  };
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    if (!line) { push(); continue; }
    if (line.startsWith("worktree ")) {
      push();
      cur = {
        path: line.slice("worktree ".length).trim(),
        head: null,
        branch: null,
        detached: false,
        locked: false,
        prunable: false,
        bare: false,
      };
    } else if (!cur) continue;
    else if (line.startsWith("HEAD ")) cur.head = line.slice("HEAD ".length).trim();
    else if (line.startsWith("branch ")) {
      const ref = line.slice("branch ".length).trim();
      cur.branch = ref.replace(/^refs\/heads\//, "");
    } else if (line === "detached") cur.detached = true;
    else if (line === "locked" || line.startsWith("locked ")) cur.locked = true;
    else if (line === "prunable" || line.startsWith("prunable ")) cur.prunable = true;
    else if (line === "bare") cur.bare = true;
  }
  push();
  return entries;
}

const normPath = (p: string): string => {
  const n = resolvePath(p).replaceAll("\\", "/").replace(/\/+$/, "");
  return process.platform === "win32" ? n.toLowerCase() : n;
};

/** Pure fail-closed eligibility decision for one worktree. */
export function decideWorktreePrune(
  w: WorktreeEntry,
  probe: WorktreeProbe,
  opts: { minAgeMin?: number; branch?: string; main?: boolean; current?: boolean },
): WorktreeDecision {
  const minAgeMin = opts.minAgeMin ?? 30;
  if (opts.main) return { eligible: false, reason: "main checkout" };
  if (opts.current) return { eligible: false, reason: "current checkout" };
  if (w.locked) return { eligible: false, reason: "locked" };
  if (w.detached || !w.branch) return { eligible: false, reason: "detached HEAD" };
  if (opts.branch && w.branch !== opts.branch) return { eligible: false, reason: `branch filter (${opts.branch})` };
  if (w.prunable) return { eligible: false, reason: "prunable (gitdir missing)" };
  if (probe.dirty) return { eligible: false, reason: "dirty working tree" };
  if (!opts.branch && probe.ageMin < minAgeMin) {
    return { eligible: false, reason: `too new (${Math.round(probe.ageMin)} min < ${minAgeMin} min)` };
  }
  if (!probe.merged && !probe.patchEquivalent) {
    return { eligible: false, reason: "not merged or patch-equivalent to HEAD" };
  }
  return { eligible: true, reason: probe.merged ? "merged into HEAD" : "patch-equivalent to HEAD" };
}

/** Fail-closed worktree pruning. Never removes main/current/locked/detached/dirty/unmerged worktrees. */
export function pruneWorktrees(opts: PruneOptions = {}): PruneResult {
  const root = opts.root ?? ROOT;
  const dryRun = opts.dryRun ?? true;
  const minAgeMin = opts.minAgeMin ?? 30;
  const branchFilter = opts.branch ? opts.branch.replace(/^refs\/heads\//, "") : undefined;
  const errors: string[] = [];
  const listRes = git(["worktree", "list", "--porcelain"], {}, root);
  if (!listRes.ok) {
    return {
      ok: false, dryRun, minAgeMin, branch: branchFilter ?? null, worktrees: [],
      candidates: 0, removed: [], skipped: 0, errors: ["git worktree list failed: " + listRes.out],
    };
  }
  const entries = parseWorktreePorcelain(listRes.out);
  const currentTop = gitOut(["rev-parse", "--show-toplevel"], root);
  const currentNorm = currentTop ? normPath(currentTop) : "";
  const worktrees: PrunedWorktree[] = [];
  const removed: string[] = [];
  let candidates = 0;
  for (let i = 0; i < entries.length; i++) {
    const w = entries[i];
    const main = i === 0;
    const current = Boolean(currentNorm) && normPath(w.path) === currentNorm;
    let dirty: boolean | null = null;
    let ageMin: number | null = null;
    let merged: boolean | null = null;
    let patchEquivalent: boolean | null = null;
    // Probe only worktrees that can still be eligible structurally; missing probes fail closed.
    const structural = decideWorktreePrune(w, { dirty: false, ageMin: Number.MAX_SAFE_INTEGER, merged: true, patchEquivalent: true }, {
      minAgeMin, branch: branchFilter, main, current,
    });
    if (structural.eligible) {
      try {
        const st = statSync(w.path);
        ageMin = Math.max(0, (Date.now() - st.mtimeMs) / 60000);
      } catch {
        ageMin = null;
      }
      const statusRes = git(["status", "--porcelain"], {}, w.path);
      dirty = statusRes.ok ? statusRes.out.length > 0 : true;
      const branch = w.branch as string;
      const ancestor = git(["merge-base", "--is-ancestor", branch, "HEAD"], {}, root);
      merged = ancestor.ok;
      if (merged) {
        patchEquivalent = true;
      } else {
        const cherry = git(["cherry", "HEAD", branch], {}, root);
        const lines = cherry.out.split("\n").map((l) => l.trim()).filter(Boolean);
        patchEquivalent = cherry.ok && lines.every((l) => l.startsWith("-"));
      }
    }
    const decision = structural.eligible
      ? decideWorktreePrune(w, {
          dirty: dirty ?? true,
          ageMin: ageMin ?? 0,
          merged: merged ?? false,
          patchEquivalent: patchEquivalent ?? false,
        }, { minAgeMin, branch: branchFilter, main, current })
      : structural;
    const row: PrunedWorktree = {
      ...w, ageMin: ageMin === null ? null : Math.round(ageMin * 10) / 10,
      dirty, merged, patchEquivalent,
      eligible: decision.eligible, reason: decision.reason,
    };
    if (decision.eligible) {
      candidates++;
      if (!dryRun) {
        const r = git(["worktree", "remove", w.path], {}, root);
        if (r.ok) {
          row.removed = true;
          removed.push(w.path);
          if (w.branch) {
            const delFlag = merged ? "-d" : "-D";
            const bd = git(["branch", delFlag, w.branch], {}, root);
            if (!bd.ok) errors.push(`removed worktree ${w.path} but failed to delete branch ${w.branch}: ${bd.out}`);
          }
        } else {
          errors.push(`failed to remove ${w.path}: ${r.out || "git worktree remove failed"}`);
          row.eligible = false;
          row.reason = "remove failed";
        }
      }
    }
    worktrees.push(row);
  }
  return {
    ok: errors.length === 0,
    dryRun,
    minAgeMin,
    branch: branchFilter ?? null,
    worktrees,
    candidates,
    removed,
    skipped: worktrees.length - candidates,
    errors,
  };
}

export function formatPruneResult(r: PruneResult): string {
  const lines: string[] = [];
  lines.push(
    `prune-worktrees ${r.dryRun ? "DRY RUN" : "APPLY"}: ${r.candidates} candidate(s), ${r.skipped} skipped (minAgeMin=${r.minAgeMin}${r.branch ? ", branch=" + r.branch : ""})`,
  );
  for (const w of r.worktrees) {
    if (!w.eligible && !w.removed) continue;
    lines.push(`  ${w.removed ? "REMOVED" : "WOULD REMOVE"} ${w.branch} @ ${w.head ? w.head.slice(0, 8) : "?"} ${w.path} (${w.reason})`);
  }
  for (const e of r.errors) lines.push("  ERROR " + e);
  if (r.dryRun && r.candidates > 0) lines.push("DRY RUN: nothing removed (pass --apply to remove)");
  return lines.join("\n");
}

interface QueueEntry {
  input: string;
  sha: string;
  files: string[];
}

function resolveQueueEntry(input: string, root = ROOT): QueueEntry | null {
  const sha = gitOut(["rev-parse", "--verify", "--quiet", input + "^{commit}"], root);
  if (!sha) return null;
  const files = (gitOut(["diff-tree", "--root", "--no-commit-id", "--name-only", "-r", sha], root) ?? "")
    .split("\n")
    .filter(Boolean);
  return { input, sha, files };
}

/** Cherry-picks in order; on conflict aborts and resets to `startHead`. Caller guarantees a clean tree. */
function applyQueue(shas: string[], startHead: string, root = ROOT): { applied: number; failedSha: string | null } {
  let applied = 0;
  for (const sha of shas) {
    const r = git(["-c", "core.editor=true", "cherry-pick", sha], { GIT_EDITOR: "true" }, root);
    if (!r.ok) {
      git(["cherry-pick", "--abort"], {}, root);
      git(["reset", "--hard", startHead], {}, root);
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
  const root = detectRepoRoot();

  if (args.command === "prune-worktrees") {
    const result = pruneWorktrees({
      root,
      dryRun: args.dryRun,
      minAgeMin: args.minAgeMin,
      branch: args.branch,
    });
    if (args.json) console.log(JSON.stringify(result));
    else console.log(formatPruneResult(result));
    process.exit(result.ok ? 0 : 1);
  }

  if (args.command === "ready") {
    const result = readyCheck(args.base, root);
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
  const head = gitOut(["rev-parse", "HEAD"], root);
  const entries: QueueEntry[] = [];
  const missing: string[] = [];
  for (const input of args.shas) {
    const entry = resolveQueueEntry(input, root);
    if (entry) entries.push(entry);
    else missing.push(input);
  }
  const { base, error: baseError } = resolveBase(args.base, root);
  const conflicts = detectFileConflicts(entries);
  const problems: string[] = [
    ...missing.map((s) => "unknown commit SHA: " + s),
    ...(baseError ? [baseError] : []),
  ];
  if (!head) problems.push("no HEAD commit in this checkout");
  if (base && head && !git(["merge-base", "--is-ancestor", base, "HEAD"], {}, root).ok) {
    problems.push("HEAD is not based on " + base + " (tip of " + base + " is not an ancestor of HEAD)");
  }
  if (conflicts.length && !args.allowOverlap) {
    for (const c of conflicts) {
      problems.push(
        "overlapping file sets in queued commits: " + short(c.a) + " <-> " + short(c.b) + ": " + c.files.join(", ") +
          " (pass --allow-overlap to permit sequential cherry-picking)",
      );
    }
  }
  for (const e of entries) {
    const guard = checkGoldenGuard(e.files);
    if (!guard.ok) problems.push("golden guard violation in " + short(e.sha) + ": " + guard.message);
  }
  const plan = {
    branch: branchName(root),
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

  const porcelain = gitOut(["status", "--porcelain"], root) ?? "";
  if (porcelain) {
    const msg = "working tree is dirty; refusing to cherry-pick (commit or stash first)";
    if (args.json) console.log(JSON.stringify({ ok: false, dryRun: false, problems: [msg], ...plan }));
    else console.log("QUEUE BLOCKED: " + msg);
    process.exit(1);
  }

  const outcome = applyQueue(entries.map((e) => e.sha), head as string, root);
  if (outcome.failedSha) {
    const msg =
      "cherry-pick stopped at " + short(outcome.failedSha) + "; aborted and reset to " + short(head as string) + " (no half-applied state)";
    if (args.json) console.log(JSON.stringify({ ok: false, dryRun: false, failedSha: outcome.failedSha, rolledBackTo: head, ...plan }));
    else console.log("CONFLICT: " + msg);
    process.exit(1);
  }
  const newHead = gitOut(["rev-parse", "HEAD"], root);
  if (args.json) {
    console.log(JSON.stringify({ ok: true, dryRun: false, applied: entries.length, newHead, ...plan }));
  } else {
    console.log("LANDED " + entries.length + " commit(s) onto " + plan.branch + (newHead ? " (now " + short(newHead) + ")" : ""));
  }
  process.exit(0);
}
