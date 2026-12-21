import { setDefaultTimeout, expect, test } from "bun:test";

// These tests build real git repositories with dozens of git processes; with
// parallel agents compiling on the same machine they exceed the 5 s default.
setDefaultTimeout(30_000);
// Throwaway test repos must not run the user's global git hooks (core.hooksPath):
// each hook spawns bun, and under load a hooked commit or push outlives the timeout.
process.env.GIT_CONFIG_COUNT = "1";
process.env.GIT_CONFIG_KEY_0 = "core.hooksPath";
process.env.GIT_CONFIG_VALUE_0 = "/nonexistent-test-hooks";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ROOT } from "./machine.ts";
import { collectStatus, countWorktrees, formatStatus, summarizeMapDir, summarizeResultsDir } from "../status.ts";

const TMP = join(ROOT, ".runs", "test-status");

test("summarizeMapDir counts rows by finder and status plus expect file", () => {
  rmSync(TMP, { recursive: true, force: true });
  mkdirSync(TMP, { recursive: true });
  writeFileSync(join(TMP, "demo.jsonl"), [
    JSON.stringify({ finder: "F1", status: "found" }),
    JSON.stringify({ finder: "F1", status: "proven" }),
    JSON.stringify({ finder: "F3", status: "found" }),
  ].join("\n") + "\n");
  writeFileSync(join(TMP, "demo.expect.json"), JSON.stringify([{ id: 1 }, { id: 2 }]));
  const res = summarizeMapDir(TMP);
  expect(res.length).toBe(1);
  expect(res[0].total).toBe(3);
  expect(res[0].byFinder).toEqual({ F1: 2, F3: 1 });
  expect(res[0].byStatus).toEqual({ found: 2, proven: 1 });
  expect(res[0].expectCases).toBe(2);
  rmSync(TMP, { recursive: true, force: true });
});

test("summarizeResultsDir counts rows in jsonl receipts", () => {
  rmSync(TMP, { recursive: true, force: true });
  mkdirSync(TMP, { recursive: true });
  writeFileSync(join(TMP, "sample.jsonl"), '{"ok":true}\n{"ok":true}\n');
  const res = summarizeResultsDir(TMP, 5);
  expect(res.length).toBe(1);
  expect(res[0].file).toBe("sample.jsonl");
  expect(res[0].rows).toBe(2);
  rmSync(TMP, { recursive: true, force: true });
});

test("collectStatus and formatStatus run cleanly on the repo", () => {
  const s = collectStatus(ROOT);
  expect(s.packs.length).toBeGreaterThan(0);
  expect(s.recipes.timed).toContain("atm10-ticks");
  expect(s.git.worktreeCount).toBeGreaterThan(0);
  const out = formatStatus(s);
  expect(out).toContain("MC Hyper Status");
  expect(out).toContain("Server Map");
  expect(out).toContain("Local worktrees:");
});

test("countWorktrees counts porcelain entries and >4 worktrees emits prune-worktrees warning", () => {
  const porcelain = [
    "worktree /a",
    "HEAD 1111111",
    "branch refs/heads/main",
    "",
    "worktree /b",
    "HEAD 2222222",
    "branch refs/heads/t3/a",
    "",
    "worktree /c",
    "HEAD 3333333",
    "detached",
    "",
    "worktree /d",
    "HEAD 4444444",
    "branch refs/heads/t3/b",
    "",
    "worktree /e",
    "HEAD 5555555",
    "branch refs/heads/t3/c",
    "",
  ].join("\n");
  expect(countWorktrees(porcelain)).toBe(5);

  const base = collectStatus(ROOT);
  const synthetic = {
    ...base,
    warnings: ["5 local worktrees (> 4): run bun tools/land.ts prune-worktrees --dry-run"],
    git: {
      ...base.git,
      branch: "t3/work",
      upstream: "origin/t3/work",
      ahead: 2,
      behind: 1,
      aheadHyper: 2,
      behindHyper: 1,
      worktreeCount: 5,
      worktrees: ["/a", "/b", "/c", "/d", "/e"],
      localUnmergedT3: [{ branch: "t3/wip", date: "2026-12-16", sha: "abc1234", subject: "wip" }],
    },
  };
  const out = formatStatus(synthetic);
  expect(out).toContain("WARNING: 5 local worktrees");
  expect(out).toContain("bun tools/land.ts prune-worktrees --dry-run");
  expect(out).toContain("vs origin/t3/work");
  expect(out).not.toContain("origin/hyper-v1");
  expect(out).toContain("t3/wip");
});

test("collectStatus uses the current upstream and lists local unmerged t3/* branches", () => {
  const dir = mkdtempSync(join(tmpdir(), "status-upstream-"));
  const repo = join(dir, "repo");
  const remote = join(dir, "remote.git");
  const git = (args: string[]) => {
    const r = Bun.spawnSync(["git", ...args], {
      cwd: repo,
      stdout: "pipe",
      stderr: "pipe",
      env: { ...process.env, GIT_AUTHOR_NAME: "T", GIT_AUTHOR_EMAIL: "t@example.invalid", GIT_COMMITTER_NAME: "T", GIT_COMMITTER_EMAIL: "t@example.invalid" },
    });
    if (r.exitCode !== 0) throw new Error(`git ${args.join(" ")}: ${new TextDecoder().decode(r.stderr)}`);
  };
  try {
    mkdirSync(repo);
    Bun.spawnSync(["git", "init", "-q", "--bare", remote]);
    git(["init", "-q", "-b", "main"]);
    writeFileSync(join(repo, "a.txt"), "a\n");
    git(["add", "-A"]);
    git(["commit", "-q", "-m", "base"]);
    git(["remote", "add", "origin", remote]);
    git(["push", "-q", "-u", "origin", "main"]);
    git(["checkout", "-q", "-b", "feature"]);
    git(["push", "-q", "-u", "origin", "feature"]);
    writeFileSync(join(repo, "a.txt"), "a2\n");
    git(["commit", "-q", "-am", "ahead commit"]);
    git(["checkout", "-q", "-b", "t3/wip", "feature"]);
    writeFileSync(join(repo, "b.txt"), "b\n");
    git(["add", "-A"]);
    git(["commit", "-q", "-m", "t3 wip"]);
    git(["checkout", "-q", "feature"]);
    const s = collectStatus(repo);
    expect(s.git.upstream).toBe("origin/feature");
    expect(s.git.ahead).toBe(1);
    expect(s.git.behind).toBe(0);
    expect(s.git.localUnmergedT3.map((b) => b.branch)).toContain("t3/wip");
    const out = formatStatus(s);
    expect(out).toContain("vs origin/feature");
    expect(out).not.toContain("origin/hyper-v1");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
