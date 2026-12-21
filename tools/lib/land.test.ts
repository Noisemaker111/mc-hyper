import { setDefaultTimeout, test, expect } from "bun:test";

// These tests build real git repositories with dozens of git processes; with
// parallel agents compiling on the same machine they exceed the 5 s default.
setDefaultTimeout(30_000);
// Throwaway test repos must not run the user's global git hooks (core.hooksPath):
// each hook spawns bun, and under load a hooked commit or push outlives the timeout.
process.env.GIT_CONFIG_COUNT = "1";
process.env.GIT_CONFIG_KEY_0 = "core.hooksPath";
process.env.GIT_CONFIG_VALUE_0 = "/nonexistent-test-hooks";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ROOT } from "./machine.ts";
import {
  decideWorktreePrune,
  detectFileConflicts,
  isTestRustPath,
  parseLandArgs,
  parseWorktreePorcelain,
  pruneWorktrees,
  readyCheck,
  resolveBase,
  scanRustForStubs,
  type WorktreeEntry,
} from "../land.ts";

test("detectFileConflicts finds shared files between commit pairs", () => {
  const conflicts = detectFileConflicts([
    { sha: "aaa", files: ["crates/a/src/lib.rs", "crates/b/src/lib.rs"] },
    { sha: "bbb", files: ["crates/c/src/lib.rs"] },
    { sha: "ccc", files: ["crates/b/src/lib.rs", "crates/a/src/lib.rs", "crates/a/src/lib.rs"] },
  ]);
  expect(conflicts).toEqual([
    { a: "aaa", b: "ccc", files: ["crates/a/src/lib.rs", "crates/b/src/lib.rs"] },
  ]);
});

test("detectFileConflicts is empty for disjoint file sets and single commits", () => {
  expect(detectFileConflicts([])).toEqual([]);
  expect(
    detectFileConflicts([
      { sha: "aaa", files: ["x.rs"] },
      { sha: "bbb", files: ["y.rs"] },
      { sha: "ccc", files: [] },
    ]),
  ).toEqual([]);
});

test("detectFileConflicts reports every overlapping pair in input order", () => {
  const conflicts = detectFileConflicts([
    { sha: "a1", files: ["shared.rs"] },
    { sha: "b2", files: ["shared.rs"] },
    { sha: "c3", files: ["shared.rs", "other.rs"] },
  ]);
  expect(conflicts.map((c) => c.a + "->" + c.b)).toEqual(["a1->b2", "a1->c3", "b2->c3"]);
});

test("parseLandArgs parses ready and queue forms", () => {
  expect(parseLandArgs(["ready"])).toEqual({
    command: "ready",
    shas: [],
    dryRun: false,
    json: false,
    help: false,
  });
  const queue = parseLandArgs(["queue", "abc1234", "def5678", "--base", "main", "--dry-run", "--json"]);
  expect(queue.command).toBe("queue");
  expect(queue.shas).toEqual(["abc1234", "def5678"]);
  expect(queue.base).toBe("main");
  expect([queue.dryRun, queue.json]).toEqual([true, true]);
  expect(parseLandArgs(["queue", "abc1234", "--base=hyper-v1"]).base).toBe("hyper-v1");
});

test("parseLandArgs rejects unknown commands, flags, and malformed queue input", () => {
  expect(() => parseLandArgs([])).toThrow("missing command");
  expect(() => parseLandArgs(["land"])).toThrow("unknown command");
  expect(() => parseLandArgs(["ready", "--bogus"])).toThrow("unknown flag");
  expect(() => parseLandArgs(["ready", "--dry-run"])).toThrow("--dry-run is only valid for queue");
  expect(() => parseLandArgs(["queue"])).toThrow("at least one commit SHA");
  expect(() => parseLandArgs(["queue", "not-a-sha"])).toThrow("invalid commit SHA");
  expect(() => parseLandArgs(["queue", "abc1234", "--base"])).toThrow("--base needs");
  expect(() => parseLandArgs(["ready", "abc1234"])).toThrow("unexpected argument");
});

test("scanRustForStubs flags stub macros in production code with line numbers", () => {
  const text = "fn f() {\n    todo!()\n}\nfn g() { unimplemented!(); }\n";
  expect(scanRustForStubs("crates/x/src/lib.rs", text)).toEqual([
    "crates/x/src/lib.rs:2: todo!()",
    "crates/x/src/lib.rs:4: unimplemented!()",
  ]);
});

