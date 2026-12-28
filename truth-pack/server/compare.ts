// Sets what MC Hyper did beside what stock did every time. A happening is an event, or a thing coming to a new value.
// Each one stock's takes agree on is demanded: in its order, as many times, and at its moment.
import { createHash } from "node:crypto";
import type { Fact, Facet } from "./facts.ts";

/** A stretch of a session ending in one of the client's checks; `waits` if it waited there for what comes by chance. */
export type Mark = { name: string; from: number; to: number; waits?: boolean };
/** A happening all takes share: its facet, key and value (null for an event), the earliest and latest any take had it, in
 * milliseconds from the step's start, and the fewest and most times where the takes differ in that. */
export type Demand = [Facet, string, string | null, number, number, number?, number?];
/** One step of the pack: what every take of stock agreed on, and the keys in which chance had a hand. */
export type Expected = Mark & { must: Demand[]; may: string[] };

/** How much longer than the recorded client the replayed one stays, in milliseconds. */
export const GRACE = 500;
/** What no recording can fix: a packet meets a running server up to a tick before it is looked at, stock's and ours each. */
export const TICKS = 100;

/** Whether two values are the same; a measured one (facts.ts `about`) within what MC Hyper is allowed, or with `strict` stock's own takes. */
export function same(a: string | null | undefined, b: string | null | undefined, strict = false): boolean {
  if (a === b) return true;
  if (!a?.startsWith("~") || !b?.startsWith("~")) return false;
  const [x, limits] = a.slice(1).split("±"), y = b.slice(1).split("±")[0].split(" ").map(Number), [within, alike] = limits.split("/").map(Number);
  const mine = x.split(" ").map(Number);
  return mine.length === y.length && mine.every((n, i) => Math.abs(n - y[i]) <= (strict ? alike : within) + 1e-9);
}

type Happening = { at: number; value: string | null };
export class Timeline {
  readonly happened = new Map<string, Happening[]>();
  readonly facets = new Map<string, Facet>();
  constructor(facts: Fact[]) {
    const last = new Map<string, string>();
    for (const f of facts) {
      this.facets.set(f.key, f.facet);
      if (!f.event) {
        const before = last.get(f.key);
        // What a block or its light was before, a fact says first; a slot nobody spoke of was empty.
        if (before === undefined && /^(block|light) /.test(f.key)) { last.set(f.key, f.value); continue; }
        if (same(before ?? (/^(window )?slot |^cursor/.test(f.key) ? "empty" : undefined), f.value)) continue;
        last.set(f.key, f.value);
      }
      const all = this.happened.get(f.key) ?? [];
      if (!all.length) this.happened.set(f.key, all);
      all.push({ at: f.at, value: f.event ? null : f.value });
    }
    for (const all of this.happened.values()) all.sort((a, b) => a.at - b.at);
  }
  within(key: string, m: Mark): Happening[] {
    return (this.happened.get(key) ?? []).filter((h) => h.at > m.from && h.at <= m.to);
  }
}

/** What all takes of a step agree on. Anything they do not is chance, and chance is not demanded. `on` puts a take's moments on
 * the first one's clock. */
