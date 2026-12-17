// Fast ($0) workspace instruments: print the compact Cargo workspace DAG in under a second, and prove
// that a set of parallel briefs own 100% disjoint file scopes (exact, directory, and glob overlaps).
import { readFileSync } from "node:fs";
import { dirname, relative } from "node:path";
import { ROOT, which } from "./lib/machine.ts";

export interface CrateDagEntry {
  name: string;
  path: string;
  deps: string[];
}

export interface BriefScope {
  name: string;
  owned: string[];
}

export interface ScopeOverlap {
  a: string;
  b: string;
  aPath: string;
  bPath: string;
}

const USAGE =
  "Usage: bun tools/crate-shovel.ts [--json] | bun tools/crate-shovel.ts --check-scopes <brief1.md> <brief2.md> ... [--json]";

/** Pure parser over `cargo metadata --no-deps --format-version 1` output (JSON text or parsed object). */
export function parseWorkspaceDag(metadataJson: string | unknown): CrateDagEntry[] {
  const meta: unknown = typeof metadataJson === "string" ? JSON.parse(metadataJson) : metadataJson;
  if (!meta || typeof meta !== "object") throw new Error("invalid cargo metadata");
  const m = meta as { workspace_root?: unknown; workspace_members?: unknown; packages?: unknown };
  const packages = Array.isArray(m.packages) ? m.packages : [];
  const pkgNames = packages
    .map((p) => (p && typeof p === "object" && typeof (p as { name?: unknown }).name === "string" ? (p as { name: string }).name : ""))
    .filter(Boolean);
  let memberNames: string[] = [];
  if (Array.isArray(m.workspace_members)) {
    const memberIds = new Set(m.workspace_members.filter((s): s is string => typeof s === "string"));
    // Current Cargo lists workspace_members as package IDs (matching each package's `id`); older
    // metadata used "name version (source)" strings, whose first token is the name.
    memberNames = packages.flatMap((p) => {
      if (!p || typeof p !== "object") return [];
      const pkg = p as { name?: unknown; id?: unknown };
      return typeof pkg.id === "string" && memberIds.has(pkg.id) && typeof pkg.name === "string" ? [pkg.name] : [];
    });
    if (memberNames.length === 0) {
      memberNames = m.workspace_members
        .map((s) => (typeof s === "string" ? s.split(/\s+/)[0] : ""))
        .filter((n) => pkgNames.includes(n));
    }
  }
  const members = new Set(memberNames.length ? memberNames : pkgNames);
  const workspaceRoot = typeof m.workspace_root === "string" ? m.workspace_root : "";

  const entries: CrateDagEntry[] = [];
  for (const p of packages) {
    if (!p || typeof p !== "object") continue;
    const pkg = p as { name?: unknown; manifest_path?: unknown; dependencies?: unknown };
    const name = typeof pkg.name === "string" ? pkg.name : "";
    if (!name || !members.has(name)) continue;
    const manifestPath = typeof pkg.manifest_path === "string" ? pkg.manifest_path : "";
    const dir = manifestPath ? dirname(manifestPath) : "";
    let cratePath = dir.replaceAll("\\", "/");
    if (workspaceRoot && dir) {
      const rel = relative(workspaceRoot, dir).replaceAll("\\", "/");
      cratePath = rel === "" ? "." : rel.startsWith("..") ? cratePath : rel;
    }
    const deps: string[] = [];
    const seen = new Set<string>();
    if (Array.isArray(pkg.dependencies)) {
      for (const d of pkg.dependencies) {
        const depName =
          typeof d === "string" ? d : d && typeof d === "object" && typeof (d as { name?: unknown }).name === "string" ? (d as { name: string }).name : "";
        if (depName && members.has(depName) && !seen.has(depName)) {
          seen.add(depName);
          deps.push(depName);
        }
      }
    }
    entries.push({ name, path: cratePath, deps });
  }
  return entries;
}

export function formatWorkspaceDag(entries: CrateDagEntry[]): string {
  return entries.map((e) => `${e.name}  ${e.path}  deps=[${e.deps.join(",")}]`).join("\n");
}

