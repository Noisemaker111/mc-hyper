/**
 * The server's main score, as it is published on the `server-list` branch: everything on the list, and for each thing whether
 * it is proven (vanilla was asked and every answer of ours equals it), or else why not.
 *
 *   bun truth-pack/server-numbers/whole-list.ts <folder>   # score.json (matched, present, total, by kind), marks.tsv (every thing), badge.json
 */
import { spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { gunzipSync } from "node:zlib";
import { claims, reach, things } from "./list.ts";

const out = process.argv[2];
if (!out) throw new Error("say which folder to write to");
const r = spawnSync("bun", [join(import.meta.dir, "score.ts"), "--json"], { encoding: "utf8", maxBuffer: 1 << 28, stdio: ["ignore", "pipe", "inherit"] });
const score = JSON.parse(r.stdout.trimEnd().split("\n").at(-1) || "{}") as { total: number; matched: number; error?: string; features?: { id: string; pass: boolean }[]; ruleless?: string[] };
if (r.status !== 0 || !score.features || !score.ruleless) throw new Error(`no score: ${score.error ?? `score.ts ended with ${r.status}`}`);
const answered = new Map(score.features.map((f) => [f.id, f.pass])), ruleless = new Set(score.ruleless);

/** What has been put to vanilla at all, the things it never did anything about included. */
const asked = new Set<string>(), recorded = join(import.meta.dir, "recorded");
for (const f of readdirSync(recorded)) if (f.endsWith(".asked.gz"))
  for (const line of gunzipSync(readFileSync(join(recorded, f))).toString().split("\n"))
    if (line[0] === "Q") for (const thing of line.slice(2).split(" ", 1)[0]!.replaceAll("~", " ").split(/\+(?=[\w-]+\/)/)) asked.add(thing);

type Part = { name: string; matched: number; present: number; total: number; differs: number; unasked: number; ruleless: number; uncalled: number; reachUnknown: number };
const parts = new Map<string, Part>(), marks: string[] = [], has = claims(), reached = reach();
for (const t of things()) {
  const id = `${t.kind}/${t.name}`, pass = answered.get(id), present = pass === true || has(t);
  const p = parts.get(t.kind) ?? { name: t.kind, matched: 0, present: 0, total: 0, differs: 0, unasked: 0, ruleless: 0, uncalled: 0, reachUnknown: 0 };
  parts.set(t.kind, p);
  p.total++;
  p.present += Number(present);
  p.matched += Number(pass === true);
  p.differs += Number(pass === false);
  p.unasked += Number(pass === undefined);
  // Why it may not be right in play, whatever the answers say: these overlap, and with the marks too.
  const way = reached(t), norule = ruleless.has(id);
  p.ruleless += Number(norule);
  p.uncalled += Number(way === "uncalled");
  p.reachUnknown += Number(way === "unknown");
  const why = pass === true ? "" : pass === false ? (norule ? "we have no rule for a question asked of it" : "an answer of ours is not vanilla's") : asked.has(id) ? "vanilla did nothing each time it was asked, which proves nothing" : "vanilla has not been asked yet";
  marks.push([pass === true ? "proven" : pass === false ? "differs" : present ? "there" : "missing", t.kind, t.name, t.where, why, way].join("\t"));
}
const rows = [...parts.values()].sort((a, b) => b.total - b.matched - (a.total - a.matched));
const sum = (of: (p: Part) => number) => rows.reduce((n, p) => n + of(p), 0);
const matched = sum((p) => p.matched), present = sum((p) => p.present), total = sum((p) => p.total);
if (matched !== score.matched || total !== score.total) throw new Error(`${matched} of ${total} here and ${score.matched} of ${score.total} by score.ts`);
mkdirSync(out, { recursive: true });
writeFileSync(join(out, "score.json"), `${JSON.stringify({ product: "Hyper MC server, whole list", matched, present, total, differs: sum((p) => p.differs), unasked: sum((p) => p.unasked), ruleless: sum((p) => p.ruleless), uncalled: sum((p) => p.uncalled), reachUnknown: sum((p) => p.reachUnknown), parts: rows }, null, 2)}\n`);
writeFileSync(join(out, "marks.tsv"), `${marks.join("\n")}\n`);
const n = (x: number) => x.toLocaleString("en-US");
writeFileSync(join(out, "badge.json"), `${JSON.stringify({ schemaVersion: 1, label: "of everything 1.21.1 has, proven", message: `${n(matched)} of ${n(total)}`, color: "blue" })}\n`);
console.log("| Kind | Proven | There | Of | Differs | Not asked, or nothing came of it | No rule | Nothing the server runs calls it |\n|---|---|---|---|---|---|---|---|");
for (const p of rows) console.log(`| ${p.name} | ${p.matched} | ${p.present} | ${p.total} | ${p.differs} | ${p.unasked} | ${p.ruleless} | ${p.uncalled} |`);
console.log(`\n${matched} of ${total} proven, ${present} there; ${sum((p) => p.ruleless)} we have no rule for, ${sum((p) => p.unasked)} nothing asks or nothing came of, ${sum((p) => p.uncalled)} nothing the server runs calls (${sum((p) => p.reachUnknown)} not known)`);
