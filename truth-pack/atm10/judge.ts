// Which things match: every answer stock gave the same twice, given the same by ours.
import type { Thing } from "./questions.ts";

/** Whether stock did anything with the thing: matching a refusal proves nothing. */
const shows = (thing: string, answers: (string | null)[]) => {
  const said = answers.filter((a): a is string => a !== null);
  const kind = thing.slice(0, thing.indexOf("/"));
  if (kind === "block" || kind === "dimension") return said.includes("Test passed");
  if (kind === "recipe") return said.some((a) => a.includes("Slot:2b") || (a.includes("id:") && !a.includes("minecraft:coal")));
  if (kind === "command") return said.some((a) => a !== "" && !a.startsWith("Unknown or incomplete"));
  return said.some((a) => a.startsWith("{") || a.startsWith("["));
};

export function judge(list: Thing[], stock: Map<string, (string | null)[]>, ours: Map<string, string[]>) {
  const right = new Set<string>(), wrong: string[] = [], tried = new Set<string>();
  for (const [thing, answers] of stock) {
    if (!shows(thing, answers)) continue;
    tried.add(thing);
    const got = ours.get(thing);
    if (got && answers.every((a, i) => a === null || a === got[i])) right.add(thing);
    else wrong.push(thing);
  }
  // A kind of block entity is judged by the blocks that have it.
  const having = new Map<string, string[]>();
  for (const t of list) if (t.kind === "block" && t.more[0]) having.set(t.more[0], [...(having.get(t.more[0]) ?? []), `block/${t.name}`]);
  for (const [name, blocks] of having) {
    const asked = blocks.filter((b) => tried.has(b));
    if (!asked.length) continue;
    tried.add(`block-entity/${name}`);
    if (asked.every((b) => right.has(b))) right.add(`block-entity/${name}`);
    else wrong.push(`block-entity/${name}`);
  }
  const listed = new Set(list.map((t) => `${t.kind}/${t.name}`));
  const passed = [...right].filter((t) => listed.has(t)).sort();
  const kinds = [...new Set(list.map((t) => t.kind))].sort();
  const count = (kind: string, things: Iterable<string>) => [...things].filter((t) => t.startsWith(`${kind}/`) && listed.has(t)).length;
  const parts = kinds.map((name) => ({ name, matched: count(name, passed), asked: count(name, tried), total: list.filter((t) => t.kind === name).length }));
  return { passed, parts, wrong: wrong.sort(), asked: [...tried].filter((t) => listed.has(t)).length };
}