test("scanRustForStubs exempts test modules, test paths, and comments", () => {
  const text = [
    "// todo!() mentioned in a comment",
    "fn f() {}",
    "#[cfg(test)]",
    "mod tests {",
    "    fn t() { todo!() }",
    "}",
    "fn g() {}",
  ].join("\n");
  expect(scanRustForStubs("crates/x/src/lib.rs", text)).toEqual([]);
  expect(scanRustForStubs("crates/x/tests/it.rs", "fn t() { todo!() }")).toEqual([]);
  expect(scanRustForStubs("crates/x/src/lib.rs", "fn f() {}\n")).toEqual([]);
});

test("isTestRustPath recognizes tests/ segments and _test.rs files", () => {
  expect(isTestRustPath("crates/x/tests/it.rs")).toBe(true);
  expect(isTestRustPath("crates/x/src/foo_test.rs")).toBe(true);
  expect(isTestRustPath("crates/x/src/lib.rs")).toBe(false);
  expect(isTestRustPath("crates/x/src/main.rs")).toBe(false);
});

test("parseLandArgs parses queue allow-overlap and prune-worktrees forms", () => {
  const q = parseLandArgs(["queue", "abc1234", "--allow-overlap"]);
  expect(q.allowOverlap).toBe(true);
  expect(parseLandArgs(["queue", "abc1234"]).allowOverlap).toBe(false);

  const p = parseLandArgs(["prune-worktrees"]);
  expect(p.command).toBe("prune-worktrees");
  expect(p.dryRun).toBe(true);
  expect(p.apply).toBe(false);
  expect(p.minAgeMin).toBe(30);
  expect(p.branch).toBeUndefined();

  const a = parseLandArgs(["prune-worktrees", "--apply", "--min-age-min", "5", "--branch", "refs/heads/t3/foo", "--json"]);
  expect(a.dryRun).toBe(false);
  expect(a.apply).toBe(true);
  expect(a.minAgeMin).toBe(5);
  expect(a.branch).toBe("t3/foo");
  expect(a.json).toBe(true);

  expect(parseLandArgs(["prune-worktrees", "--min-age-min=10"]).minAgeMin).toBe(10);
  expect(() => parseLandArgs(["prune-worktrees", "--min-age-min", "-1"])).toThrow("non-negative");
  expect(() => parseLandArgs(["prune-worktrees", "--bogus"])).toThrow("unknown flag");
  expect(() => parseLandArgs(["prune-worktrees", "extra"])).toThrow("unexpected argument");
  expect(() => parseLandArgs(["prune-worktrees", "--dry-run", "--apply"])).toThrow("mutually exclusive");
  expect(() => parseLandArgs(["ready", "--allow-overlap"])).toThrow("only valid for queue");
});

test("parseWorktreePorcelain parses branches, detached, locked and prunable entries", () => {
  const entries = parseWorktreePorcelain([
    "worktree /repo",
    "HEAD aaaa1111",
    "branch refs/heads/main",
    "",
    "worktree /repo-wt",
    "HEAD bbbb2222",
    "branch refs/heads/t3/foo",
    "locked busy",
    "",
    "worktree /repo-detached",
    "HEAD cccc3333",
    "detached",
    "",
    "worktree /repo-gone",
    "HEAD dddd4444",
    "branch refs/heads/t3/old",
    "prunable gitdir file points to non-existent location",
    "",
  ].join("\n"));
  expect(entries.length).toBe(4);
  expect(entries[0]).toMatchObject({ path: "/repo", branch: "main", detached: false, locked: false });
  expect(entries[1]).toMatchObject({ path: "/repo-wt", branch: "t3/foo", locked: true });
  expect(entries[2]).toMatchObject({ path: "/repo-detached", branch: null, detached: true });
  expect(entries[3]).toMatchObject({ path: "/repo-gone", prunable: true });
});

