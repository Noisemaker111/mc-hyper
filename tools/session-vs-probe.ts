#!/usr/bin/env bun
// Compare one shared-session NeoForge construction receipt with isolated
// constructor-probe attempts for the same entrypoint classes.
//   bun tools/session-vs-probe.ts SESSION_CONSTRUCTION_TSV PROBE_RUN [--json OUT]
// Session rows: mod_id file class outcome ms detail (written by --serve --pack).
// Probe rows:   jar class mod_id descriptor status error writes (attempts.tsv).
// Matching is by entrypoint class only; the probe may use a different copy
// of the pack, so classes present on one side only are listed, never scored.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";

const { values, positionals } = parseArgs({ args: Bun.argv.slice(2), allowPositionals: true, options: { json: { type: "string" } } });
if (positionals.length !== 2) { console.error("usage: session-vs-probe.ts SESSION_TSV PROBE_RUN [--json OUT]"); process.exit(2); }
const rows = (text: string) => text.split(/\r?\n/).filter(Boolean).map(l => l.split("\t"));
const session = new Map<string, { mod: string; outcome: string; ms: number; detail: string }>();
const skipped: string[] = [];
for (const [mod, , cls, outcome, ms, detail] of rows(readFileSync(positionals[0], "utf8")).slice(1)) {
  if (outcome === "skipped") { skipped.push(`${mod}: ${detail}`); continue; }
  session.set(cls, { mod, outcome, ms: Number(ms), detail: detail ?? "" });
}
const probe = new Map<string, { status: string; error: string }>();
for (const [, cls, , , status, error] of rows(readFileSync(join(positionals[1], "attempts.tsv"), "utf8"))) {
  // An archive is clean only when every attempt of a class returned.
  const prev = probe.get(cls);
  if (!prev || prev.status === "returned") probe.set(cls, { status, error: error ?? "" });
}
const both = [...session.keys()].filter(c => probe.has(c));
const cell = (s: boolean, p: boolean) => `${s ? "session clean" : "session failed"} / ${p ? "probe clean" : "probe failed"}`;
const groups = new Map<string, string[]>();
for (const cls of both) {
  const key = cell(session.get(cls)!.outcome === "clean", probe.get(cls)!.status === "returned");
  groups.set(key, [...(groups.get(key) ?? []), cls]);
}
console.log(`session constructors ${session.size} (+${skipped.length} skipped after a failed predecessor), probe classes ${probe.size}, shared ${both.length}`);
for (const [key, list] of [...groups].sort()) console.log(`  ${key}: ${list.length}`);
const regressions = groups.get("session failed / probe clean") ?? [];
const regressedErrors = new Map<string, number>();
for (const cls of regressions) {
  const head = session.get(cls)!.detail.replace(/ObjHandle\(\d+\)/g, "ObjHandle").slice(0, 140);
  regressedErrors.set(head, (regressedErrors.get(head) ?? 0) + 1);
}
if (regressions.length) {
  console.log("most common session errors where the isolated probe was clean:");
  for (const [e, n] of [...regressedErrors].sort((a, b) => b[1] - a[1]).slice(0, 12)) console.log(`  ${n}  ${e}`);
}
const slow = [...session].sort((a, b) => b[1].ms - a[1].ms).slice(0, 8);
console.log("slowest session constructors:");
for (const [cls, r] of slow) console.log(`  ${r.ms} ms  ${r.mod}  ${r.outcome}  ${cls}`);
console.log(`session-only classes ${[...session.keys()].filter(c => !probe.has(c)).length}, probe-only classes ${[...probe.keys()].filter(c => !session.has(c)).length}`);
if (values.json) writeFileSync(values.json, JSON.stringify({ groups: Object.fromEntries(groups), skipped,
  regressions: regressions.map(c => ({ cls: c, session: session.get(c), probe: probe.get(c) })) }, null, 2));