export function agree(takes: { line: Timeline; marks: Mark[]; on: (at: number) => number }[]): Expected[] {
  const keys = [...new Set(takes.flatMap((t) => [...t.line.happened.keys()]))].sort();
  return takes[0].marks.map((mark, i) => {
    const marks = takes.map((t) => {
      if (t.marks[i]?.name !== mark.name) throw new Error(`the takes differ at step ${i}: ${mark.name} / ${t.marks[i]?.name}`);
      return t.marks[i];
    });
    const must: Demand[] = [], may: string[] = [], waits = marks.some((m) => m.waits);
    for (const key of keys) {
      const seen = takes.map((t, n) => t.line.within(key, marks[n]).map((h) => ({ value: h.value, at: Math.round(t.on(h.at)) - mark.from })));
      if (seen.every((s) => !s.length)) continue;
      const facet = takes.find((t) => t.line.facets.has(key))!.line.facets.get(key)!, first = seen[0];
      const demand = (at: number[], value: string | null, ...times: number[]) =>
        must.push([facet, key, value, waits ? 0 : Math.min(...at), waits ? mark.to - mark.from : Math.max(...at), ...times] as Demand);
      if (seen.every((s) => s.length === first.length && s.every((h, k) => same(first[k].value, h.value, true)))) first.forEach((h, k) => demand(seen.map((s) => s[k].at), h.value));
      else if (seen.some((s) => !s.length)) may.push(key);
      else if (first[0].value === null) demand(seen.flatMap((s) => s.map((h) => h.at)), null, Math.min(...seen.map((s) => s.length)), Math.max(...seen.map((s) => s.length)));
      else {
        // They got there by different ways: where they ended is demanded, the way is not.
        if (seen.every((s) => same(first.at(-1)!.value, s.at(-1)!.value, true))) demand(seen.map((s) => s.at(-1)!.at), first.at(-1)!.value);
        may.push(key);
      }
    }
    return { ...mark, ...(waits && { waits }), must, may };
  });
}

/** `alike` names what the feature asks for: the same asked twice is one feature, matched if it matches each time. */
export type Result = { feature: string; matched: boolean; wrong: string[]; alike?: string };

/** Told all through a session, and one feature of it. */
const ONCE = new Set<Facet>(["time", "commands"]);

