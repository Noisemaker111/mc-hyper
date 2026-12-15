// Fast (<1s, $0) MC Hyper cockpit: branch sync vs origin/hyper-v1, unmerged feature branches, Server Map row counts,
// recent results/*.jsonl receipts, pinned packs, and available job recipes.
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { ROOT } from "./lib/machine.ts";
import { manifest } from "./lib/manifest.ts";
import { RECIPES } from "./jobs.ts";

export interface MapCorpusSummary {
  file: string;
  total: number;
  byFinder: Record<string, number>;
  byStatus: Record<string, number>;
  expectCases: number | null;
}

export interface ResultReceipt {
  file: string;
  rows: number;
  mtimeIso: string;
}

export interface UnmergedBranch {
  ref: string;
  date: string;
  sha: string;
  subject: string;
}

export interface StatusReport {
  root: string;
  git: {
    branch: string;
    head: string;
    dirty: number;
    aheadHyper: number | null;
    behindHyper: number | null;
    unmerged: UnmergedBranch[];
  };
  maps: MapCorpusSummary[];
  recentResults: ResultReceipt[];
  packs: string[];
  recipes: { timed: string[]; smoke: string[]; util: string[] };
}

function gitOut(cwd: string, args: string[]): string | null {
  const res = Bun.spawnSync(["git", ...args], { cwd, stdout: "pipe", stderr: "pipe", windowsHide: true });
  if (res.exitCode !== 0) return null;
  return new TextDecoder().decode(res.stdout).trim();
}

export function summarizeMapDir(dir: string): MapCorpusSummary[] {
  if (!existsSync(dir)) return [];
  const files = readdirSync(dir).filter((f) => f.endsWith(".jsonl")).sort();
  return files.map((file) => {
    const raw = readFileSync(join(dir, file), "utf8");
    const byFinder: Record<string, number> = {};
    const byStatus: Record<string, number> = {};
    let total = 0;
    for (const line of raw.split("\n")) {
      const s = line.trim();
      if (!s) continue;
      total++;
      try {
        const row = JSON.parse(s) as { finder?: string; status?: string };
        const finder = row.finder ?? "unknown";
        const status = row.status ?? "unknown";
        byFinder[finder] = (byFinder[finder] ?? 0) + 1;
        byStatus[status] = (byStatus[status] ?? 0) + 1;
      } catch {
        byStatus.parse_error = (byStatus.parse_error ?? 0) + 1;
      }
    }
    const expectPath = join(dir, file.replace(/\.jsonl$/, ".expect.json"));
    let expectCases: number | null = null;
    if (existsSync(expectPath)) {
      try {
        const parsed = JSON.parse(readFileSync(expectPath, "utf8"));
        expectCases = Array.isArray(parsed) ? parsed.length : Object.keys(parsed).length;
      } catch {
        expectCases = null;
      }
    }
    return { file, total, byFinder, byStatus, expectCases };
  });
}

export function summarizeResultsDir(dir: string, limit = 5): ResultReceipt[] {
  if (!existsSync(dir)) return [];
  const entries = readdirSync(dir)
    .filter((f) => f.endsWith(".jsonl"))
    .map((file) => {
      const full = join(dir, file);
      const st = statSync(full);
      return { file, full, mtimeMs: st.mtimeMs };
    })
    .sort((a, b) => b.mtimeMs - a.mtimeMs)
    .slice(0, limit);
  return entries.map(({ file, full, mtimeMs }) => {
    const rows = readFileSync(full, "utf8").split("\n").filter((l) => l.trim().length > 0).length;
    return { file, rows, mtimeIso: new Date(mtimeMs).toISOString().slice(0, 16) + "Z" };
  });
}