function parseOwnedValue(value: string): string[] {
  const text = value.trim();
  if (!text) return [];
  // Backticked paths win, and one inline line may list several of them.
  const ticks = [...text.matchAll(/`([^`]+)`/g)].map((m) => m[1].trim()).filter(Boolean);
  if (ticks.length) return ticks;
  const paths: string[] = [];
  for (let chunk of text.split(/[,;]/)) {
    chunk = chunk.trim();
    if (!chunk) continue;
    // Drop a plain-English description after " - " / " — " / "(".
    const cut = chunk.search(/\s+[-—]\s+|\s+\(/);
    if (cut >= 0) chunk = chunk.slice(0, cut).trim();
    const tokens = chunk.replace(/`+/g, "").split(/\s+/).filter(Boolean);
    const pathLike = (t: string) => /[\/.*?]|\\/.test(t) || /\.(?:ts|tsx|js|rs|json|md|toml|sh)$/i.test(t);
    const chosen = tokens.length > 1 && tokens.every(pathLike) ? tokens : tokens.slice(0, 1);
    paths.push(...chosen);
  }
  return paths;
}

/**
 * Extract owned paths from a brief: bullets under `## Own` / `## Owned Files`
 * headings (stops at the next `##` heading), plus inline `Own:` / `Owned files:`
 * lines anywhere in the brief.
 */
export function parseOwnedFiles(text: string): string[] {
  const owned: string[] = [];
  let inSection = false;
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    if (/^##\s/.test(line)) {
      if (inSection) break;
      const headingInline = line.match(/^##\s+(?:Own|Owned\s+Files)\s*:\s*(.+)$/i);
      const heading = line.match(/^##\s+(?:Own|Owned\s+Files)\b/i);
      inSection = Boolean(heading);
      if (headingInline) owned.push(...parseOwnedValue(headingInline[1]));
      continue;
    }
    const inline = line.match(/^(?:[-*]\s+)?(?:\*\*)?(?:Own|Owned\s+Files)\s*(?:\*\*)?\s*:\s*(.*)$/i);
    if (inline) {
      owned.push(...parseOwnedValue(inline[1]));
      continue;
    }
    if (!inSection) continue;
    const bullet = line.match(/^[-*]\s+(.*)$/);
    if (!bullet) continue;
    const rest = bullet[1].trim();
    const tick = rest.match(/`([^`]+)`/);
    const path = tick ? tick[1].trim() : rest.replace(/`+/g, "").trim().split(/\s+/)[0] ?? "";
    if (path) owned.push(path);
  }
  return owned;
}