test("decideWorktreePrune fails closed on main/current/locked/detached/dirty/young/unmerged", () => {
  const base: WorktreeEntry = {
    path: "/wt", head: "abc", branch: "t3/x", detached: false, locked: false, prunable: false, bare: false,
  };
  const okProbe = { dirty: false, ageMin: 60, merged: true, patchEquivalent: false };
  expect(decideWorktreePrune(base, okProbe, {}).eligible).toBe(true);
  expect(decideWorktreePrune(base, okProbe, { main: true })).toMatchObject({ eligible: false, reason: "main checkout" });
  expect(decideWorktreePrune(base, okProbe, { current: true }).eligible).toBe(false);
  expect(decideWorktreePrune({ ...base, locked: true }, okProbe, {}).eligible).toBe(false);
  expect(decideWorktreePrune({ ...base, detached: true, branch: null }, okProbe, {}).eligible).toBe(false);
  expect(decideWorktreePrune(base, { ...okProbe, dirty: true }, {}).eligible).toBe(false);
  expect(decideWorktreePrune(base, { ...okProbe, ageMin: 5 }, {}).eligible).toBe(false);
  expect(decideWorktreePrune(base, { ...okProbe, ageMin: 5 }, { branch: "t3/x", minAgeMin: 30 }).eligible).toBe(true);
  expect(decideWorktreePrune(base, { ...okProbe, merged: false, patchEquivalent: false }, {}).eligible).toBe(false);
  expect(decideWorktreePrune(base, { ...okProbe, merged: false, patchEquivalent: true }, {}).eligible).toBe(true);
  expect(decideWorktreePrune(base, okProbe, { branch: "t3/other" }).eligible).toBe(false);
});

function decodeOut(b: Uint8Array | undefined): string {
  return new TextDecoder().decode(b).trim();
}

function gitRun(cwd: string, args: string[]): string {
  const r = Bun.spawnSync(["git", ...args], {
    cwd,
    stdout: "pipe",
    stderr: "pipe",
    env: {
      ...process.env,
      GIT_AUTHOR_NAME: "Land Test",
      GIT_AUTHOR_EMAIL: "land@example.invalid",
      GIT_COMMITTER_NAME: "Land Test",
      GIT_COMMITTER_EMAIL: "land@example.invalid",
    },
  });
  if (r.exitCode !== 0) throw new Error(`git ${args.join(" ")} failed: ${decodeOut(r.stderr)}`);
  return decodeOut(r.stdout);
}

function initTempRepo(): string {
  const dir = mkdtempSync(join(tmpdir(), "land-test-"));
  gitRun(dir, ["init", "-q", "-b", "main"]);
  writeFileSync(join(dir, "base.txt"), "base\n");
  gitRun(dir, ["add", "-A"]);
  gitRun(dir, ["commit", "-q", "-m", "base"]);
  return dir;
}

function commitFile(repo: string, name: string, content: string, message: string): string {
  writeFileSync(join(repo, name), content);
  gitRun(repo, ["add", "--", name]);
  gitRun(repo, ["commit", "-q", "-m", message]);
  return gitRun(repo, ["rev-parse", "HEAD"]);
}

