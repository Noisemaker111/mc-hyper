// The one written-down server score: `server-score.json`, which `score.ts --record` writes after a whole run, and the
// sentences README.md and scoreboard.md say it in. Nobody types those numbers.
import { readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

export type Published = { matched: number; total: number; families: Record<string, { matched: number; total: number }>;
  pack: string; revision: string; machine: string; at: string };
const ROOT = resolve(import.meta.dir, "../..");
export const RECORD = "server-score.json", SAID_IN = ["README.md", "scoreboard.md"];
const OPEN = "<!-- server-score: written by `bun truth-pack/server/score.ts --record` -->", CLOSE = "<!-- /server-score -->";
const NAMES: Record<string, string> = { clients: "clients of other releases", versions: "servers of other releases", plugins: "Paper with plugins" };

export function sentence(s: Published): string {
  const each = Object.entries(s.families).map(([k, f]) => `${NAMES[k] ?? k} ${f.matched} of ${f.total}`).join(", ");
  return `${s.matched} of ${s.total} recorded features match: ${each} (server ${s.revision}, pack ${s.pack}, ${s.at.slice(0, 16).replace("T", " ")} UTC, ${s.machine})`;
}
/** A page with the record's sentence where it says the score. */
export function said(page: string, s: Published): string {
  const from = page.indexOf(OPEN), to = page.indexOf(CLOSE);
  if (from < 0 || to < from) throw new Error(`the page has no place for the score: ${OPEN} … ${CLOSE}`);
  return page.slice(0, from + OPEN.length) + sentence(s) + page.slice(to);
}
export const published = (): Published => JSON.parse(readFileSync(join(ROOT, RECORD), "utf8"));
export function publish(s: Published) {
  writeFileSync(join(ROOT, RECORD), `${JSON.stringify(s, null, 2)}\n`);
  for (const f of SAID_IN) writeFileSync(join(ROOT, f), said(readFileSync(join(ROOT, f), "utf8"), s));
}