export const nameOf = (round: string, step: Mark, facet: Facet) => (ONCE.has(facet) ? `${round}/${facet}` : `${round}/${step.name}${facet === "world" ? "" : `#${facet}`}`);

/** Things of a kind are numbered as they come, so where chance made one more or less the numbers after it moved too. */
const unnumbered = (key: string) => key.replace(/(\w)#\d+/, "$1");

/** One result per step and facet stock had something to say about. What stock never did counts against the step it happened in.
 * `stray` hears of each thing held against `ours`: its step, its key, and the demand not met if it was one. */
export function score(round: string, expected: Expected[], ours: Timeline, shown = 6, stray?: (step: number, key: string, demand?: Demand) => void): Result[] {
  const by = new Map<string, { wrong: string[]; asks: string[] }>(), of: string[][] = expected.map(() => []);
  const claimed = new Set<Happening>();
  const say = (value: string | null) => (value === null ? "" : ` = ${value}`);
  const had = (last: string | null | undefined, wanted: string | null) => (last === undefined ? "nothing" : same(wanted, last) ? "already, before this step" : last);
  // Demands in the order of their moments, so that each takes the first of ours that will do. What stock only sometimes did more of is
  // taken last, or a step would take as its extra what the next one is owed; and each looks among its own step's before a neighbour's.
  const all = expected.flatMap((step, i) => step.must.map((demand) => ({ step, i, demand })));
  const extra: (() => void)[] = [];
  /** What else would have done for the demand that took an event. */
  const spare = new Map<Happening, Happening[]>();
  for (const { step, i, demand } of all) {
    const [facet, key, value, lo, hi, least = 1, most = 1] = demand;
    const feature = nameOf(round, step, facet);
    const f = by.get(feature) ?? { wrong: [], asks: [] };
    by.set(feature, f);
    if (!of[i].includes(feature)) of[i].push(feature);
    f.asks.push(`${facet} ${key}${say(value)} ${least} ${most}`);
    const mine = ours.happened.get(key) ?? [], free = mine.filter((h) => !claimed.has(h) && same(value, h.value));
    // A few takes show about half of how far a moment can stray, so it may stray as far again as they did.
    // A step that waited spans all of the wait already, and must not reach back for what the step before it is owed.
    const slack = step.waits ? TICKS : TICKS + hi - lo, fits = (h: Happening) => h.at >= step.from + lo - slack && h.at <= step.from + hi + slack, own = (h: Happening) => h.at > step.from && h.at <= step.to;
    const fitting = [...free.filter((h) => fits(h) && own(h)), ...free.filter((h) => fits(h) && !own(h))];
    const due = fitting.slice(0, least);
    due.forEach((h) => claimed.add(h));
    // One event short of a single one: an earlier demand that took one this could use moves to another of its own.
    if (least === 1 && !due.length) {
      const h = mine.find((h) => same(value, h.value) && fits(h) && spare.get(h)?.some((x) => !claimed.has(x)));
      if (h) { const other = spare.get(h)!.find((x) => !claimed.has(x))!; claimed.add(other); spare.set(other, spare.get(h)!); spare.delete(h); due.push(h); }
    } else if (least === 1) spare.set(due[0], fitting);
    if (most > least) extra.push(() => free.filter((h) => fits(h) && !claimed.has(h)).slice(0, most - least).forEach((h) => claimed.add(h)));
    if (due.length >= least) continue;
    stray?.(i, key, demand);
    const near = free.filter((h) => h.at > step.from - GRACE && h.at <= step.to + GRACE)[0];
    f.wrong.push(due.length ? `${key}: stock ${least} times, ours ${due.length}`
      : near ? `${key}${say(value)}: stock ${lo} to ${hi} ms into the step, ours ${near.at - step.from}`
      : value === null ? `missing: ${key}` : `${key}: stock ${value}, ours ${had(mine.findLast((h) => h.at <= step.to + TICKS)?.value, value)}`);
  }
  extra.forEach((take) => take());
  const may = expected.map((s) => new Set(s.may.map(unnumbered)));
  for (const [key, mine] of ours.happened) for (const h of mine) {
    if (claimed.has(h)) continue;
    const at = expected.findIndex((s) => h.at > s.from && h.at <= s.to);
    // The very moment a step ends the next one's commands are answered; where that is a page not asked for, so is the answer.
    if (at >= 0 && h.at === expected[at].to && at + 1 < expected.length && expected[at + 1].from > h.at) continue;
    if (at < 0 || expected.some((s, i) => h.at > s.from - TICKS && h.at <= s.to + TICKS && may[i].has(unnumbered(key)))) continue;
    stray?.(at, key);
    const facet = ours.facets.get(key)!, home = [...of.slice(0, at + 1).reverse(), ...of.slice(at + 1)].find((l) => l.length);
    if (!home) continue;
    const often = expected[at].must.some((m) => m[1] === key && same(m[2], h.value));
    by.get(home.find((f) => f.endsWith(facet === "world" ? expected[at].name : facet)) ?? home[0])!.wrong.push(`${often ? "more often than stock" : "not in stock"}: ${key}${say(h.value)}`);
  }
  return [...by].map(([feature, { wrong, asks }]) => ({ feature, matched: !wrong.length, wrong: [...new Set(wrong)].slice(0, shown), alike: createHash("sha1").update(asks.sort().join("\n")).digest("hex") }));
}

/** The sections light was told of in a session, with every light any take of stock saw them come to; in every take the light of
 * `must` changed, and `told` were told of, though in some only again as they were. Stock tells of a chunk's light only while one of
 * the eight around it has yet to come, so `after` has each chunk and the longest any take lay open before its light first changed. */
export type Light = { must: string[]; told: string[]; seen: Record<string, string[]>; after: Record<string, [string, number]> };
export type Lit = { told: Map<string, { came: Set<string>; changed?: [string, number] }>; open: Map<string, number> };
export const lightsOf = (facts: Fact[]) => {
  const last = new Map<string, string>(), out: Lit = { told: new Map(), open: new Map() };
  // The first told is what it was before.
  for (const f of facts) if (f.facet === "light") {
    if (f.key.startsWith("open ")) { out.open.set(f.key.slice(5), Number(f.value)); continue; }
    const before = last.get(f.key);
    if (before !== undefined) { const l = out.told.get(f.key) ?? { came: new Set() }; l.came.add(f.value); if (before !== f.value) l.changed ??= f.open; out.told.set(f.key, l); }
    last.set(f.key, f.value);
  }
  return out;
};
export function agreeLight(takes: Lit[]): Light {
  const seen: Light["seen"] = {};
  for (const t of takes) for (const [k, v] of t.told) seen[k] = [...new Set([...(seen[k] ?? []), ...v.came])].sort();
  const all = Object.keys(seen).filter((k) => takes.every((t) => t.told.has(k))).sort(), must = all.filter((k) => takes.every((t) => t.told.get(k)!.changed)), after: Light["after"] = {};
  for (const k of must) {
    const all = takes.map((t) => t.told.get(k)!.changed!);
    if (all.every(([area]) => area === all[0][0])) after[k] = [all[0][0], Math.max(...all.map(([, ms]) => ms))];
  }
  return { must, told: all.filter((k) => !must.includes(k)), seen, after };
}
/** Lava creeps at the edge of what the player sees from the moment the server is up, and light is told of whenever it is ready, so
 * no two takes tell of all the same moments, nor of all the same sections. Every section that always changed has to, and come to a
 * light stock showed there, unless ours had sent all around it before the slowest take of stock had that light to tell: then stock would
 * have been silent too. One stock told of again as it was need not be, but if it is, is as stock's. One feature; the light, terrain and flat rounds compare all of the light, exactly. */
export function lights(round: string, { must, told, seen, after }: Light, ours: Lit, shown = 6): Result[] {
  if (!must.length) return [];
  const owed = must.filter((k) => ours.told.has(k) || !after[k] || (ours.open.get(after[k][0]) ?? Infinity) >= after[k][1]);
  const wrong = [...[...owed, ...told.filter((k) => ours.told.has(k))].filter((k) => !seen[k].some((v) => ours.told.get(k)?.came.has(v))).map((k) => `${k}: stock ${seen[k].slice(0, 3).join(" or ")}, ours ${[...(ours.told.get(k)?.came ?? [])][0] ?? "nothing"}`)];
  return [{ feature: `${round}/light-changes`, matched: !wrong.length, wrong: wrong.slice(0, shown), alike: `light ${createHash("sha1").update(must.join("\n")).digest("hex")}` }];
}

/** How much each kind of mob went about, which is chance and yet has its measure: between half of the least and twice the most
 * any take saw, and no faster than a quarter over. A mob's turns are mostly glances it takes by chance, some takes hardly any, so of those
 * a quarter of the least will do. One feature. What a broken block drops jumps off with a push of 0 to 0.14
 * blocks a tick, so half a second on it lies anywhere up to 1.3 blocks away: how little is chance, and stock itself falls short of the least of five
 * takes about one time in twelve where two fall. That it moves is asked, by a measure one drop in a thousand misses. */
const POP = 1.3, STIRS = 0.03;
export function strolls(round: string, expected: [string, number, number][], ours: Map<string, number>, shown = 6): Result[] {
  if (!expected.length) return [];
  const known = new Set(expected.map(([k]) => k)), wrong = [...ours.keys()].filter((k) => !known.has(k)).map((k) => `not in stock: ${k}`);
  for (const [key, least, most] of expected) {
    const n = ours.get(key) ?? 0, [lo, hi] = key.endsWith("at most") ? [key.startsWith("item ") && least <= POP ? Math.min(least, STIRS) : least / 1.25, most * 1.25] : [least / (key.endsWith(" turns") ? 4 : 2), most * 2];
    if (n < lo || n > hi) wrong.push(`${key}: stock ${least} to ${most}, ours ${n}`);
  }
  return [{ feature: `${round}/roaming`, matched: !wrong.length, wrong: wrong.slice(0, shown) }];
}

/** What the takes agree on, less what stock itself does not do every time: each take in turn is scored against the others,
 * and a feature two of them fail is chance. What is left every take then has to pass: a demand one of them does not meet is
 * dropped, and what one of them did beyond it is allowed there. */
export function reliable(facts: Fact[][], cut: Mark[][], on: (take: number, other: number) => (at: number) => number) {
  const agreed = (takes: number[]) => agree(takes.map((t) => ({ line: new Timeline(facts[t]), marks: cut[t], on: on(t, takes[0]) })));
  const takes = facts.map((_, t) => t), failed = new Map<string, number>();
  // As the replay does: however long a blow was waited for, it falls within the wait.
  const held = (t: number, other: number) => {
    const clock = on(t, other);
    return new Timeline(facts[t].map((f) => { const i = cut[t].findIndex((m) => f.at > m.from && f.at <= m.to), at = clock(f.at); return { ...f, at: i >= 0 && takes.some((x) => cut[x][i].waits) ? Math.min(at, cut[other][i].to) : at }; }));
  };
  for (const t of takes) {
    const others = takes.filter((o) => o !== t);
    for (const r of score("", agreed(others), held(t, others[0]))) if (!r.matched) failed.set(r.feature, (failed.get(r.feature) ?? 0) + 1);
  }
  let pack = agreed(takes).map((step) => {
    const chance = (facet: Facet) => (failed.get(nameOf("", step, facet)) ?? 0) > 1;
    const may = new Set([...step.may, ...step.must.filter((m) => chance(m[0])).map((m) => m[1])]);
    return { ...step, must: step.must.filter((m) => !chance(m[0])), may: [...may].sort() };
  });
  const lines = takes.map((t) => held(t, takes[0]));
  for (;;) {
    const unmet = new Set<Demand>(), allowed = pack.map(() => new Set<string>());
    for (const line of lines) score("", pack, line, 0, (step, key, demand) => { allowed[step].add(key); if (demand) unmet.add(demand); });
    if (!allowed.some((a) => a.size)) return pickedUpSooner(pack, facts, cut);
    pack = pack.map((step, i) => ({ ...step, must: step.must.filter((m) => !unmet.has(m)), may: [...new Set([...step.may, ...allowed[i]])].sort() }));
  }
}

/** A dug block may hop to the player and be picked up half a second later, by chance. The replay keeps the first take's clock: where
 * the take that shows it was through the step before sooner, on that clock it would have fallen within that step, so it is allowed
 * there too, with what changed at the same moment. Only a pickup most takes do not have in those two steps is chance. */
function pickedUpSooner(pack: Expected[], facts: Fact[][], cut: Mark[][]): Expected[] {
  return pack.map((step, i) => {
    const next = pack[i + 1];
    if (!next || cut.some((c) => c[i].waits)) return step;
    const may = new Set(step.may), chance = new Set(next.may), long = cut[0][i].to - cut[0][i].from;
    const rare = (key: string) => facts.filter((all, t) => all.some((f) => f.key === key && f.at > cut[t][i].from && f.at <= cut[t][i + 1].to)).length * 2 < facts.length;
    for (const [t, c] of cut.entries()) {
      const ahead = c[i].to + long - (c[i].to - c[i].from);
      for (const up of facts[t]) if (up.key.startsWith("you takes ") && up.at > c[i].to && up.at <= ahead && chance.has(up.key) && rare(up.key))
        for (const f of facts[t]) if (f.at === up.at && chance.has(f.key)) may.add(f.key);
    }
    return { ...step, may: [...may].sort() };
  });
}

/** The sound of reaching every fifth level, told only by the level; the second is its name before 1.9. */
const LEVELS = ["sound entity.player.levelup", "sound random.levelup"];
/** The same thing as another release or another way in says it: a lever's click before 1.9, and the console's name when its commands come over RCON. */
const alsoSaid = (key: string) => [key.replace("sound block.lever.click", "sound random.click"), key.replace(/^(chat chat\.type\.\w+\()Server,/, "$1Rcon,")].filter((k) => k !== key);
/** What two recordings of one script both show: another release's player, and 1.21.1's. The player's own acts are replayed with
 * 1.21.1's commands, so a thing may happen as often as in either, or between. `asked` are the steps played as recorded; what another step built in 1.21.1's still stands when the next begins,
 * and 1.21.1's recording shows what of it is left to go: a block that broke by itself is not cleared again, and only what fell then is killed. */
export function both(own: Expected[], other: Expected[], asked: Set<string>): Expected[] {
  let left: string[] = [];
  // An advancement comes once. What the other player got on a page this one never comes to, this one gets wherever it is first earned.
  const names = new Set(own.map((s) => s.name)), later = other.filter((s) => !names.has(s.name)).flatMap((s) => [...s.must.map((m) => m[1]), ...s.may]).filter((k) => k.startsWith("chat chat.type.advancement."));
  return own.map((step, n) => {
    const before = left, page = n > 0 && !asked.has(own[n - 1].name) ? other.findIndex((o) => o.name === own[n - 1].name) : -1;
    const broke = (key: string) => { const told = page < 0 ? [] : other[page].must.filter((m) => m[1] === key); return told.length > 0 && told.every((m) => m[2] === "air"); };
    const twin = other.find((o) => o.name === step.name), theirs = new Set((twin?.must ?? []).map((m) => m[1] + "\0" + m[2]));
    // Its blocks are cleared then, and what it dropped or called up is killed.
    left = asked.has(step.name) ? [] : [...before, ...[...(twin?.must ?? []).map((m) => m[1]), ...(twin?.may ?? [])].flatMap((k) => (k.startsWith("block ") ? [k] : k.startsWith("spawned ") ? [k.replace("spawned", "gone")] : []))];
    const must = step.must.filter((m) => theirs.has(m[1] + "\0" + m[2]) && !(m[2] === "air" && broke(m[1]))).filter((m, i, all) => m[2] !== null || all.findIndex((x) => x[1] === m[1] && x[2] === null) === i).flatMap((m): Demand[] => {
      if (m[2] !== null) return [m];
      const of = (s: Expected) => s.must.filter((x) => x[1] === m[1] && x[2] === null), mine = of(step), twins = of(twin!);
      const sum = (d: Demand[], i: 5 | 6) => d.reduce((n, x) => n + (x[i] ?? 1), 0), least = [mine, twins].map((d) => sum(d, 5)), most = [mine, twins].map((d) => sum(d, 6));
      const next = page < 0 || !m[1].startsWith("gone ") ? undefined : other[page + 1], fell = next && sum(of(next), 5);
      if (fell === 0) return [];
      if (fell !== undefined) least.push(fell);
      if (least.every((c) => c === least[0]) && most[0] === most[1]) return mine;
      return [[m[0], m[1], null, Math.min(...mine.map((x) => x[3])), Math.max(...mine.map((x) => x[4])), Math.min(...least), Math.max(...most)]];
    });
    const may = new Set([...before, ...later, ...step.may, ...(twin?.may ?? []), ...[...step.must, ...(twin?.must ?? [])].filter((m) => !must.some((x) => x[1] === m[1] && x[2] === m[2])).map((m) => m[1])]);
    for (const k of [...may]) for (const other of alsoSaid(k)) may.add(other);
    if (may.has("experience")) for (const l of LEVELS) may.add(l);
    return { ...step, must: may.has("experience") ? must.filter((m) => !LEVELS.includes(m[1])) : must, may: [...may].sort() };
  });
}

/** Whole-view facts, one feature for each kind: every chunk's blocks, its light, a registry, the saved player. */
export function whole(round: string, expected: [string, string][], ours: (key: string) => string | undefined, shown = 6): Result[] {
  const by = new Map<string, string[]>();
  for (const [key, value] of expected) {
    const kind = /^(registry|tags|configuration) /.test(key) ? key.replaceAll(" ", "-") : key.split(" ")[0];
    const wrong = by.get(kind) ?? [];
    by.set(kind, wrong);
    const mine = ours(key);
    if (mine !== value) wrong.push(`${key}: stock ${value.slice(0, 160)}, ours ${mine?.slice(0, 160) ?? "nothing"}`);
  }
  return [...by].map(([kind, wrong]) => ({ feature: `${round}/${kind}`, matched: !wrong.length, wrong: [...(wrong.length > shown ? [`${wrong.length} differ`] : []), ...wrong.slice(0, shown)] }));
}

/** The same asked more than once is one feature, the first by name, and every time has to match. `apart` names what is counted by itself. */
export function distinct(all: Result[], apart: (feature: string) => string = () => ""): Result[] {
  const first = new Map<string, Result>();
  return all.filter((r) => {
    const asked = r.alike && `${apart(r.feature)} ${r.alike}`, before = asked && first.get(asked);
    if (!before) { if (asked) first.set(asked, r); return true; }
    if (!r.matched) { before.matched = false; before.wrong.push(...r.wrong.map((w) => `${r.feature}: ${w}`)); }
    return false;
  });
}