export function collectStatus(root = ROOT): StatusReport {
  const branch = gitOut(root, ["rev-parse", "--abbrev-ref", "HEAD"]) ?? "unknown";
  const head = gitOut(root, ["rev-parse", "--short", "HEAD"]) ?? "unknown";
  const porcelain = gitOut(root, ["status", "--porcelain"]) ?? "";
  const dirty = porcelain ? porcelain.split("\n").filter(Boolean).length : 0;

  let aheadHyper: number | null = null;
  let behindHyper: number | null = null;
  const lr = gitOut(root, ["rev-list", "--left-right", "--count", "HEAD...origin/hyper-v1"]);
  if (lr) {
    const [a, b] = lr.split(/\s+/).map(Number);
    if (Number.isFinite(a) && Number.isFinite(b)) { aheadHyper = a; behindHyper = b; }
  }

  const unmerged: UnmergedBranch[] = [];
  const refs = gitOut(root, ["for-each-ref", "--no-merged=origin/hyper-v1", "--sort=-committerdate", "--format=%(refname:short)\t%(committerdate:short)\t%(objectname:short)\t%(subject)", "refs/remotes/origin/"]);
  if (refs) {
    for (const line of refs.split("\n")) {
      const [ref, date, sha, ...subj] = line.split("\t");
      if (!ref || ref === "origin/HEAD" || ref === "origin/client-v1" || ref === "origin/main") continue;
      unmerged.push({ ref, date, sha, subject: subj.join("\t").slice(0, 88) });
    }
  }

  const recipeNames = Object.keys(RECIPES);
  const timed = recipeNames.filter((k) => RECIPES[k].quiet);
  const smoke = recipeNames.filter((k) => k.startsWith("smoke-"));
  const util = recipeNames.filter((k) => !RECIPES[k].quiet && !k.startsWith("smoke-"));

  return {
    root,
    git: { branch, head, dirty, aheadHyper, behindHyper, unmerged },
    maps: summarizeMapDir(join(root, "map")),
    recentResults: summarizeResultsDir(join(root, "results"), 5),
    packs: Object.keys(manifest.packs),
    recipes: { timed, smoke, util },
  };
}

export function formatStatus(s: StatusReport): string {
  const lines: string[] = [];
  const sync = s.git.aheadHyper === null
    ? "origin/hyper-v1 unknown"
    : s.git.aheadHyper === 0 && s.git.behindHyper === 0
      ? "in sync with origin/hyper-v1"
      : `+${s.git.aheadHyper}/-${s.git.behindHyper} vs origin/hyper-v1`;
  lines.push(`MC Hyper Status (${s.git.branch} @ ${s.git.head}, ${sync}, dirty=${s.git.dirty})`);

  if (s.git.unmerged.length > 0) {
    lines.push("", `Unmerged remote branches (${s.git.unmerged.length}):`);
    for (const b of s.git.unmerged) lines.push(`  - ${b.ref} (${b.date}, ${b.sha}): ${b.subject}`);
  }

  lines.push("", `Server Map (${s.maps.length} corpus${s.maps.length === 1 ? "" : "es"}):`);
  if (s.maps.length === 0) {
    lines.push("  (none yet — run bun tools/map/scan.ts <mods-dir> --out map/<corpus>.jsonl)");
  } else {
    for (const m of s.maps) {
      const finders = Object.entries(m.byFinder).sort().map(([k, v]) => `${k}=${v}`).join(" ");
      const statuses = Object.entries(m.byStatus).sort().map(([k, v]) => `${k}=${v}`).join(" ");
      const exp = m.expectCases === null ? "" : ` | expect=${m.expectCases}`;
      lines.push(`  - map/${m.file}: ${m.total} rows (${finders}) [${statuses}]${exp}`);
    }
  }

  lines.push("", `Recent results (${s.recentResults.length} latest):`);
  for (const r of s.recentResults) lines.push(`  - results/${r.file}: ${r.rows} rows (${r.mtimeIso})`);

  lines.push("", `Pinned packs: ${s.packs.join(", ") || "none"}`);
  lines.push(`Timed recipes (compute --need quiet,cpu:16g -- tools/job.sh <r>): ${s.recipes.timed.join(", ")}`);
  lines.push(`Utility / smoke: ${s.recipes.util.join(", ")} | ${s.recipes.smoke.join(", ")}`);
  return lines.join("\n");
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  let asJson = false;
  for (const a of args) {
    if (a === "--json") asJson = true;
    else if (a === "-h" || a === "--help") {
      console.log("Usage: bun tools/status.ts [--json]");
      process.exit(0);
    } else {
      console.error(`Unknown flag: ${a}\nUsage: bun tools/status.ts [--json]`);
      process.exit(2);
    }
  }
  const report = collectStatus();
  console.log(asJson ? JSON.stringify(report, null, 2) : formatStatus(report));
}