const normalizeOwned = (p: string) =>
  p
    .trim()
    .replace(/^["']|["']$/g, "")
    .replaceAll("\\", "/")
    .replace(/^(\.\/)+/, "")
    .replace(/\/+$/, "");

const escapeRe = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

function segmentGlobMatch(pattern: string, value: string): boolean {
  let re = "^";
  for (let i = 0; i < pattern.length; i++) {
    const c = pattern[i];
    if (c === "*") re += ".*";
    else if (c === "?") re += ".";
    else re += escapeRe(c);
  }
  return new RegExp(re + "$").test(value);
}

const isGlobSegment = (s: string) => s.includes("*") || s.includes("?");

function segmentsIntersect(a: string, b: string): boolean {
  if (a === b) return true;
  if (a === "**" || b === "**") return true;
  const aGlob = isGlobSegment(a);
  const bGlob = isGlobSegment(b);
  if (aGlob && !bGlob) return segmentGlobMatch(a, b);
  if (bGlob && !aGlob) return segmentGlobMatch(b, a);
  if (!aGlob && !bGlob) return false;
  const aPre = a.split("*")[0];
  const bPre = b.split("*")[0];
  if (aPre && bPre && !aPre.startsWith(bPre) && !bPre.startsWith(aPre)) return false;
  const aSuf = a.includes("*") ? a.slice(a.lastIndexOf("*") + 1) : "";
  const bSuf = b.includes("*") ? b.slice(b.lastIndexOf("*") + 1) : "";
  if (aSuf && bSuf && !aSuf.endsWith(bSuf) && !bSuf.endsWith(aSuf)) return false;
  return true;
}

/** Whether two segment lists can describe at least one common path (`**` spans zero or more segments). */
function segmentListsOverlap(a: string[], b: string[]): boolean {
  const seen = new Set<string>(["0,0"]);
  const queue: [number, number][] = [[0, 0]];
  while (queue.length) {
    const [i, j] = queue.shift() as [number, number];
    if (i === a.length && j === b.length) return true;
    const push = (ni: number, nj: number) => {
      const key = `${ni},${nj}`;
      if (!seen.has(key)) {
        seen.add(key);
        queue.push([ni, nj]);
      }
    };
    if (i < a.length && a[i] === "**") {
      push(i + 1, j);
      if (j < b.length) push(i, j + 1);
    }
    if (j < b.length && b[j] === "**") {
      push(i, j + 1);
      if (i < a.length) push(i + 1, j);
    }
    if (i < a.length && j < b.length && a[i] !== "**" && b[j] !== "**" && segmentsIntersect(a[i], b[j])) {
      push(i + 1, j + 1);
    }
  }
  return false;
}

function isSegmentPrefix(prefix: string[], segs: string[]): boolean {
  return prefix.length <= segs.length && prefix.every((s, idx) => segmentsIntersect(s, segs[idx]));
}

/** Exact, directory-prefix, and glob overlap between two owned paths from (possibly different) briefs. */
export function ownedPathsOverlap(aRaw: string, bRaw: string): boolean {
  const a = normalizeOwned(aRaw);
  const b = normalizeOwned(bRaw);
  if (!a || !b) return false;
  if (a === b) return true;
  const aSegs = a.split("/");
  const bSegs = b.split("/");
  if (isSegmentPrefix(aSegs, bSegs) || isSegmentPrefix(bSegs, aSegs)) return true;
  return segmentListsOverlap(aSegs, bSegs);
}

/** Every overlapping (path, path) pair across distinct briefs. Empty means 100% disjoint. */
export function checkScopeOverlaps(briefs: BriefScope[]): ScopeOverlap[] {
  const overlaps: ScopeOverlap[] = [];
  for (let i = 0; i < briefs.length; i++) {
    for (let j = i + 1; j < briefs.length; j++) {
      for (const aPath of briefs[i].owned) {
        for (const bPath of briefs[j].owned) {
          if (ownedPathsOverlap(aPath, bPath)) {
            overlaps.push({ a: briefs[i].name, b: briefs[j].name, aPath, bPath });
          }
        }
      }
    }
  }
  return overlaps;
}

function usageExit(message?: string): never {
  if (message) console.error(message);
  console.error(USAGE);
  process.exit(2);
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  let asJson = false;
  let checkScopes = false;
  const briefPaths: string[] = [];

  for (const a of args) {
    if (a === "--json") asJson = true;
    else if (a === "--check-scopes") checkScopes = true;
    else if (a === "-h" || a === "--help") {
      console.log(USAGE);
      process.exit(0);
    } else if (a.startsWith("-")) usageExit(`Unknown flag: ${a}`);
    else if (checkScopes) briefPaths.push(a);
    else usageExit(`Unexpected argument: ${a}`);
  }

  if (checkScopes) {
    if (briefPaths.length === 0) usageExit("--check-scopes needs at least one brief");
    const briefs: BriefScope[] = [];
    const emptyBriefs: string[] = [];
    const parseErrors: string[] = [];
    for (const p of briefPaths) {
      let text: string;
      try {
        text = readFileSync(p, "utf8");
      } catch (e) {
        console.error(`cannot read brief ${p}: ${(e as Error).message}`);
        process.exit(2);
      }
      const owned = parseOwnedFiles(text);
      if (owned.length === 0) {
        emptyBriefs.push(p);
        parseErrors.push(`brief ${p} has 0 owned paths (add a "## Own" / "## Owned Files" section or an inline "Own:" line)`);
      }
      briefs.push({ name: p, owned });
    }
    if (emptyBriefs.length > 0) {
      const errors = parseErrors;
      if (asJson) console.log(JSON.stringify({ ok: false, overlaps: [], errors }));
      else for (const e of errors) console.log("SCOPE CHECK FAILED: " + e);
      process.exit(1);
    }
    const overlaps = checkScopeOverlaps(briefs);
    if (asJson) {
      console.log(JSON.stringify({ ok: overlaps.length === 0, overlaps }));
    } else if (overlaps.length > 0) {
      console.log(overlaps.map((o) => `${o.a} <-> ${o.b}: ${o.aPath} overlaps ${o.bPath}`).join("\n"));
    } else {
      console.log("ok: brief scopes are disjoint");
    }
    process.exit(overlaps.length > 0 ? 1 : 0);
  }

  const cargo = which("cargo");
  if (!cargo) {
    console.error("cargo is not on PATH");
    process.exit(127);
  }
  const res = Bun.spawnSync([cargo, "metadata", "--no-deps", "--format-version", "1"], {
    cwd: ROOT,
    stdout: "pipe",
    stderr: "pipe",
  });
  if (res.exitCode !== 0) {
    const errText = new TextDecoder().decode(res.stderr).trim();
    if (errText) console.error(errText);
    process.exit(res.exitCode ?? 1);
  }
  let entries: CrateDagEntry[];
  try {
    entries = parseWorkspaceDag(new TextDecoder().decode(res.stdout));
  } catch (e) {
    console.error(`cannot parse cargo metadata: ${(e as Error).message}`);
    process.exit(1);
  }
  if (asJson) console.log(JSON.stringify({ ok: true, crates: entries }));
  else console.log(formatWorkspaceDag(entries));
}
