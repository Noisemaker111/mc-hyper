// Which things match: every answer stock gave the same twice, given the same by ours.
import type { Thing } from "./questions.ts";
import { fits, ordered } from "./snbt.ts";

/** Whether stock did anything with the thing: matching a refusal proves nothing. */
const shows = (thing: string, answers: (string | null)[]) => {
  const said = answers.filter((a): a is string => a !== null);
  const kind = thing.slice(0, thing.indexOf("/"));
  if (kind === "block" || kind === "dimension") return said.includes("Test passed");
  if (kind === "recipe") return said.some((a) => a.includes(" data=") || a.includes("Slot:2b") || (a.includes("id:") && !a.includes("minecraft:coal")));
  // A machine that offers no port and saves nothing has not been seen to do anything.
  if (kind === "machine") return said.some((a) => a.startsWith("holds ") || a.startsWith("{"));
  if (kind === "network") return said.some((a) => a.startsWith("offered"));
  if (kind === "command") return said.some((a) => a !== "" && !a.startsWith("Unknown or incomplete") && !a.startsWith("unrunnable"));
  return said.some((a) => a.startsWith("{") || a.startsWith("["));
};

/** NeoForge ends each line a command answers over RCON with a new line; the game's own server, and ours, do not. */
const lineless = (answer: string) => answer.replaceAll("\n", "");

/** A count of the ticks a block has lived says when it was read; only whether it counts at all is compared. */
const counting = (answer: string) => answer.replace(/(tickCounter:)[1-9]\d*/gi, "$1ticking");
const plain = (answer: string) => counting(ordered(lineless(answer)));

export function judge(list: Thing[], recorded: Map<string, (string | null)[]>, said: Map<string, string[]>, killed: ReadonlySet<string> = new Set()) {
  const stock = new Map([...recorded].map(([t, answers]) => [t, answers.map((a) => (a === null ? null : plain(a)))]));
  const ours = new Map([...said].map(([t, answers]) => [t, answers.map(plain)]));
  const right = new Set<string>(), wrong: string[] = [], tried = new Set<string>();
  const listed = new Set(list.map((t) => `${t.kind}/${t.name}`));
  // An item or block is proven only when everything a server uses of it is stock's too (`-facts`); its class is stock's
  // own naming, kept to rank by and not compared.
  const unlike = new Set<string>(), factual = new Set<string>();
  for (const [thing, answers] of stock) {
    const of = /^(item|block)-facts\/(.*)$/.exec(thing);
    if (!of) continue;
    const name = `${of[1]}/${of[2]}`, got = ours.get(thing);
    stock.delete(thing);
    factual.add(name);
    if (!got || !answers.every((a, i) => a === null || a.startsWith("class=") || got[i] === a)) unlike.add(name);
  }
  for (const [thing, answers] of stock) {
    if (thing.startsWith("command/") && !listed.has(thing)) continue;
    if (!shows(thing, answers)) continue;
    tried.add(thing);
    const got = ours.get(thing);
    const same = got && answers.every((a, i) => a === null || fits(a, got[i] ?? ""));
    // Facts stock gave are asked of every item and block: one without them is not proven.
    if (same && !unlike.has(thing) && (factual.has(thing) || !/^(item|block)\//.test(thing))) right.add(thing);
    else wrong.push(thing);
  }
  // A mod that makes recipes as the server starts numbers them in an order stock does not keep from one boot to the
  // next (Sawmill walks a map keyed by objects): names that differ only in their last number are one set, and ours is right
  // where it gives one of the set's answers that no other name of ours has taken.
  const series = (thing: string) => /^recipe\/.*_\d+$/.test(thing) ? thing.replace(/\d+$/, "") : undefined;
  const spare = new Map<string, Map<string, number>>();
  for (const thing of wrong) {
    const of = series(thing);
    if (of) { const held = spare.get(of) ?? new Map<string, number>(); spare.set(of, held); const a = JSON.stringify(stock.get(thing)); held.set(a, (held.get(a) ?? 0) + 1); }
  }
  for (let i = wrong.length - 1; i >= 0; i--) {
    const thing = wrong[i]!, held = spare.get(series(thing) ?? ""), a = JSON.stringify(ours.get(thing)), left = held?.get(a) ?? 0;
    if (!left) continue;
    held!.set(a, left - 1), right.add(thing), wrong.splice(i, 1);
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
  const passed = [...right].filter((t) => listed.has(t)).sort();
  // Differing is an answer of ours that is not stock's, or a thing that took our server down; what ours was not asked is unasked.
  const answered = (t: string) => ours.has(t) || killed.has(t);
  const differing = new Set(wrong.filter((t) => listed.has(t) && (t.startsWith("block-entity/") ? having.get(t.slice("block-entity/".length))!.some((b) => answered(b) && !right.has(b)) : answered(t))));
  // There: matched, or our server showed the thing itself, if not as stock does.
  const there = new Set(passed);
  for (const [thing, answers] of ours) if (listed.has(thing) && shows(thing, answers)) there.add(thing);
  const marks = list.map((t) => {
    const thing = `${t.kind}/${t.name}`;
    return { kind: t.kind, name: t.name, mark: right.has(thing) ? "proven" : differing.has(thing) ? "differs" : there.has(thing) ? "there" : "missing" };
  });
  const tally = (of: typeof marks) => {
    const matched = of.filter((m) => m.mark === "proven").length, differs = of.filter((m) => m.mark === "differs").length;
    return { matched, present: of.filter((m) => m.mark === "proven" || there.has(`${m.kind}/${m.name}`)).length, total: of.length, differs, unasked: of.length - matched - differs };
  };
  const parts = [...new Set(list.map((t) => t.kind))].sort().map((name) => ({ name, ...tally(marks.filter((m) => m.kind === name)) }));
  return { passed, marks, whole: tally(marks), parts, wrong: wrong.sort() };
}
