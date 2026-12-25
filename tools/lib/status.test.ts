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
import { collectStatus, formatStatus } from "../status.ts";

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
