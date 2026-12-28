// Diagnose one completed whole-list run. Only the published marks decide what differs.
// bun tools/server-gaps.ts <marks.tsv> [folder of .asked and .ours from the same run]
import { createHash } from "node:crypto";
import { readFileSync, readdirSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { ROOT } from "../truth-pack/server-numbers/list.ts";

const marks = process.argv[2];
if (!marks) throw Error("Pass marks.tsv from whole-list.ts and optionally its answer folder");
const dir = process.argv[3] ?? join(process.env.NUMBERS_CACHE ?? join(homedir(), ".cache/mc-hyper/server-numbers"),
  createHash("sha256").update(ROOT).digest("hex").slice(0, 20));

type Counts = Map<string, number>;
const add = (counts: Counts, name: string) => counts.set(name, (counts.get(name) ?? 0) + 1);
function show(title: string, counts: Counts) {
  const ranked = [...counts].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
  const total = ranked.reduce((sum, [, n]) => sum + n, 0);
  let cumulative = 0, groups = 0;
  console.log(`\n${title} (${total})`);
  for (const [label, n] of ranked) {
    if (cumulative * 5 < total * 4) groups++;
    cumulative += n;
    console.log(`${String(n).padStart(6)}  ${(100 * cumulative / total).toFixed(1).padStart(5)}% cumulative  ${label}`);
  }
  if (total) console.log(`${groups} groups cover at least 80%`);
}

// Group by inputs the comparison needs. Preserve unknown kinds as their own work.
function inputs(kind: string): string {
  if (kind === "item") return "stack properties, tools, use and food";
  if (kind === "item-onDestroyed" || kind === "item-updateCustomBlockEntityTag") return "place and destroy stacks with contents";
  if (kind.startsWith("item-")) return "use, hold, swing and throw items";
  if (kind === "block") return "block states and collisions";
  if (/^block-(useWithoutItem|useItemOn|getMenuProvider|triggerEvent|getCloneItemStack|entity|entity-tick)$/.test(kind))
    return "click, open, tick, signal and pick blocks";
  if (kind.startsWith("block-")) return "block placement, neighbours, contact and breaking";
  if (/^(effect|enchantment)(-|$)/.test(kind)) return "apply effects and enchantments";
  return kind;
}

const status = new Map<string, string>();
for (const line of readFileSync(marks, "utf8").trimEnd().split("\n")) {
  const [mark, kind, name] = line.split("\t"), id = kind + "/" + name;
  if (!kind || !name || !["proven", "there", "missing", "differs"].includes(mark!) || status.has(id))
    throw Error(`Invalid or duplicate mark for ${id}`);
  status.set(id, mark!);
}

const asked = new Set<string>(), evidence = new Map<string, { families: Set<string>; missing: number; values: number }>();
for (const file of readdirSync(dir).filter(f => f.endsWith(".asked")).sort()) {
  const family = file.slice(0, -6);
  const answers = readFileSync(join(dir, family + ".ours"), "utf8").split("\n");
  if (answers.at(-1) === "") answers.pop();
  let row = 0;
  for (const line of readFileSync(join(dir, file), "utf8").split("\n")) {
    if (!line.startsWith("Q ")) continue;
    const answer = answers[row++];
    // Some placements exercise several methods. A plus in a brewing ingredient is literal.
    for (const id of line.slice(2).split(" ", 1)[0]!.replaceAll("~", " ").split(/\+(?=[\w-]+\/)/)) {
      if (!status.has(id) || (answer === "?" && status.get(id) === "proven"))
        throw Error(`${id} in ${file} disagrees with marks. Use files from the same run.`);
      asked.add(id);
      if (status.get(id) !== "differs") continue;
      const e = evidence.get(id) ?? { families: new Set<string>(), missing: 0, values: 0 };
      e.families.add(family);
      if (answer === "?") e.missing++; else e.values++;
      evidence.set(id, e);
    }
  }
  if (row !== answers.length) throw Error(`${family} has ${row} questions and ${answers.length} answers`);
}

const causes: Counts = new Map(), methods: Counts = new Map(), pending: Counts = new Map(), quiet: Counts = new Map();
for (const [id, mark] of status) {
  const kind = id.slice(0, id.indexOf("/"));
  if (mark === "missing" || mark === "there") {
    add(pending, inputs(kind));
    if (asked.has(id)) add(quiet, kind);
    continue;
  }
  if (!asked.has(id)) throw Error(`No questions for ${id}. Check the answer folder.`);
  if (mark !== "differs") continue;
  const e = evidence.get(id)!;
  const reason = !e.values ? "no answers" : e.missing ? "some unanswered" : "different values";
  add(causes, `${[...e.families].join(" + ")} / ${reason}`);
  add(methods, `${kind} / ${reason}`);
}
show("Differences by question family", causes);
show("Differences by operation", methods);
show("Unproven without a decisive question, grouped by inputs", pending);
show("Of those, already asked but never stirred", quiet);