test("resolveBase prefers the current branch upstream when --base is omitted", () => {
  const dir = mkdtempSync(join(tmpdir(), "land-upstream-"));
  const repo = join(dir, "repo");
  const remote = join(dir, "remote.git");
  mkdirSync(repo);
  try {
    gitRun(dir, ["init", "-q", "--bare", remote]);
    gitRun(repo, ["init", "-q", "-b", "main"]);
    writeFileSync(join(repo, "a.txt"), "a\n");
    gitRun(repo, ["add", "-A"]);
    gitRun(repo, ["commit", "-q", "-m", "base"]);
    gitRun(repo, ["remote", "add", "origin", remote]);
    gitRun(repo, ["push", "-q", "-u", "origin", "main"]);
    gitRun(repo, ["checkout", "-q", "-b", "feature"]);
    gitRun(repo, ["push", "-q", "-u", "origin", "feature"]);
    expect(resolveBase(undefined, repo)).toEqual({ base: "origin/feature" });
    const ready = readyCheck(undefined, repo);
    expect(ready.base).toBe("origin/feature");
    expect(ready.ready).toBe(true);
    gitRun(repo, ["checkout", "-q", "-b", "local-only"]);
    expect(resolveBase(undefined, repo)).not.toEqual({ base: "origin/local-only" });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("readyCheck fails closed on golden guard violation", () => {
  const repo = initTempRepo();
  try {
    mkdirSync(join(repo, "crates/x/src"), { recursive: true });
    mkdirSync(join(repo, "fixtures/golden"), { recursive: true });
    commitFile(repo, "crates/x/src/lib.rs", "pub fn a() {}\n", "crate");
    commitFile(repo, "fixtures/golden/t.json", "{}\n", "golden");
    gitRun(repo, ["checkout", "-q", "-b", "mixed"]);
    writeFileSync(join(repo, "crates/x/src/lib.rs"), "pub fn b() {}\n");
    writeFileSync(join(repo, "fixtures/golden/t.json"), "{\"x\":1}\n");
    gitRun(repo, ["add", "-A"]);
    gitRun(repo, ["commit", "-q", "-m", "mixed golden and implementation"]);
    const result = readyCheck("main", repo);
    expect(result.ready).toBe(false);
    expect(result.reasons.join("\n")).toContain("golden guard violation");
  } finally {
    rmSync(repo, { recursive: true, force: true });
  }
});

test("queue refuses overlapping SHAs and golden-guard violations unless allowed", () => {
  const repo = initTempRepo();
  const tool = join(ROOT, "tools", "land.ts");
  try {
    gitRun(repo, ["checkout", "-q", "-b", "one"]);
    const one = commitFile(repo, "shared.txt", "one\n", "one");
    gitRun(repo, ["checkout", "-q", "-b", "two", "main"]);
    const two = commitFile(repo, "shared.txt", "two\n", "two");
    gitRun(repo, ["checkout", "-q", "main"]);

    const blocked = Bun.spawnSync([process.execPath, tool, "queue", one, two, "--base", "main", "--dry-run", "--json"], { cwd: repo, stdout: "pipe", stderr: "pipe" });
    expect(blocked.exitCode).toBe(1);
    expect(decodeOut(blocked.stdout)).toContain("overlapping file sets");

    const allowed = Bun.spawnSync([process.execPath, tool, "queue", one, two, "--base", "main", "--dry-run", "--allow-overlap", "--json"], { cwd: repo, stdout: "pipe", stderr: "pipe" });
    expect(allowed.exitCode).toBe(0);
    expect(JSON.parse(decodeOut(allowed.stdout)).conflicts.length).toBe(1);

    // Golden guard on a queued SHA: one commit touches fixture + implementation.
    mkdirSync(join(repo, "crates/x/src"), { recursive: true });
    mkdirSync(join(repo, "fixtures/golden"), { recursive: true });
    gitRun(repo, ["checkout", "-q", "-b", "golden-mix", "main"]);
    writeFileSync(join(repo, "crates/x/src/lib.rs"), "pub fn z() {}\n");
    writeFileSync(join(repo, "fixtures/golden/g.json"), "{}\n");
    gitRun(repo, ["add", "-A"]);
    gitRun(repo, ["commit", "-q", "-m", "mixed"]);
    const mix = gitRun(repo, ["rev-parse", "HEAD"]);
    gitRun(repo, ["checkout", "-q", "main"]);
    const guardRun = Bun.spawnSync([process.execPath, tool, "queue", mix, "--base", "main", "--dry-run", "--json"], { cwd: repo, stdout: "pipe", stderr: "pipe" });
    expect(guardRun.exitCode).toBe(1);
    expect(decodeOut(guardRun.stdout)).toContain("golden guard violation");
  } finally {
    rmSync(repo, { recursive: true, force: true });
  }
});

test("prune-worktrees in a real temp repo skips protected/unmerged worktrees and removes merged/patch-equivalent", () => {
  const dir = mkdtempSync(join(tmpdir(), "land-prune-"));
  const repo = join(dir, "repo");
  mkdirSync(repo);
  const worktrees: string[] = [];
  try {
    gitRun(dir, ["init", "-q", "-b", "main", repo]);
    writeFileSync(join(repo, "base.txt"), "base\n");
    gitRun(repo, ["add", "-A"]);
    gitRun(repo, ["commit", "-q", "-m", "base"]);

    // merged branch
    gitRun(repo, ["checkout", "-q", "-b", "merged-branch"]);
    commitFile(repo, "merged.txt", "merged\n", "merged work");
    gitRun(repo, ["checkout", "-q", "main"]);
    gitRun(repo, ["merge", "-q", "merged-branch"]);
    const wtMerged = join(dir, "wt-merged");
    gitRun(repo, ["worktree", "add", "-q", wtMerged, "merged-branch"]);
    worktrees.push(wtMerged);

    // patch-equivalent branch
    gitRun(repo, ["checkout", "-q", "-b", "patch-branch", "main"]);
    const patchSha = commitFile(repo, "patch.txt", "patch\n", "patch work");
    gitRun(repo, ["checkout", "-q", "main"]);
    gitRun(repo, ["cherry-pick", patchSha]);
    const wtPatch = join(dir, "wt-patch");
    gitRun(repo, ["worktree", "add", "-q", wtPatch, "patch-branch"]);
    worktrees.push(wtPatch);

    // unmerged branch
    gitRun(repo, ["checkout", "-q", "-b", "unmerged-branch", "main"]);
    commitFile(repo, "unmerged.txt", "unmerged\n", "unmerged work");
    gitRun(repo, ["checkout", "-q", "main"]);
    const wtUnmerged = join(dir, "wt-unmerged");
    gitRun(repo, ["worktree", "add", "-q", wtUnmerged, "unmerged-branch"]);
    worktrees.push(wtUnmerged);

    // dirty worktree (branch is merged, but has untracked file)
    gitRun(repo, ["branch", "dirty-branch", "main"]);
    const wtDirty = join(dir, "wt-dirty");
    gitRun(repo, ["worktree", "add", "-q", wtDirty, "dirty-branch"]);
    worktrees.push(wtDirty);
    writeFileSync(join(wtDirty, "untracked.txt"), "dirty\n");

    // detached worktree
    const wtDetached = join(dir, "wt-detached");
    gitRun(repo, ["worktree", "add", "-q", "--detach", wtDetached, "main"]);
    worktrees.push(wtDetached);

    // locked worktree (branch is merged, but locked)
    gitRun(repo, ["branch", "locked-branch", "main"]);
    const wtLocked = join(dir, "wt-locked");
    gitRun(repo, ["worktree", "add", "-q", wtLocked, "locked-branch"]);
    worktrees.push(wtLocked);
    gitRun(repo, ["worktree", "lock", wtLocked]);

    const dry = pruneWorktrees({ root: repo, dryRun: true, minAgeMin: 0 });
    expect(dry.ok).toBe(true);
    const eligibleBranches = dry.worktrees.filter((w) => w.eligible).map((w) => w.branch).sort();
    expect(eligibleBranches).toEqual(["merged-branch", "patch-branch"]);
    expect(existsSync(wtMerged)).toBe(true);
    expect(existsSync(wtPatch)).toBe(true);

    const byBranch = Object.fromEntries(dry.worktrees.map((w) => [w.branch ?? "detached", w]));
    expect(byBranch["unmerged-branch"].reason).toContain("not merged or patch-equivalent");
    expect(byBranch["dirty-branch"].reason).toContain("dirty");
    expect(byBranch["locked-branch"].reason).toContain("locked");
    expect(byBranch["detached"].reason).toContain("detached");

    // fresh worktrees are skipped by min-age unless --branch names them.
    const young = pruneWorktrees({ root: repo, dryRun: true, minAgeMin: 30 });
    expect(young.candidates).toBe(0);
    const named = pruneWorktrees({ root: repo, dryRun: true, minAgeMin: 30, branch: "merged-branch" });
    expect(named.worktrees.filter((w) => w.eligible).map((w) => w.branch)).toEqual(["merged-branch"]);

    // apply removes only eligible worktrees
    const applied = pruneWorktrees({ root: repo, dryRun: false, minAgeMin: 0 });
    expect(applied.ok).toBe(true);
    expect(applied.removed.length).toBe(2);
    expect(existsSync(wtMerged)).toBe(false);
    expect(existsSync(wtPatch)).toBe(false);
    expect(existsSync(wtUnmerged)).toBe(true);
    expect(existsSync(wtDirty)).toBe(true);
    expect(existsSync(wtDetached)).toBe(true);
    expect(existsSync(wtLocked)).toBe(true);
  } finally {
    try { gitRun(repo, ["worktree", "unlock", join(dir, "wt-locked")]); } catch { /* best effort */ }
    try { rmSync(dir, { recursive: true, force: true }); } catch { /* best effort */ }
  }
}, 30000);
